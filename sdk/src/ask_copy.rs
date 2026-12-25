// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A question put to a copy of a session (WIT sessions.ask-copy), and the copies of a test ([`FakeHost::on_ask_copy`]).

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::time::Duration;

use crate::bindings::daemon::gasho::plugin::sessions as wit;
use crate::error::PluginError;
use crate::tasks::Stop;
use crate::testing::{self, FakeHost, current, not_permitted};
use crate::time::with_timeout;

/// How a copy is asked (WIT sessions.ask-options). What is none is as the session has it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AskOptions {
    /// A model of the session's agent in place of the session's own, and an effort level: Claude Code's sessions only.
    pub model: Option<String>,
    pub effort: Option<String>,
    /// 90 s when not set; from 10 s to 110 s.
    pub timeout_ms: Option<u32>,
}

impl From<AskOptions> for wit::AskOptions {
    fn from(o: AskOptions) -> Self {
        let out = Self::new();
        if let Some(v) = o.model {
            out.set_model(&v);
        }
        if let Some(v) = o.effort {
            out.set_effort(&v);
        }
        if let Some(v) = o.timeout_ms {
            out.set_timeout_ms(v);
        }
        out
    }
}

/// Whether a copy of the session can be asked ([`ask_copy`]), or why not, for the person. Since plugin API 2.1.
pub fn can_ask_copy(id: &str) -> Result<(), String> {
    match current() {
        Some(f) => f.can_ask(id),
        None => wit::can_ask_copy(id),
    }
}

/// Puts one question to a copy (a fork) of a session (needs "session.ask"): its agent runs once, with the session's
/// account and connection and without tools, and what it leaves is removed. The session itself does not see it. It runs
/// from now on: [`Asked::answer`] waits for its answer. Since plugin API 2.1.
pub fn ask_copy(id: &str, prompt: &str, options: AskOptions) -> Result<Asked, PluginError> {
    match current() {
        Some(f) => {
            let call = AskCall {
                id: id.to_owned(),
                prompt: prompt.to_owned(),
                options,
            };
            Ok(Asked(Copy::Fake(f.ask(call)?)))
        }
        None => Ok(Asked(Copy::Host(wit::ask_copy(id, prompt, options.into())?))),
    }
}

/// A question put to a copy of a session. Dropped before the answer came, the copy is stopped.
pub struct Asked(Copy);

enum Copy {
    Host(wit::Asked),
    Fake(FakeCopy),
}

impl Asked {
    /// Waits for the answer: the last message of the agent, whole.
    pub async fn answer(&self) -> Result<String, PluginError> {
        match &self.0 {
            Copy::Host(a) => a.answer().await,
            Copy::Fake(c) => {
                c.done.stopped().await;
                let answer = c.answer.borrow().clone();
                answer.unwrap_or_else(|| Err(PluginError::internal("the copy of the session ended without an answer")))
            }
        }
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        // The host stops the copy of a resource that is dropped.
        if let Copy::Fake(c) = &self.0
            && !c.is_answered()
        {
            c.stop.stop();
        }
    }
}

// ---- the fake ----

/// A question the plugin put to a copy of a session ([`ask_copy`]), as the fake host keeps it ([`FakeHost::copies`]).
#[derive(Clone, Debug, PartialEq)]
pub struct AskCall {
    pub id: String,
    pub prompt: String,
    pub options: AskOptions,
}

/// What a copy answers, after as long as it takes ([`crate::time::sleep`]).
pub type Answer = Pin<Box<dyn Future<Output = Result<String, PluginError>>>>;

/// A copy of a session the plugin asked. Clones are the same one.
#[derive(Clone)]
pub struct FakeCopy {
    pub call: AskCall,
    /// The plugin dropped it.
    stop: Stop,
    /// It has its answer.
    done: Stop,
    answer: Rc<RefCell<Option<Result<String, PluginError>>>>,
}

