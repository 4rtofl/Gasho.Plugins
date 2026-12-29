// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Below the card of a session's latest reply: the prompts predicted for it (predict.rs), as buttons. A press sends one
//! as the person's own message; so does holding the key of its number. They show only while a session of Claude Code
//! started from Gasho waits, and go once one is sent, or they are put away, until the next reply.
//!
//! What shows is kept here by session, not in the views: every screen that shows a reply shows the same, and the app
//! makes a view anew with the card of each reply.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::daemon::host::{self, LogLevel};
use gasho_plugin::daemon::sessions;
use gasho_plugin::time::{now, sleep};
use gasho_plugin::tree::{NodeRef, Shortcut, Tone, Tree, UiEvent};
use gasho_plugin::view::{Context, Screen, Session, View, ViewContext};
use gasho_plugin::{PluginError, invalidate, spawn};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::predict;

const PREDICTING: &str = "次の指示を予測しています…";
/// What gasho-daemon says in place of an error that is not for the person.
const FAILED: &str = "処理に失敗しました。詳しくは、working server の gasho-daemon のログを見てください。";
/// How long a message sent may take to reach the session: the app tells the person why it did not, and not the plugin,
/// which shows the prompts again when the session still waits after that. Counted from when the message was last seen on
/// its way ([`Session::pending_inputs`]: the session wakes first, or works on).
const REACHES: Duration = Duration::from_secs(30);

/// What the person does with them. Each names the session and the reply it was shown for: what shows can be of another
/// by the time it comes.
#[derive(Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
enum Action {
    Send {
        session: String,
        reply: String,
        prompt: String,
    },
    Close {
        session: String,
        reply: String,
    },
    Retry {
        session: String,
    },
}

impl Action {
    fn json(&self) -> String {
        serde_json::to_string(self).expect("texts only")
    }
}

/// The prompts for a reply, the likeliest first.
struct Prediction {
    reply: String,
    prompts: Rc<[String]>,
}

#[derive(Default)]
enum Said {
    /// There is no reply yet.
    #[default]
    Nothing,
    /// The conversation is being read: whether there is a new reply is not known. With the prompts that showed before.
    Reading(Option<Rc<Prediction>>),
    Predicting,
    Ready(Rc<Prediction>),
    Failed(String),
}

/// What shows for a session.
#[derive(Default)]
struct Shown {
    said: Said,
    /// The time of the session's last activity that `said` is for. It goes on with a new reply, and also with what is
    /// recorded without one (how long the turn took, a command).
    at: Option<u64>,
    /// Goes up with each reading.
    turn: u64,
    /// The reply whose prompts were used or put away.
    done: Option<String>,
    /// The prompt sent, until the session moves.
    sent: Option<Sent>,
}

struct Sent {
    /// The `at` it was sent at.
    at: Option<u64>,
    /// When it was sent, or was no longer on its way.
    since: u64,
    /// It is on its way.
    queued: bool,
}

#[derive(Default)]
struct State {
    /// The session of each view, by instance.
    views: BTreeMap<String, String>,
    sessions: BTreeMap<String, Shown>,
}

