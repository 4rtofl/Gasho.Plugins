// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A peek at a session (README.md「覗くたびにすること」): a copy of it, which gasho-daemon makes, asks once and cleans up
//! after (sessions::ask_copy). Peeks of a session with the same question share one copy while it runs, and the others
//! wait for their turn (slots.rs). A copy is let go of, and so stopped, once nobody waits for it.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::host;
use gasho_plugin::daemon::sessions::{AskOptions, ask_copy, can_ask_copy};
use gasho_plugin::js::trim;
use gasho_plugin::tasks::Stop;
use gasho_plugin::text::{js_head, js_len};
use gasho_plugin::time::now;
use gasho_plugin::view::Session;
use serde_json::Value;

use crate::history::{SavedPeek, keep};
use crate::prompt::prompt_of;
use crate::slots::{Place, Slots};

/// The agents whose sessions can be forked, and so peeked at.
const AGENTS: [&str; 3] = ["claude", "codex", "antigravity"];
/// The longest question the person can write.
pub const MAX_QUESTION: usize = 1000;
pub const NO_SESSION: &str = "セッションが見つかりません。";
const BAD_ID: &str = "セッションの ID が正しくありません。";
const TOO_LONG: &str = "質問は 1000 字までです。";
const STOPPED: &str = "覗くのを止めました。";

/// Whether an id of a session is of the shape of one, as it goes into a path.
pub fn is_id(id: &str) -> bool {
    (1..=128).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

/// A setting that is a whole number, kept in its range (gasho-plugin.json); its default when it is not a number.
fn number(setting: Option<&Value>, default: u64, min: u64, max: u64) -> u64 {
    match setting.and_then(Value::as_f64) {
        // Math.round
        Some(v) => (v + 0.5).floor().clamp(min as f64, max as f64) as u64,
        None => default,
    }
}

/// What the peeks that share a copy have in common.
#[derive(Clone, PartialEq)]
struct Question {
    session: String,
    question: String,
    /// Claude Code: the model of the setting, none for the session's. The others: the session's.
    model: Option<String>,
}

type Answer = Result<SavedPeek, PluginError>;

/// A copy, running or waiting for its turn, and the peeks that wait for its answer.
struct Copy {
    of: Question,
    /// How many wait for its answer.
    waiters: Cell<usize>,
    turn: Stop,
    /// Nobody waits for it, or the part is being stopped.
    stop: Stop,
    /// `answer` is there.
    done: Stop,
    answer: RefCell<Option<Answer>>,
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

/// A peek that waits for its answer, until it is left or dropped.
pub struct Waits {
    peeks: Rc<Peeks>,
    copy: Rc<Copy>,
    /// It is waited for no longer.
    left: Stop,
}

impl Waits {
    /// Its copy is asked, and does not wait for its turn.
    pub fn has_turn(&self) -> bool {
        self.copy.turn.is_stopped()
    }

    /// Waits until its copy is asked, or stopped.
    pub async fn turn(&self) {
        self.copy.stop.unless_stopped(self.copy.turn.stopped()).await;
    }

    pub async fn answer(&self) -> Answer {
        let done = self.copy.stop.unless_stopped(self.copy.done.stopped()).await;
        let answer = done.and_then(|()| self.copy.answer.borrow().clone());
        answer.unwrap_or_else(|| Err(PluginError::user(STOPPED)))
    }

    /// What `future` gives; none when the peek is left first.
    pub async fn unless_left<F: Future>(&self, future: F) -> Option<F::Output> {
        self.left.unless_stopped(future).await
    }

    /// Waits for it no longer. The copy stops at once when nobody else does: one that was not asked yet never is.
    pub fn leave(&self) {
        if self.left.is_stopped() {
            return;
        }
        self.left.stop();
        let waiters = &self.copy.waiters;
        waiters.set(waiters.get() - 1);
        if waiters.get() == 0 {
            // The same question asked from now on is not given to a copy that stops.
            self.peeks.forget(&self.copy);
            self.copy.stop.stop();
        }
    }
}

impl Drop for Waits {
    fn drop(&mut self) {
        self.leave();
    }
}

/// Whether `session` can be peeked at, and why not.
pub fn can_peek(session: Option<&Session>) -> Result<&Session, PluginError> {
    let session = session.ok_or_else(|| PluginError::user(NO_SESSION))?;
    if !AGENTS.contains(&&*session.agent) {
        return Err(PluginError::user("このエージェントのセッションは覗けません。"));
    }
    if !is_id(&session.id) {
        return Err(PluginError::user(BAD_ID));
    }
    can_ask_copy(&session.id).map_err(PluginError::user)?;
    Ok(session)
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

    /// A peek at `session`, shared with the same question asked meanwhile.
    pub fn ask(self: &Rc<Self>, session: Option<&Session>, question: &str) -> Result<Waits, PluginError> {
        let session = can_peek(session)?;
        if js_len(question) > MAX_QUESTION {
            return Err(PluginError::user(TOO_LONG));
        }
        let settings = host::settings();
        let of_setting = || {
            settings
                .get("model")?
                .as_str()
                .filter(|m| ["haiku", "sonnet"].contains(m))
        };
        let of = Question {
            session: session.id.clone(),
            question: trim(question).to_owned(),
            model: if session.agent == "claude" {
                of_setting().map(str::to_owned)
            } else {
                session.model.clone()
            },
        };
        let shared = self.copies.borrow().iter().find(|c| c.of == of).cloned();
        let copy = shared.unwrap_or_else(|| self.start(of, session.agent == "claude"));
        copy.waiters.set(copy.waiters.get() + 1);
        Ok(Waits {
            peeks: self.clone(),
            copy,
            left: Stop::new(),
        })
    }

    /// Stops every peek: the part is stopped.
    pub fn stop(&self) {
        self.closing.stop();
        for copy in self.copies.take() {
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
            waiters: Cell::default(),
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
