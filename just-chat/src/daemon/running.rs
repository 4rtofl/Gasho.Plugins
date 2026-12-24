// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The sessions that run the chats: started in the chat's empty folder as a chat (profile "chat": it only searches and
//! reads the Web), opened again once Gasho lists them no more, and ended with the chat.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::sessions::{self, LaunchError, LaunchOptions, Session, Started};
use gasho_plugin::tasks::Stop;
use gasho_plugin::time::now;
use serde_json::{Value, json};

use super::store::{self, Answer, Chat, not_removing};

/// How long (ms) a session just started or opened again is waited for: Gasho may list it a little later.
const FRESH_MS: u64 = 30_000;

gasho_plugin::part_static! {
    /// The chats whose session is being started or opened again, each with what tells that this is over.
    static OPENING: RefCell<BTreeMap<String, Stop>> = RefCell::default();
    /// The sessions started or opened again here, with when.
    static FRESH: RefCell<BTreeMap<String, u64>> = RefCell::default();
}

/// Held while the session of a chat is started or opened again: two screens do not do so at once.
struct Turn(String);

impl Turn {
    async fn take(id: &str) -> Self {
        loop {
            let other = OPENING.with(|o| o.borrow().get(id).cloned());
            match other {
                Some(over) => over.stopped().await,
                None => {
                    OPENING.with(|o| o.borrow_mut().insert(id.to_owned(), Stop::new()));
                    return Self(id.to_owned());
                }
            }
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        if let Some(over) = OPENING.with(|o| o.borrow_mut().remove(&self.0)) {
            over.stop();
        }
    }
}

fn is_fresh(session: &str) -> bool {
    FRESH.with(|f| {
        let mut fresh = f.borrow_mut();
        fresh.retain(|_, at| now().saturating_sub(*at) < FRESH_MS);
        fresh.contains_key(session)
    })
}

/// The session Gasho lists for the one a chat has: that one, or the one that went on from it under another id.
fn listed(id: &str) -> Option<Session> {
    sessions::get(id).or_else(|| {
        let mut all = sessions::all().into_iter();
        all.find(|s| s.previous_ids.iter().any(|p| p == id))
    })
}

/// Ends a session.
async fn end_session(id: &str) -> Result<(), PluginError> {
    sessions::remove(id).await?;
    FRESH.with(|f| f.borrow_mut().remove(id));
    Ok(())
}

fn told(chat: Value, warning: Option<String>) -> Value {
    let mut told = json!({ "chat": chat });
    if let Some(warning) = warning {
        told["warning"] = warning.into();
    }
    told
}

/// Keeps a session that was just started or opened again (`how`) for a chat in the list. It is ended when the list does
/// not take it, as when the chat was removed meanwhile: no chat would show it.
async fn keep(chat: &Chat, session: &str, how: &str, warning: Option<String>) -> Answer {
    let id = &Value::from(&*chat.id);
    FRESH.with(|f| f.borrow_mut().insert(session.to_owned(), now()));
    let error = match store::attach(id, &session.into(), now()) {
        Ok(chat) => return Ok(told(chat, warning)),
        Err(e) => e,
    };
    // The list may not be readable: then nobody removed it.
    let is_lost = match store::list(now()) {
        Ok(_) => store::chat(id).map_or(true, |c| c.is_removing(now())),
        Err(_) => false,
    };
    if !is_lost && chat.session_id.as_deref() == Some(session) {
        // The list has it as it is.
        let why = format!("チャットの一覧に書けませんでした：{}", error.message());
        let warning = warning.into_iter().chain([why]).collect::<Vec<_>>().join("\n");
        return Ok(told(chat.answer(now()), Some(warning)));
    }
    let ended = end_session(session).await;
    if !is_lost {
        return Err(error);
    }
    Err(PluginError::user(match ended {
        Ok(()) => format!("チャットが削除されたので、{how}セッションを終了しました。"),
        Err(e) => {
            let why = e.message();
            format!("チャットが削除されましたが、{how}セッションを終了できませんでした：{why}")
        }
    }))
}

async fn launch(chat: &Chat) -> Answer {
    let options = LaunchOptions {
        agent: Some(chat.agent.into()),
        model: chat.model.map(str::to_owned),
        effort: chat.effort.map(str::to_owned),
        profile: Some("chat".into()),
        // The folder is the plugin's own, made empty for it.
        trust: true,
        tables: true,
        ..LaunchOptions::new(chat.dir())
    };
    let Started { id: session, warning } = sessions::start(options).await.map_err(|e| match e {
        LaunchError::Failed(why) => PluginError::user(why),
        LaunchError::NeedsTrust(_) => PluginError::user("エージェントが、このフォルダーを信頼するかを聞いています。"),
    })?;
    keep(chat, &session, "起動した", warning).await
}

/// Does it to the end, also when the screen that asked does not wait any more: a chat is not left halfway.
async fn to_the_end(work: impl Future<Output = Answer> + 'static) -> Answer {
    let (over, answer) = (Stop::new(), Rc::new(RefCell::new(None)));
    let (ends, given) = (over.clone(), answer.clone());
    gasho_plugin::spawn(async move {
        *given.borrow_mut() = Some(work.await);
        ends.stop();
    });
    over.stopped().await;
    let answer = answer.borrow_mut().take();
    answer.unwrap_or_else(|| Err(PluginError::internal("a task ended without an answer")))
}

/// Makes a chat ({ agent, model?, effort?, title? }) and starts its session: { chat, warning? }. Nothing is left of one
/// that could not be started.
pub async fn start(params: &Value) -> Answer {
    let id = store::create(params, now())?["id"].clone();
    to_the_end(start_made(id)).await
}

async fn start_made(id: Value) -> Answer {
    let _turn = Turn::take(id.as_str().unwrap_or_default()).await;
    let started = launch(&store::chat(&id)?).await;
    if started.is_err() {
        // It may be gone already.
        let _ = store::remove(&id);
    }
    started
}

/// Has a session run the chat again: { chat, warning? }. One that Gasho lists, or that was just started or opened again,
/// goes on; else its conversation is opened again as a new session, or one is started when it had none.
pub async fn reopen(id: &Value) -> Answer {
    let id = id.clone();
    to_the_end(async move { reopen_kept(&id).await }).await
}

async fn reopen_kept(id: &Value) -> Answer {
    let chat = store::chat(id)?;
    let _turn = Turn::take(&chat.id).await;
    // As it is after the turn of another screen.
    let chat = store::chat(id)?;
    not_removing(&chat, now())?;
    let Some(session) = &chat.session_id else {
        return launch(&chat).await;
    };
    if let Some(now_runs) = listed(session) {
        if now_runs.id == *session {
            return Ok(told(chat.answer(now()), None));
        }
        return Ok(told(store::attach(id, &now_runs.id.into(), now())?, None));
    }
    if is_fresh(session) {
        return Ok(told(chat.answer(now()), None));
    }
    let resumed = sessions::resume(session).await?;
    keep(&chat, &resumed.id, "再開した", resumed.warning).await
}

/// Ends the chat's session, and takes the chat off the list with its folder: { id }. The list says meanwhile that it is
/// being removed, so that no screen opens it again. It stays when its session could not be ended.
pub async fn end(id: &Value) -> Answer {
    store::start_remove(id, now())?;
    let id = id.clone();
    to_the_end(async move {
        let ended = end_kept(&id).await;
        if ended.is_err() {
            // It may be gone already.
            let _ = store::cancel_remove(&id, now());
        }
        ended
    })
    .await
}

async fn end_kept(id: &Value) -> Answer {
    // The session first: its agent should not go on in a folder that is gone. Its conversation stays on the working
    // server. One just started may not be listed yet, and goes on all the same.
    let kept = store::chat(id)?.session_id;
    let session = kept.and_then(|s| listed(&s).map(|l| l.id).or_else(|| is_fresh(&s).then_some(s)));
    if let Some(session) = session {
        let ended = end_session(&session).await;
        ended.map_err(|e| PluginError::user(format!("セッションを終了できませんでした：{}", e.message())))?;
    }
    store::remove(id)
}