gasho_plugin::part_static! {
    static STATE: RefCell<State> = RefCell::default();
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

/// The views of the session are drawn again.
fn draw(session: &str) {
    let views: Vec<String> = with(|s| {
        let of = s.views.iter().filter(|(_, id)| *id == session);
        of.map(|(instance, _)| instance.clone()).collect()
    });
    views.iter().for_each(|v| invalidate(v));
}

/// Every view is drawn again: a setting changed, and the buttons say how long to hold their keys ([`hold_ms`]).
pub fn draw_all() {
    let views: Vec<String> = with(|s| s.views.keys().cloned().collect());
    views.iter().for_each(|v| invalidate(v));
}

/// The session, while it waits for the person: only then are there prompts.
fn waiting(id: &str) -> Option<Session> {
    sessions::get(id).filter(|s| s.managed && s.agent == "claude" && s.status == "idle")
}

/// The sessions changed.
pub fn follow() {
    let ids: Vec<String> = with(|s| {
        let State { views, sessions: kept } = s;
        // Of a session that is gone, nothing is kept.
        kept.retain(|id, _| views.values().any(|v| v == id) || sessions::get(id).is_some());
        kept.keys().cloned().collect()
    });
    for id in ids {
        look(&id, false);
        draw(&id);
    }
}

/// Predicts for the session when it waits, a view shows it, and it moved since the last time; `again`: also when that
/// failed.
fn look(id: &str, again: bool) {
    let session = waiting(id);
    let at = session.as_ref().map(|s| s.last_activity_at.unwrap_or(0));
    let turn = with(|s| {
        let State { views, sessions } = s;
        let shown = sessions.entry(id.to_owned()).or_default();
        if let Some(sent) = &mut shown.sent {
            if sent.at != at {
                shown.sent = None;
            } else {
                let queued = session.as_ref().is_some_and(|s| s.pending_inputs > 0);
                if queued || sent.queued {
                    sent.since = now();
                }
                sent.queued = queued;
            }
        }
        let same = shown.at == at && !(again && matches!(shown.said, Said::Failed(_)));
        if at.is_none() || same || !views.values().any(|v| v == id) {
            return None;
        }
        shown.at = at;
        shown.turn += 1;
        let before = match std::mem::take(&mut shown.said) {
            Said::Ready(p) => Some(p),
            Said::Reading(before) => before,
            _ => None,
        };
        shown.said = Said::Reading(before);
        Some(shown.turn)
    });
    if let (Some(session), Some(at), Some(turn)) = (session, at, turn) {
        spawn(predict(session, at, turn));
    }
}

async fn predict(session: Session, at: u64, turn: u64) {
    let id = session.id.clone();
    // False once a later reading took its place.
    let say = |said: Said| {
        let current = with(|s| {
            let shown = s.sessions.get_mut(&id).filter(|shown| shown.turn == turn);
            shown.map(|shown| shown.said = said).is_some()
        });
        if current {
            draw(&id);
        }
        current
    };
    #[expect(clippy::cast_precision_loss, reason = "a time in milliseconds is below 2^53")]
    let asked = match predict::read(session, at as f64).await {
        Ok(Some(asked)) => asked,
        Ok(None) => {
            say(Said::Nothing);
            return;
        }
        Err(e) => {
            say(Said::Failed(why(e)));
            return;
        }
    };
    let reply = asked.reply().to_owned();
    if with(|s| {
        s.sessions
            .get(&id)
            .is_some_and(|shown| shown.done.as_ref() == Some(&reply))
    }) {
        // The reply is still the one done with: there is nothing to ask for.
        let prompts = Rc::default();
        say(Said::Ready(Rc::new(Prediction { reply, prompts })));
        return;
    }
    if !say(Said::Predicting) {
        return;
    }
    let said = match asked.prompts().await {
        Ok(prompts) => Said::Ready(Rc::new(Prediction { reply, prompts })),
        Err(e) => Said::Failed(why(e)),
    };
    say(said);
}

fn why(e: PluginError) -> String {
    match e {
        PluginError::User(message) => message,
        PluginError::Internal(message) => {
            host::log(LogLevel::Error, &message);
            FAILED.into()
        }
    }
}

/// How long to hold a key, in milliseconds: 2,500 when the setting holdSeconds is not a number, else within its range.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "from 500 to 10,000"
)]
fn hold_ms() -> u32 {
    let settings = host::settings();
    let seconds = settings.get("holdSeconds").and_then(Value::as_f64).unwrap_or(2.5);
    (seconds * 1000.0).round().clamp(500.0, 10_000.0) as u32
}

pub struct Suggestions {
    instance: String,
    context: Context,
}

impl View for Suggestions {
    fn new(instance: String, context: Context) -> Self {
        let view = Self { instance, context };
        view.watch(true);
        view
    }

    fn update(&self, before: &ViewContext) {
        let id = |c: &ViewContext| c.session.as_ref().map(|s| s.id.clone());
        self.watch(id(before) != id(&self.context.get()));
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let context = self.context.get();
        let session = context.session.as_ref().filter(|s| waiting(&s.id).is_some());
        let Some(id) = session.map(|s| &s.id) else {
            return t.nothing();
        };
        let nothing = Shown::default();
        with(|s| {
            let shown = s.sessions.get(id).unwrap_or(&nothing);
            let left = |p: &&Rc<Prediction>| !p.prompts.is_empty() && shown.done.as_ref() != Some(&p.reply);
            let hold = hold_ms();
            match &shown.said {
                Said::Nothing => t.nothing(),
                Said::Reading(before) => match before.as_ref().filter(left) {
                    // They can be of the reply before: none is sent until that is known.
                    Some(p) => draw_prompts(t, id, p, hold, false),
                    // Most often the reply is the one done with, of which nothing is said.
                    None if shown.done.is_some() => t.nothing(),
                    None => t.progress(PREDICTING),
                },
                Said::Predicting => t.progress(PREDICTING),
                Said::Ready(p) => match Some(p).filter(left) {
                    Some(p) => draw_prompts(t, id, p, hold, true),
                    None => t.nothing(),
                },
                Said::Failed(why) => {
                    let retry = Action::Retry { session: id.clone() };
                    t.row([
                        t.text(why).small().tone(Tone::Danger),
                        t.button("もう一度", retry.json()).ghost(),
                    ])
                }
            }
        })
    }