impl FakeCopy {
    /// The plugin dropped it before its answer came.
    pub fn is_stopped(&self) -> bool {
        self.stop.is_stopped()
    }

    /// Its answer came, or its failure.
    pub fn is_answered(&self) -> bool {
        self.done.is_stopped()
    }

    async fn run(self, answer: Answer) {
        let ms = self.call.options.timeout_ms.unwrap_or(90_000).clamp(10_000, 110_000);
        let limit = Duration::from_millis(ms.into());
        if let Some(out) = self.stop.unless_stopped(with_timeout(limit, answer)).await {
            let late = || {
                PluginError::User(format!(
                    "{} 秒のうちに答えが返らなかったので、止めました。",
                    limit.as_secs()
                ))
            };
            *self.answer.borrow_mut() = Some(out.unwrap_or_else(|_| Err(late())));
            self.done.stop();
        }
    }
}

/// What the fake host keeps of the copies.
#[derive(Default)]
pub(crate) struct Fake {
    asked: testing::Asked<AskCall, Result<Answer, PluginError>>,
    can: testing::Asked<String, Result<(), String>>,
    copies: Vec<FakeCopy>,
}

impl FakeHost {
    /// What a copy of a session answers ([`ask_copy`]), or why it does not start. Without it, no session's copy can be
    /// asked, as without the permission. A copy that takes longer than its time fails by the test's clock.
    ///
    /// ```
    /// # #[cfg(feature = "daemon")] {
    /// use gasho_plugin::daemon::sessions::{AskOptions, ask_copy};
    /// use gasho_plugin::testing::FakeHost;
    ///
    /// let host = FakeHost::new();
    /// host.on_ask_copy(|call| {
    ///     let answer = format!("{}？", call.prompt);
    ///     Ok(Box::pin(async move { Ok(answer) }))
    /// });
    /// let asked = ask_copy("s1", "いま", AskOptions::default()).unwrap();
    /// assert_eq!(host.run_until(asked.answer()).as_deref(), Ok("いま？"));
    /// # }
    /// ```
    pub fn on_ask_copy(&self, f: impl FnMut(&AskCall) -> Result<Answer, PluginError> + 'static) -> &Self {
        self.0.borrow_mut().sessions.copies.asked.on = Some(Box::new(f));
        self
    }

    /// Whether a copy of a session can be asked ([`can_ask_copy`]; [`ask_copy`] fails with it too): without it, each can
    /// once [`FakeHost::on_ask_copy`] says what they answer.
    pub fn on_can_ask_copy(&self, mut f: impl FnMut(&str) -> Result<(), String> + 'static) -> &Self {
        self.0.borrow_mut().sessions.copies.can.on = Some(Box::new(move |id| f(id)));
        self
    }

    /// The copies the plugin asked, in order: those that started.
    pub fn copies(&self) -> Vec<FakeCopy> {
        self.0.borrow().sessions.copies.copies.clone()
    }

    fn can_ask(&self, id: &str) -> Result<(), String> {
        let can = self.answer(|s| &mut s.sessions.copies.can, &id.to_owned());
        can.unwrap_or_else(|| match self.0.borrow().sessions.copies.asked.on {
            Some(_) => Ok(()),
            None => Err(not_permitted("session.ask")),
        })
    }

    fn ask(&self, call: AskCall) -> Result<FakeCopy, PluginError> {
        self.can_ask(&call.id).map_err(PluginError::User)?;
        let answer = self
            .answer(|s| &mut s.sessions.copies.asked, &call)
            .unwrap_or_else(|| Err(PluginError::User(not_permitted("session.ask"))))?;
        let copy = FakeCopy {
            call,
            stop: Stop::new(),
            done: Stop::new(),
            answer: Rc::default(),
        };
        self.run_beside(copy.clone().run(answer));
        self.0.borrow_mut().sessions.copies.copies.push(copy.clone());
        Ok(copy)
    }
}
