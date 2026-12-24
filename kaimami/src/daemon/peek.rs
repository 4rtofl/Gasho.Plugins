// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A peek at a session (README.md「覗くたびにすること」): a copy of it, which gasho-daemon makes, asks once and cleans up
//! after (sessions::ask_copy). Peeks of a session with the same question share one copy while it runs, and the others
//! wait for their turn (slots.rs). A copy is let go of, and so stopped, once nobody waits for it.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::host;
use gasho_plugin::daemon::sessions::{AskOptions, ask_copy, can_ask_copy};
use gasho_plugin::js::trim;
use gasho_plugin::tasks::Stop;
use gasho_plugin::text::{js_head, js_len};
use gasho_plugin::time::{now, with_timeout};
use gasho_plugin::view::Session;
use serde_json::{Value, json};

use crate::history::{SavedPeek, keep};
use crate::prompt::prompt_of;
use crate::slots::{Place, Slots};

/// The agents whose sessions can be forked, and so peeked at (types.ts).
const AGENTS: [&str; 3] = ["claude", "codex", "antigravity"];
/// The longest question the person can write (types.ts).
pub const MAX_QUESTION: usize = 1000;
/// How long the method peek may take (gasho-plugin.json): then nobody waits for its answer.
const METHOD: Duration = Duration::from_secs(120);

pub const NO_SESSION: &str = "セッションが見つかりません。";
const BAD_ID: &str = "セッションの ID が正しくありません。";
const BAD_WAITER: &str = "覗く手続きの ID が正しくありません。";
const TOO_LONG: &str = "質問は 1000 字までです。";
const STOPPED: &str = "覗くのを止めました。";

/// Whether an id of a session or of a peek is of the shape of one, as it goes into a path.
pub fn is_id(id: &str) -> bool {
    (1..=128).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

pub fn checked_id(session: &Session) -> Result<&str, PluginError> {
    if is_id(&session.id) {
        Ok(&session.id)
    } else {
        Err(PluginError::user(BAD_ID))
    }
}

/// `/^[\w.:[\]/-]{1,100}$/`
fn is_model(model: &str) -> bool {
    (1..=100).contains(&model.len())
        && model
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.:[]/-".contains(&c))
}

fn is_short(question: &str) -> bool {
    js_len(question) <= MAX_QUESTION
}

/// "home", or a UUID.
fn is_account(account: &str) -> bool {
    account == "home" || (account.len() == 36 && account.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f' | b'-')))
}

/// A setting that is a whole number, kept in its range (gasho-plugin.json); its default when it is not a number.
fn number(setting: Option<&Value>, default: u64, min: u64, max: u64) -> u64 {
    match setting.and_then(Value::as_f64) {
        // Math.round
        Some(v) => (v + 0.5).floor().clamp(min as f64, max as f64) as u64,
        None => default,
    }
}

/// A param that may be left out, and is a text when it is there.
fn text<'a>(params: &'a Value, key: &str, ok: fn(&str) -> bool, why: &str) -> Result<Option<&'a str>, PluginError> {
    match params.get(key) {
        None => Ok(None),
        Some(v) => match v.as_str().filter(|t| ok(t)) {
            None => Err(PluginError::user(why)),
            text => Ok(text),
        },
    }
}

/// What the peeks that share a copy have in common.
#[derive(Clone, PartialEq)]
struct Question {
    session: String,
    question: String,
    /// Claude Code: the model of the setting, none for the session's. The others: the session's, as the browser has it.
    model: Option<String>,
}

type Answer = Result<SavedPeek, PluginError>;

/// A copy, running or waiting for its turn, and the peeks that wait for its answer.
struct Copy {
    of: Question,
    waiters: RefCell<Vec<Waiter>>,
    turn: Stop,
    /// Nobody waits for it.
    stop: Stop,
    /// `answer` is there.
    done: Stop,
    answer: RefCell<Option<Answer>>,
}

struct Waiter {
    /// The browser's id of the peek.
    id: String,
    left: Stop,
}