    async fn handle(&self, event: UiEvent, screen: Screen) -> Result<(), PluginError> {
        let action = serde_json::from_str(&event.action);
        match action.map_err(|e| PluginError::internal(format!("action: {e}")))? {
            Action::Send { session, reply, prompt } => send(&session, reply, &prompt, &screen)?,
            Action::Close { session, reply } => {
                with(|s| {
                    if let Some(shown) = s.sessions.get_mut(&session).filter(|shown| shown.has(&reply)) {
                        shown.done = Some(reply);
                    }
                });
                draw(&session);
            }
            Action::Retry { session } => {
                look(&session, true);
                draw(&session);
            }
        }
        Ok(())
    }
}

impl Suggestions {
    /// `anew`: it comes to the session, and tries again what failed.
    fn watch(&self, anew: bool) {
        let session = self.context.get().session.as_ref().map(|s| s.id.clone());
        with(|s| match &session {
            Some(id) => s.views.insert(self.instance.clone(), id.clone()),
            None => s.views.remove(&self.instance),
        });
        if let Some(id) = session {
            look(&id, anew);
        }
    }
}

impl Drop for Suggestions {
    fn drop(&mut self) {
        with(|s| s.views.remove(&self.instance));
    }
}

impl Shown {
    /// Its prompts are those for `reply`.
    fn has(&self, reply: &str) -> bool {
        matches!(&self.said, Said::Ready(p) | Said::Reading(Some(p)) if p.reply == reply)
    }

    /// Whether a prompt shown for `reply` is to be sent, not when they were used or put away meanwhile (on another
    /// screen); or why it cannot be.
    fn takes(&self, reply: &str) -> Result<bool, PluginError> {
        if self.done.as_deref() == Some(reply) {
            return Ok(false);
        }
        match &self.said {
            Said::Ready(p) if p.reply == reply => Ok(true),
            Said::Reading(_) => Err(PluginError::user(
                "新しい返答が無いかを確かめているので、送りませんでした。",
            )),
            _ => Err(PluginError::user("次の返答が届いたので、送りませんでした。")),
        }
    }
}

fn draw_prompts<'t>(t: &'t Tree, session: &str, p: &Prediction, hold: u32, ready: bool) -> NodeRef<'t> {
    let mut parts = vec![t.icon("sparkles")];
    parts.extend((1..).zip(p.prompts.iter()).map(|(n, prompt)| {
        let send = Action::Send {
            session: session.into(),
            reply: p.reply.clone(),
            prompt: prompt.clone(),
        };
        let seconds = f64::from(hold) / 1000.0;
        let button = t
            .button(format!("{n}　{prompt}"), send.json())
            .tooltip(format!(
                "「{prompt}」を送る（{n} のキーを {seconds} 秒押し続けても送る）"
            ))
            .shortcut(Shortcut::new(n.to_string()).hold(Duration::from_millis(hold.into())))
            .key(format!("{}:{n}", p.reply));
        if ready { button } else { button.disabled() }
    }));
    let close = Action::Close {
        session: session.into(),
        reply: p.reply.clone(),
    };
    let close = t.button("", close.json()).icon("x").tooltip("候補を閉じる");
    parts.push(close.ghost());
    t.row(parts)
}

/// Sends a prompt shown for `reply` to the session, once, unless there may be another reply by now.
fn send(session: &str, reply: String, prompt: &str, screen: &Screen) -> Result<(), PluginError> {
    if waiting(session).is_none() {
        return Err(PluginError::user(
            "セッションが指示を待っていないので、送りませんでした。",
        ));
    }
    let nothing = Shown::default();
    let (at, takes) = with(|s| {
        let shown = s.sessions.get(session).unwrap_or(&nothing);
        (shown.at, shown.takes(&reply))
    });
    if !takes? {
        return Ok(());
    }
    screen.send_input(&host::machine().id, session, prompt)?;
    with(|s| {
        if let Some(shown) = s.sessions.get_mut(session) {
            shown.done = Some(reply);
            shown.sent = Some(Sent {
                at,
                since: now(),
                queued: false,
            });
        }
    });
    draw(session);
    spawn(show_again(session.to_owned(), at));
    Ok(())
}

/// Shows the prompts of a session again when what was sent of them at `at` does not reach it.
async fn show_again(session: String, at: Option<u64>) {
    loop {
        // Whether it moved, or the message is still on its way.
        look(&session, false);
        let left = with(|s| {
            let shown = s.sessions.get_mut(&session)?;
            let sent = shown.sent.as_ref().filter(|sent| sent.at == at)?;
            let left = REACHES.saturating_sub(Duration::from_millis(now().saturating_sub(sent.since)));
            if left.is_zero() {
                (shown.sent, shown.done) = (None, None);
            }
            Some(left)
        });
        match left {
            None => return,
            Some(Duration::ZERO) => return draw(&session),
            Some(left) => sleep(left).await,
        }
    }
}
