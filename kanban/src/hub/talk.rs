// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The conversations about the board plugins, as 「プラグインを作る」 (chat.rs) shows them: what goes on in each, what went
//! wrong, and what was written and did not go. The daemon part of the working server does the work (its chats.rs). It
//! goes on when the panel closes, and every screen shows the same.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::pin::pin;
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::daemons::{self, CallOptions};
use gasho_plugin::futures::future::select;
use gasho_plugin::tasks::Stop;
use gasho_plugin::text::from_json;
use gasho_plugin::time::sleep;
use serde_json::{Value, json};

use crate::card::{ChatState, Done, Made, Problem};
use crate::hub::work::for_person;
use crate::hub::{boards, words};

/// A session takes a while to start.
const TIMEOUT: Duration = Duration::from_secs(120);
/// How long a form waits for its message to have gone: an app stops waiting after 60 seconds.
const WAIT: Duration = Duration::from_secs(50);

/// A board plugin: its working server's id, and its name.
pub type Place = (String, String);

/// A message to Claude Code.
#[derive(Clone, Debug)]
struct Message {
    text: String,
    /// What the person wrote of it.
    typed: Option<String>,
}

/// Whether Claude Code may trust the board plugins' folder.
#[derive(Clone, Debug)]
pub struct Question {
    pub warnings: Vec<String>,
    message: Message,
}

/// A new board plugin whose conversation has not begun yet.
#[derive(Clone, Debug)]
struct New {
    repos: Vec<String>,
    sample: bool,
}

#[derive(Clone, Default)]
pub struct Talk {
    /// What goes on, for the person.
    pub doing: Option<String>,
    /// A form waits for its message to have gone: it keeps what is in it meanwhile.
    pub waits: bool,
    pub question: Option<Question>,
    /// Why the last message did not go.
    pub error: Option<String>,
    /// Why the conversation could not be opened again.
    pub not_opened: Option<String>,
    pub warning: Option<String>,
    /// What the person wrote and did not go, back in the box.
    pub unsent: Option<String>,
    new: Option<New>,
    /// The session that was opened again by itself: once.
    tried: Option<String>,
}

impl Talk {
    /// The conversation's session was opened again by itself: once it ended after that, the person asks for the next time.
    pub fn was_opened(&self, session: &str) -> bool {
        self.tried.as_deref() == Some(session)
    }
}

gasho_plugin::part_static! {
    static TALKS: RefCell<BTreeMap<Place, Talk>> = RefCell::default();
}

pub fn of(place: &Place) -> Talk {
    TALKS.with(|t| t.borrow().get(place).cloned()).unwrap_or_default()
}

fn change<T>(place: &Place, f: impl FnOnce(&mut Talk) -> T) -> T {
    let out = TALKS.with(|t| f(t.borrow_mut().entry(place.clone()).or_default()));
    boards::draw_all();
    out
}

async fn call(place: &Place, method: &str, params: Value, summary: String) -> Result<String, PluginError> {
    let options = CallOptions {
        summary: Some(summary),
        timeout: Some(TIMEOUT),
    };
    daemons::call_with(&place.0, method, &params.to_string(), options).await
}

fn answer<T: serde::de::DeserializeOwned>(method: &str, text: &str) -> Result<T, PluginError> {
    from_json(text).map_err(|e| PluginError::internal(format!("{method}: {e}")))
}

/// Reads what the panels show of the working server again, before anything is told: they go from one to the other at
/// once. The board follows.
async fn read_again(server: &str) {
    boards::boards().outdate(|s| s == server);
    // Why it could not be read shows in the panel.
    let _ = boards::desks().read_again(&server.to_owned()).await;
}

// ---- messages ----

enum Outcome {
    Sent,
    Asked,
    Failed(String),
}

/// Sends `message` to the conversation at `place`, which the daemon part begins or opens again when it has no session.
async fn deliver(place: &Place, message: &Message, trust: bool) -> Outcome {
    let chat = boards::desks().latest(&place.0).value;
    let state = chat.and_then(|d| Some(d.chats.get(&place.1)?.state));
    let doing = match state {
        None => "セッションを起動しています…",
        Some(ChatState::Gone) => "会話を続きから開いています…",
        Some(_) => "送っています…",
    };
    change(place, |t| {
        t.doing = Some(doing.into());
        (t.error, t.not_opened) = (None, None);
    });
    let params = json!({ "plugin": place.1, "text": message.text, "trust": trust });
    let summary = format!("カンバン用のプラグイン {} の会話に送る", place.1);
    let told = call(place, "tell", params, summary).await;
    let told = told.and_then(|text| answer::<Done>("tell", &text));
    read_again(&place.0).await;
    change(place, |t| {
        t.doing = None;
        match told {
            Ok(Done::Session { warning, .. }) => {
                t.warning = warning.or(t.warning.take());
                (t.new, t.unsent) = (None, None);
                Outcome::Sent
            }
            Ok(Done::NeedsTrust { needs_trust }) => {
                t.question = Some(Question {
                    warnings: needs_trust,
                    message: message.clone(),
                });
                Outcome::Asked
            }
            Err(e) => Outcome::Failed(for_person(&e)),
        }
    })
}

/// Sends `message` while nothing waits for it: one that does not go is told in the panel, and is in its box again.
async fn deliver_alone(place: Place, message: Message, trust: bool) {
    if let Outcome::Failed(why) = deliver(&place, &message, trust).await {
        give_back(&place, message, Some(why));
    }
}