/// The peeks of this part.
pub struct Peeks {
    pub data_dir: PathBuf,
    /// The part is being stopped.
    pub closing: Stop,
    slots: Rc<Slots>,
    /// Those without an answer yet, in the order they were asked for.
    copies: RefCell<Vec<Rc<Copy>>>,
}

/// A peek that waits, until it is dropped: when it has its answer, and when nobody waits for that any more.
pub struct Waits {
    peeks: Rc<Peeks>,
    copy: Rc<Copy>,
    id: String,
    left: Stop,
}

impl Waits {
    /// Its copy is asked, and does not wait for its turn.
    pub fn has_turn(&self) -> bool {
        self.copy.turn.is_stopped()
    }

    /// Waits until its copy is asked, or the peek is stopped.
    pub async fn turn(&self) {
        self.left.unless_stopped(self.copy.turn.stopped()).await;
    }

    pub async fn answer(&self) -> Answer {
        let done = self.left.unless_stopped(self.copy.done.stopped()).await;
        let answer = done.and_then(|()| self.copy.answer.borrow().clone());
        answer.unwrap_or_else(|| Err(PluginError::user(STOPPED)))
    }
}

impl Drop for Waits {
    fn drop(&mut self) {
        self.peeks.leave(&self.copy, &self.id);
    }
}

