// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The prompts the person is likely to send next, predicted from the end of a session's conversation. gasho-daemon gives
//! the conversation (sessions.messages), and a Claude Code started with -p in the data-dir, where gasho-daemon does not
//! take it for a session, is asked for the prompts, with no tools and no hooks. With the setting learn on, what the
//! person sent after earlier replies (history.rs) goes in as examples, those of the session's folder first.

use std::cell::{OnceCell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::host::{self, LogLevel};
use gasho_plugin::daemon::process::{self, RunOptions};
use gasho_plugin::daemon::sessions::{self, Message};
use gasho_plugin::tasks::Stop;
use gasho_plugin::view::Session;
use serde_json::Value;

use crate::history::{self, Pending};
use crate::prompt::{Limits, args_of, failure, is_reply, prompt_of, prompts_of, reply_of, sent_after};

/// How long Claude Code may take.
const RUN_MS: u32 = 90_000;
const MAX_OUTPUT: u32 = 1024 * 1024;
/// The examples given to the model.
const EXAMPLES: usize = 8;
/// How much of the conversation is looked at, for the reply predicted for before: the most gasho-daemon gives.
const MESSAGES: u32 = 50;
const KNOWN_MAX: usize = 100;

type Answer = Result<Rc<[String]>, PluginError>;

/// A run of Claude Code, and what it gave once it is over.
#[derive(Default)]
struct Run {
    answer: OnceCell<Answer>,
    over: Stop,
}

gasho_plugin::part_static! {
    /// The answers already given and those on their way, the oldest first, by session, its last reply and the settings:
    /// an answer made before the settings changed is not given after, and what is recorded with no new reply (how long
    /// the turn took, a command) starts no other run.
    static KNOWN: RefCell<VecDeque<(String, Rc<Run>)>> = RefCell::default();
}

/// The last reply of a session, and what its prediction is made of.
pub struct Asked {
    session: Session,
    at: f64,
    model: &'static str,
    limits: Limits,
    learn: bool,
    /// The end of the conversation, the oldest message first.
    said: Vec<Message>,
    /// The id of the last reply.
    reply: String,
    /// Its text.
    last: String,
}

/// Reads the last reply of `session`; none when the conversation does not end with one, which can be recorded a moment
/// later. `at`: the time of the session's last activity, which the history keeps as the reply's.
pub async fn read(session: Session, at: f64) -> Result<Option<Asked>, PluginError> {
    let settings = host::settings();
    let said = sessions::messages(&session.id, MESSAGES).await?;
    let Some(last) = said.last().filter(|m| is_reply(m)) else {
        return Ok(None);
    };
    Ok(Some(Asked {
        at,
        model: match settings.get("model").and_then(Value::as_str) {
            Some("sonnet") => "sonnet",
            _ => "haiku",
        },
        limits: Limits::of(&settings),
        // On unless it is false.
        learn: settings.get("learn") != Some(&Value::Bool(false)),
        reply: last.id.clone().unwrap_or_else(|| at.to_string()),
        last: last.text.clone(),
        said,
        session,
    }))
}

impl Asked {
    pub fn reply(&self) -> &str {
        &self.reply
    }

    /// The prompts the person is likely to send next, the likeliest first: those already given for the reply, or those
    /// of the run under way for it, else of a new one.
    pub async fn prompts(&self) -> Answer {
        let Limits { count, chars } = self.limits;
        let key = format!(
            "{}@{}:{}:{count}:{chars}:{}",
            self.session.id, self.reply, self.model, self.learn
        );
        let had = KNOWN.with(|known| {
            known
                .borrow()
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, run)| run.clone())
        });
        if let Some(run) = had {
            run.over.stopped().await;
            let stopped = || Err(PluginError::internal("the prediction ended without an answer"));
            return run.answer.get().cloned().unwrap_or_else(stopped);
        }
        let run = Rc::new(Run::default());
        KNOWN.with(|known| {
            let mut known = known.borrow_mut();
            known.push_back((key, run.clone()));
            if known.len() > KNOWN_MAX {
                known.pop_front();
            }
        });
        let answer = self.ask().await.map(Rc::from);
        if answer.is_err() {
            // A failure is not kept: the next showing tries again.
            KNOWN.with(|known| known.borrow_mut().retain(|(_, r)| !Rc::ptr_eq(r, &run)));
        }
        let _ = run.answer.set(answer.clone());
        run.over.stop();
        answer
    }

    /// Runs Claude Code: the prompts for the last reply, which the history keeps.
    async fn ask(&self) -> Result<Vec<String>, PluginError> {
        let prompt = self.prompt();
        let options = RunOptions {
            cwd: Some(host::data_dir()),
            env: vec![("NO_COLOR".into(), "1".into())],
            timeout_ms: Some(RUN_MS),
            max_output: Some(MAX_OUTPUT),
            ..RunOptions::default()
        };
        let out = process::run("claude", args_of(&prompt, self.model), options).await;
        let prompts = prompts_of(&out.map_err(|e| failure(&e))?.stdout, self.limits);
        if self.learn {
            let pending = Pending {
                cwd: self.session.cwd.clone(),
                at: self.at,
                reply: reply_of(&self.last),
                prompts: prompts.clone(),
            };
            if let Err(e) = history::keep_pending(&self.session.id, pending) {
                host::log(
                    LogLevel::Warn,
                    &format!("could not keep the suggestions in the history: {e}"),
                );
            }
        }
        Ok(prompts)
    }

    /// What Claude Code is asked. Records first what the person sent after the session's previous suggestions, for the
    /// examples. The history only helps: when it cannot be read or written, the prediction goes on without it.
    fn prompt(&self) -> String {
        let Session { id, cwd, .. } = &self.session;
        let history = self
            .learn
            .then(|| history::record_sent(id, self.at, |reply| sent_after(&self.said, reply)));
        let history = history.transpose().unwrap_or_else(|e| {
            host::log(LogLevel::Warn, &format!("could not read the history: {e}"));
            None
        });
        let examples = history.as_ref().map(|h| h.examples_for(cwd, EXAMPLES));
        prompt_of(&self.said, self.limits, &examples.unwrap_or_default())
    }
}
