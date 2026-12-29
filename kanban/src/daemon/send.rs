// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The sessions of the cards' worktrees: sending an instruction of a card's menu to the Gasho session used last there, or
//! to one started there when it has none (`send`), and starting one (`start`). In one worktree, one at a time, in the
//! order they were asked for, whichever screen asked: two in a row start one session.

use std::cell::RefCell;
use std::collections::HashMap;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::sessions::{self, InputOptions, LaunchError, LaunchOptions, Started};
use gasho_plugin::time::now;
use serde_json::{Value, json};

use crate::card::Done;
use crate::daemon::cards;
use crate::daemon::lock::{Lock, Turn};

/// A session started here may not be among gasho-daemon's yet; after this long (ms), one that is not has ended.
const STARTING_MS: u64 = 60_000;

gasho_plugin::part_static! {
    static WORKTREES: RefCell<HashMap<String, Lock>> = RefCell::default();
    /// The sessions started last, by their worktree, and when.
    static STARTED: RefCell<HashMap<String, (String, u64)>> = RefCell::default();
}

/// A place in the line of the worktree that `params` names: to take at once, before anything is waited for.
pub fn turn(params: &Value) -> Result<(String, Turn), PluginError> {
    let path = params["path"]
        .as_str()
        .ok_or_else(|| PluginError::user("セッションを起動する worktree の指定が正しくありません。"))?;
    let turn = WORKTREES.with(|w| w.borrow_mut().entry(path.into()).or_default().turn());
    Ok((path.into(), turn))
}

enum Session {
    Here { id: String, warning: Option<String> },
    NeedsTrust(Vec<String>),
}

/// The Gasho session used last in the worktree `path`, or one started there now.
async fn session(path: &str, trust: bool) -> Result<Session, PluginError> {
    let here = cards::sessions_in(path);
    let here = here.ok_or_else(|| PluginError::user(format!("カンバンに無い worktree です：{path}")))?;
    let started = STARTED.with(|s| s.borrow().get(path).cloned());
    let started = started
        .filter(|(_, at)| now().saturating_sub(*at) < STARTING_MS)
        .map(|(id, _)| id);
    if let Some(id) = here.into_iter().next().map(|s| s.id).or(started) {
        return Ok(Session::Here { id, warning: None });
    }
    let options = LaunchOptions {
        trust,
        tables: true,
        ..LaunchOptions::new(path)
    };
    match sessions::start(options).await {
        Ok(Started { id, warning }) => {
            STARTED.with(|s| s.borrow_mut().insert(path.into(), (id.clone(), now())));
            Ok(Session::Here { id, warning })
        }
        Err(LaunchError::NeedsTrust(warnings)) => Ok(Session::NeedsTrust(warnings)),
        Err(LaunchError::Failed(why)) => Err(PluginError::user(why)),
    }
}

fn answer(done: &Done) -> Value {
    json!(done)
}

/// { path, trust? }: the session of the worktree, started when it has none.
pub async fn start(params: &Value, path: &str) -> Result<Value, PluginError> {
    Ok(answer(&match session(path, params["trust"] == true).await? {
        Session::Here { id, warning } => Done::Session {
            session_id: id,
            warning,
        },
        Session::NeedsTrust(needs_trust) => Done::NeedsTrust { needs_trust },
    }))
}

/// The text of the instruction `n` of the card, which showed as `hash`.
async fn instruction(params: &Value, path: &str) -> Result<String, PluginError> {
    let board = cards::board().await;
    let id = params["card"].as_str().unwrap_or_default();
    let card = board.cards.cards.iter().find(|c| c.state.id == id);
    let changed =
        || PluginError::user("指示の中身が、表示したときから変わりました。カードをもう一度開いて選んでください。");
    let card = card
        .filter(|c| c.state.path.as_deref() == Some(path))
        .ok_or_else(changed)?;
    let n = params["n"].as_u64().and_then(|n| usize::try_from(n).ok());
    let n = n.ok_or_else(changed)?;
    let same = card.actions.get(n).is_some_and(|a| params["hash"] == a.hash.as_str());
    let text = board.texts.get(id).and_then(|all| all.get(n));
    text.filter(|_| same).cloned().ok_or_else(changed)
}

/// { card, path, n, hash, trust? }: sends the instruction `n` of a card, unless it is no longer the one of `hash`.
pub async fn send(params: &Value, path: &str) -> Result<Value, PluginError> {
    let text = instruction(params, path).await?;
    let (id, mut warnings) = match session(path, params["trust"] == true).await? {
        Session::Here { id, warning } => (id, Vec::from_iter(warning)),
        Session::NeedsTrust(needs_trust) => return Ok(answer(&Done::NeedsTrust { needs_trust })),
    };
    let sent = sessions::send_input(&id, &text, InputOptions::default()).await?;
    warnings.extend(sent.warning);
    Ok(answer(&Done::Session {
        session_id: id,
        warning: (!warnings.is_empty()).then(|| warnings.join("\n")),
    }))
}