fn give_back(place: &Place, message: Message, why: Option<String>) {
    change(place, |t| {
        t.error = why;
        t.unsent = message.typed.or(t.unsent.take());
    });
}

/// Sends what the person wrote in the panel's own box: why it did not go, while the box waits for it.
pub async fn send(place: &Place, typed: String) -> Result<(), PluginError> {
    let text = match of(place).new {
        Some(new) => words::of_new_plugin(&place.1, &new.repos, new.sample, &typed),
        None => words::of_plugin(&place.1, &typed),
    };
    let message = Message {
        text,
        typed: Some(typed),
    };
    change(place, |t| (t.waits, t.warning) = (true, None));
    let (over, left) = (Stop::new(), Rc::new(Cell::new(false)));
    let outcome = Rc::new(RefCell::new(None));
    let sending = {
        let (place, over, left, outcome) = (place.clone(), over.clone(), left.clone(), outcome.clone());
        async move {
            let gave = deliver(&place, &message, false).await;
            match gave {
                Outcome::Failed(why) if left.get() => give_back(&place, message, Some(why)),
                gave => *outcome.borrow_mut() = Some(gave),
            }
            over.stop();
        }
    };
    gasho_plugin::spawn(sending);
    select(pin!(over.stopped()), pin!(sleep(WAIT))).await;
    left.set(true);
    change(place, |t| t.waits = false);
    match outcome.take() {
        Some(Outcome::Failed(why)) => Err(PluginError::user(why)),
        _ => Ok(()),
    }
}

/// 「Claude に直してもらう」: sends what keeps the board plugin from loading.
pub fn fix(place: Place, problems: &[Problem]) {
    let message = Message {
        text: words::to_fix(&place.1, problems),
        typed: None,
    };
    gasho_plugin::spawn(deliver_alone(place, message, false));
}

/// The person's answer to the question at `place`. No: nothing is sent, and what was written is in the box again.
pub fn trust(place: &Place, yes: bool) {
    // Answered in another view meanwhile.
    let Some(question) = change(place, |t| t.question.take()) else {
        return;
    };
    if yes {
        gasho_plugin::spawn(deliver_alone(place.clone(), question.message, true));
        return;
    }
    give_back(place, question.message, None);
    hold(place, false);
}

/// Tells the daemon part to have the board wait for the work on `place` (a message was sent from Gasho's own chat box),
/// or to have it go on.
pub fn hold(place: &Place, on: bool) {
    let place = place.clone();
    gasho_plugin::spawn(async move {
        let params = json!({ "plugin": place.1, "on": on });
        if let Err(e) = daemons::call(&place.0, "hold", &params.to_string()).await {
            change(&place, |t| t.error = Some(for_person(&e)));
        }
        read_again(&place.0).await;
    });
}

// ---- new ones ----

/// What is written for a new board plugin.
pub struct Request {
    pub name: String,
    /// The repositories to use it for, as chosen.
    pub repos: Vec<String>,
    pub sample: bool,
    pub text: String,
}

/// Makes the folder of a new board plugin of `server`, and uses it for the repositories chosen; then its conversation
/// begins, by itself. Its place.
pub async fn make(server: &str, request: Request) -> Result<Place, PluginError> {
    let Request {
        name,
        repos,
        sample,
        text,
    } = request;
    let place = (server.to_owned(), name.clone());
    let params = json!({ "name": name, "sample": sample, "repos": repos });
    let summary = format!("カンバン用のプラグイン {name} を作る");
    let made: Made = answer("make", &call(&place, "make", params, summary).await?)?;
    let message = Message {
        text: words::of_new_plugin(&name, &made.repos, sample, &text),
        typed: Some(text),
    };
    change(&place, |t| {
        *t = Talk {
            doing: Some("セッションを起動しています…".into()),
            warning: made.warning,
            new: Some(New {
                repos: made.repos,
                sample,
            }),
            ..Talk::default()
        };
    });
    gasho_plugin::spawn(deliver_alone(place.clone(), message, false));
    Ok(place)
}

// ---- opened again ----

/// Opens the conversation at `place` again, whose session `session` ended: by itself once, and each time the person
/// asks (`asked`).
pub fn open(place: &Place, session: &str, asked: bool) {
    let now = of(place);
    if now.doing.is_some() || (!asked && now.was_opened(session)) {
        return;
    }
    change(place, |t| {
        t.doing = Some("会話を続きから開いています…".into());
        (t.not_opened, t.tried) = (None, Some(session.into()));
    });
    let place = place.clone();
    gasho_plugin::spawn(async move {
        let summary = format!("カンバン用のプラグイン {} の会話を続きから開く", place.1);
        let opened = call(&place, "open", json!({ "plugin": place.1 }), summary).await;
        let opened = opened.and_then(|text| answer::<Done>("open", &text));
        read_again(&place.0).await;
        change(&place, |t| {
            t.doing = None;
            match opened {
                Ok(Done::Session { warning, .. }) => t.warning = warning,
                Ok(Done::NeedsTrust { .. }) => {}
                Err(e) => t.not_opened = Some(for_person(&e)),
            }
        });
    });
}

/// 「新しい会話」: the next message begins one.
pub async fn forget(place: &Place) -> Result<(), PluginError> {
    let summary = format!("カンバン用のプラグイン {} の新しい会話を始める", place.1);
    call(place, "forget", json!({ "plugin": place.1 }), summary).await?;
    read_again(&place.0).await;
    change(place, |t| {
        (t.error, t.not_opened, t.warning, t.tried) = (None, None, None, None);
    });
    Ok(())
}