impl Peeks {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            data_dir,
            closing: Stop::new(),
            slots: Rc::default(),
            copies: RefCell::default(),
        }
    }

    /// `peek`: what a copy of the session of the call answered.
    pub async fn peek(self: &Rc<Self>, params: &Value, session: Option<&Session>) -> Result<Value, PluginError> {
        let session = session.ok_or_else(|| PluginError::user(NO_SESSION))?;
        let waiter = text(params, "waiter", is_id, BAD_WAITER)?.ok_or_else(|| PluginError::user(BAD_WAITER))?;
        let question = text(params, "question", is_short, TOO_LONG)?;
        let model = text(params, "model", is_model, "セッションのモデルが正しくありません。")?;
        text(
            params,
            "account",
            is_account,
            "セッションのアカウントが正しくありません。",
        )?;
        let waits = self.ask(session, waiter, question.unwrap_or_default(), model)?;
        let answer = with_timeout(METHOD, waits.answer()).await;
        let peek = answer.unwrap_or_else(|_| Err(PluginError::user(STOPPED)))?;
        Ok(json!({ "answer": peek.answer, "at": peek.at }))
    }

    /// A peek at `session`, shared with the same question asked meanwhile. `waiter`: its id, unlike those of the others.
    /// `model`: the session's.
    pub fn ask(
        self: &Rc<Self>,
        session: &Session,
        waiter: &str,
        question: &str,
        model: Option<&str>,
    ) -> Result<Waits, PluginError> {
        if !AGENTS.contains(&&*session.agent) {
            return Err(PluginError::user("このエージェントのセッションは覗けません。"));
        }
        let id = checked_id(session)?;
        if !is_short(question) {
            return Err(PluginError::user(TOO_LONG));
        }
        if self.copy_of(waiter).is_some() {
            return Err(PluginError::user("この覗きは、もう動いています。"));
        }
        can_ask_copy(id).map_err(PluginError::user)?;

        let settings = host::settings();
        let of_setting = || {
            settings
                .get("model")?
                .as_str()
                .filter(|m| ["haiku", "sonnet"].contains(m))
        };
        let of = Question {
            session: id.to_owned(),
            question: trim(question).to_owned(),
            model: if session.agent == "claude" { of_setting() } else { model }.map(str::to_owned),
        };
        let shared = self.copies.borrow().iter().find(|c| c.of == of).cloned();
        let copy = shared.unwrap_or_else(|| self.start(of, session.agent == "claude"));
        let left = Stop::new();
        copy.waiters.borrow_mut().push(Waiter {
            id: waiter.to_owned(),
            left: left.clone(),
        });
        Ok(Waits {
            peeks: self.clone(),
            copy,
            id: waiter.to_owned(),
            left,
        })
    }

    /// `cancel`: the panel was closed, or its peek stopped.
    pub fn cancel(&self, params: &Value) -> Result<(), PluginError> {
        let waiter = params.get("waiter").and_then(Value::as_str);
        let waiter = waiter.ok_or_else(|| PluginError::user(BAD_WAITER))?;
        if let Some(copy) = self.copy_of(waiter) {
            self.leave(&copy, waiter);
        }
        Ok(())
    }

    /// `waiting`: the peeks that wait for their turn, by their browsers' ids.
    pub fn waiting(&self) -> Vec<String> {
        let copies = self.copies.borrow();
        let queued = copies.iter().filter(|c| !c.turn.is_stopped());
        queued
            .flat_map(|c| c.waiters.borrow().iter().map(|w| w.id.clone()).collect::<Vec<_>>())
            .collect()
    }

    /// Stops every peek: the part is stopped.
    pub fn stop(&self) {
        self.closing.stop();
        for copy in self.copies.take() {
            copy.waiters.borrow().iter().for_each(|w| w.left.stop());
            copy.stop.stop();
        }
    }

    /// The copy that the peek `waiter` waits for.
    fn copy_of(&self, waiter: &str) -> Option<Rc<Copy>> {
        let copies = self.copies.borrow();
        let has = |c: &&Rc<Copy>| c.waiters.borrow().iter().any(|w| w.id == waiter);
        copies.iter().find(has).cloned()
    }

    /// The peek `waiter` waits for `copy` no longer; the copy stops once nobody does.
    fn leave(&self, copy: &Rc<Copy>, waiter: &str) {
        copy.waiters.borrow_mut().retain(|w| {
            if w.id == waiter {
                w.left.stop();
            }
            w.id != waiter
        });
        if copy.waiters.borrow().is_empty() {
            // The same question asked from now on is not given to a copy that stops.
            self.forget(copy);
            copy.stop.stop();
        }
    }

    fn forget(&self, copy: &Rc<Copy>) {
        self.copies.borrow_mut().retain(|c| !Rc::ptr_eq(c, copy));
    }

    /// Starts a copy, or puts it in the queue.
    fn start(self: &Rc<Self>, of: Question, is_claude: bool) -> Rc<Copy> {
        // Read when the peek starts: they may change while it waits for its turn.
        let settings = host::settings();
        let max_chars = number(settings.get("maxChars"), 600, 100, 2000);
        let options = AskOptions {
            // The others are asked with the session's model, which gasho-daemon knows.
            model: of.model.clone().filter(|_| is_claude),
            effort: None,
            timeout_ms: Some(number(settings.get("timeoutSeconds"), 90, 10, 110) as u32 * 1000),
        };
        let place = self.slots.place(&of.session);
        let copy = Rc::new(Copy {
            of,
            waiters: RefCell::default(),
            turn: place.turn.clone(),
            stop: Stop::new(),
            done: Stop::new(),
            answer: RefCell::default(),
        });
        self.copies.borrow_mut().push(copy.clone());
        let (peeks, asked) = (self.clone(), copy.clone());
        gasho_plugin::spawn(async move {
            let ask = peeks.ask_copy(&asked.of, place, max_chars, options);
            // Stopped, it lets go of the copy, and gasho-daemon stops it and removes what it made.
            if let Some(answer) = asked.stop.unless_stopped(ask).await {
                peeks.forget(&asked);
                *asked.answer.borrow_mut() = Some(answer);
                asked.done.stop();
            }
        });
        copy
    }

    /// Asks a copy once its turn comes, and keeps its answer: once for the peeks that share it.
    async fn ask_copy(&self, of: &Question, place: Place, max_chars: u64, options: AskOptions) -> Answer {
        place.turn.stopped().await;
        let at = now();
        let asked = ask_copy(&of.session, &prompt_of(&of.question, max_chars), options)?;
        let answer = asked.answer().await?;
        let peek = SavedPeek {
            question: of.question.clone(),
            answer: cut(answer, max_chars as usize * 3),
            at: at.into(),
        };
        keep(&self.data_dir, &of.session, peek.clone());
        Ok(peek)
    }
}

/// A longer answer is cut: about the setting maxChars was asked for.
fn cut(answer: String, max: usize) -> String {
    if js_len(&answer) > max {
        js_head(&answer, max) + "…"
    } else {
        answer
    }
}
