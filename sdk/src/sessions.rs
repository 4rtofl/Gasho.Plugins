// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The sessions of this working server, and what a plugin may do with them (WIT sessions). In a test, they are what
//! [`FakeHost::sessions`] was given, and what is asked of them is answered by [`FakeHost::on_launch`] and the like.

use std::collections::HashMap;

use crate::bindings::daemon::gasho::plugin::sessions as wit;
use crate::error::PluginError;
use crate::testing::{self, FakeHost, current, not_permitted};

#[path = "ask_copy.rs"]
mod ask_copy;

pub(crate) use ask_copy::Fake as FakeCopies;
pub use ask_copy::{Answer, AskCall, AskOptions, Asked, FakeCopy, ask_copy, can_ask_copy};

use crate::bindings::types::Timestamp;
pub use crate::view::Session;
pub use wit::{InputResult, LaunchError, Resumed, RunningTool, SessionActivity, Started};

// The bindings derive no Default.
#[allow(clippy::derivable_impls)]
impl Default for SessionActivity {
    fn default() -> Self {
        Self {
            turn_started_at: None,
            tool: None,
        }
    }
}

/// What to switch a session to before a message, for that session only, as the chat box's pickers do (WIT
/// sessions.input-options). What is none stays as it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InputOptions {
    /// Claude Code's model and effort level.
    pub model: Option<String>,
    pub effort: Option<String>,
    pub ultracode: Option<bool>,
    /// A model of an agent that lists its own (Codex, Antigravity), and one of its effort levels.
    pub agent_model: Option<String>,
    pub agent_effort: Option<String>,
}

impl From<InputOptions> for wit::InputOptions {
    fn from(o: InputOptions) -> Self {
        let out = Self::new();
        if let Some(v) = o.model {
            out.set_model(&v);
        }
        if let Some(v) = o.effort {
            out.set_effort(&v);
        }
        if let Some(v) = o.ultracode {
            out.set_ultracode(v);
        }
        if let Some(v) = o.agent_model {
            out.set_agent_model(&v);
        }
        if let Some(v) = o.agent_effort {
            out.set_agent_effort(&v);
        }
        out
    }
}

/// How to start a session (WIT sessions.launch-options): `LaunchOptions { name: …, ..LaunchOptions::new(cwd) }`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LaunchOptions {
    /// The folder it runs in, an absolute path.
    pub cwd: String,
    pub name: Option<String>,
    /// Answers "Yes, I trust this folder" when the agent asks.
    pub trust: bool,
    /// "claude" when none.
    pub agent: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// "chat": a conversation that belongs to no folder, with only searching and reading the Web.
    pub profile: Option<String>,
    /// The agent is told that Gasho draws tables and charts in its answers, as for the sessions the person starts.
    pub tables: bool,
}

impl LaunchOptions {
    pub fn new(cwd: impl Into<String>) -> Self {
        Self {
            cwd: cwd.into(),
            ..Default::default()
        }
    }
}

impl From<LaunchOptions> for wit::LaunchOptions {
    fn from(o: LaunchOptions) -> Self {
        let out = Self::new(&o.cwd);
        out.set_trust(o.trust);
        out.set_tables(o.tables);
        if let Some(v) = o.name {
            out.set_name(&v);
        }
        if let Some(v) = o.agent {
            out.set_agent(&v);
        }
        if let Some(v) = o.model {
            out.set_model(&v);
        }
        if let Some(v) = o.effort {
            out.set_effort(&v);
        }
        if let Some(v) = o.profile {
            out.set_profile(&v);
        }
        out
    }
}

/// The sessions gasho-daemon tracks, in no order of use.
pub fn all() -> Vec<Session> {
    match current() {
        Some(f) => f.0.borrow().sessions.all.clone(),
        None => wit::all().iter().map(Session::from).collect(),
    }
}

/// One of them.
pub fn get(id: &str) -> Option<Session> {
    match current() {
        Some(f) => f.0.borrow().sessions.all.iter().find(|s| s.id == id).cloned(),
        None => wit::get(id).as_ref().map(Session::from),
    }
}

/// What a session is working on: empty while it neither works nor waits for an answer.
pub fn activity(id: &str) -> SessionActivity {
    match current() {
        Some(f) => f.0.borrow().sessions.activity.get(id).cloned().unwrap_or_default(),
        None => wit::activity(id),
    }
}

/// Sends a message to a session, as the chat box does (needs the permission "session.input").
pub async fn send_input(id: &str, text: &str, options: InputOptions) -> Result<InputResult, PluginError> {
    match current() {
        Some(f) => {
            let call = InputCall {
                id: id.to_owned(),
                text: text.to_owned(),
                options,
            };
            f.asked(
                |s| &mut s.sessions.inputs,
                call,
                |_| Err(PluginError::User(not_permitted("session.input"))),
            )
            .await
        }
        None => wit::send_input(id.to_owned(), text.to_owned(), options.into()).await,
    }
}

/// Starts a session (needs "session.launch"): its id. It is in [`all`] a little later. A model or an effort level that is
/// none is the one the person picked in Gasho's settings.
pub async fn launch(options: LaunchOptions) -> Result<String, LaunchError> {
    match current() {
        Some(f) => f.launched(options).await.map(|s| s.id),
        None => wit::launch(options.into()).await,
    }
}

/// [`launch`], which also tells what did not work on the way ([`Started::warning`]). Since plugin API 2.2.
pub async fn start(options: LaunchOptions) -> Result<Started, LaunchError> {
    match current() {
        Some(f) => f.launched(options).await,
        None => wit::start(options.into()).await,
    }
}

/// Opens a conversation again, as a new session (needs "session.launch").
pub async fn resume(id: &str) -> Result<Resumed, PluginError> {
    match current() {
        Some(f) => {
            f.asked(
                |s| &mut s.sessions.resumes,
                id.to_owned(),
                |_| Err(PluginError::User(not_permitted("session.launch"))),
            )
            .await
        }
        None => wit::resume(id.to_owned()).await,
    }
}

/// Asks a hibernated session to come back (needs "session.launch").
pub async fn wake(id: &str) -> Result<(), PluginError> {
    match current() {
        Some(f) => {
            f.asked(
                |s| &mut s.sessions.wakes,
                id.to_owned(),
                |_| Err(PluginError::User(not_permitted("session.launch"))),
            )
            .await
        }
        None => wit::wake(id.to_owned()).await,
    }
}

/// Ends a session Gasho started, and takes it off Gasho (needs "session.remove").
pub async fn remove(id: &str) -> Result<(), PluginError> {
    match current() {
        Some(f) => {
            f.asked(
                |s| &mut s.sessions.removes,
                id.to_owned(),
                |_| Err(PluginError::User(not_permitted("session.remove"))),
            )
            .await
        }
        None => wit::remove(id.to_owned()).await,
    }
}

/// What the person sent in a conversation, or what the agent answered (WIT sessions.message).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Message {
    /// Its id in the agent's own record of the conversation (the last one's, when several were joined): the same each
    /// time.
    pub id: Option<String>,
    /// "user" or "assistant".
    pub role: String,
    /// All of its text.
    pub text: String,
    pub at: Option<Timestamp>,
}

/// The most messages [`messages`] gives.
const MAX_MESSAGES: u32 = 50;

/// The end of a session's conversation, the oldest message first (needs "session.read"): at most `max_messages` of them,
/// 50 at most. Left out: tools and their results, thinking, subagents, commands and their output, and what the agent
/// adds to a message by itself. Texts that one side wrote in a row are one message, with an empty line between them.
/// Since plugin API 2.1.
pub async fn messages(id: &str, max_messages: u32) -> Result<Vec<Message>, PluginError> {
    let Some(f) = current() else {
        let said = wit::messages(id.to_owned(), max_messages).await?;
        return Ok(said
            .iter()
            .map(|m| Message {
                id: m.id(),
                role: m.role(),
                text: m.text(),
                at: m.at(),
            })
            .collect());
    };
    let call = MessagesCall {
        id: id.to_owned(),
        max_messages,
    };
    let mut said = f
        .asked(
            |s| &mut s.sessions.messages,
            call,
            |_| Err(PluginError::User(not_permitted("session.read"))),
        )
        .await?;
    let most = max_messages.min(MAX_MESSAGES) as usize;
    said.drain(..said.len().saturating_sub(most));
    Ok(said)
}

/// A conversation the plugin read ([`messages`]), as the fake host keeps it ([`FakeHost::messages_read`]).
#[derive(Clone, Debug, PartialEq)]
pub struct MessagesCall {
    pub id: String,
    pub max_messages: u32,
}

/// A message the plugin sent to a session ([`send_input`]), as the fake host keeps it ([`FakeHost::inputs`]).
#[derive(Clone, Debug, PartialEq)]
pub struct InputCall {
    pub id: String,
    pub text: String,
    pub options: InputOptions,
}

/// What the fake host keeps of the sessions.
#[derive(Default)]
pub(crate) struct Fake {
    all: Vec<Session>,
    activity: HashMap<String, SessionActivity>,
    inputs: testing::Asked<InputCall, Result<InputResult, PluginError>>,
    launches: testing::Asked<LaunchOptions, Result<Started, LaunchError>>,
    resumes: testing::Asked<String, Result<Resumed, PluginError>>,
    wakes: testing::Asked<String, Result<(), PluginError>>,
    removes: testing::Asked<String, Result<(), PluginError>>,
    messages: testing::Asked<MessagesCall, Result<Vec<Message>, PluginError>>,
    copies: FakeCopies,
}

/// What is asked of sessions fails as without the permission, until the test answers it.
impl FakeHost {
    /// The sessions [`all`] gives from now on.
    pub fn sessions(&self, sessions: &[Session]) -> &Self {
        self.0.borrow_mut().sessions.all = sessions.to_vec();
        self
    }

    /// What the session `id` is working on from now on ([`activity`]).
    pub fn session_activity(&self, id: &str, activity: SessionActivity) -> &Self {
        self.0.borrow_mut().sessions.activity.insert(id.to_owned(), activity);
        self
    }

    /// What a message to a session gives ([`send_input`]).
    pub fn on_send_input(&self, f: impl FnMut(&InputCall) -> Result<InputResult, PluginError> + 'static) -> &Self {
        self.0.borrow_mut().sessions.inputs.on = Some(Box::new(f));
        self
    }

    /// What starting a session gives ([`start`], and [`launch`] its id). It does not put the session in [`all`].
    pub fn on_start(&self, f: impl FnMut(&LaunchOptions) -> Result<Started, LaunchError> + 'static) -> &Self {
        self.0.borrow_mut().sessions.launches.on = Some(Box::new(f));
        self
    }

    /// [`FakeHost::on_start`] with the id alone.
    pub fn on_launch(&self, mut f: impl FnMut(&LaunchOptions) -> Result<String, LaunchError> + 'static) -> &Self {
        self.on_start(move |o| f(o).map(|id| Started { id, warning: None }))
    }

    async fn launched(&self, options: LaunchOptions) -> Result<Started, LaunchError> {
        self.asked(
            |s| &mut s.sessions.launches,
            options,
            |_| Err(LaunchError::Failed(not_permitted("session.launch"))),
        )
        .await
    }

    /// What opening the conversation of a session again gives ([`resume`]).
    pub fn on_resume(&self, mut f: impl FnMut(&str) -> Result<Resumed, PluginError> + 'static) -> &Self {
        self.0.borrow_mut().sessions.resumes.on = Some(Box::new(move |id| f(id)));
        self
    }

    /// What asking a session to come back gives ([`wake`]).
    pub fn on_wake(&self, mut f: impl FnMut(&str) -> Result<(), PluginError> + 'static) -> &Self {
        self.0.borrow_mut().sessions.wakes.on = Some(Box::new(move |id| f(id)));
        self
    }

    /// What ending a session gives ([`remove`]).
    pub fn on_remove_session(&self, mut f: impl FnMut(&str) -> Result<(), PluginError> + 'static) -> &Self {
        self.0.borrow_mut().sessions.removes.on = Some(Box::new(move |id| f(id)));
        self
    }

    /// The conversation of a session ([`messages`]), the oldest message first: the plugin gets as many of the last ones
    /// as it asked for.
    pub fn on_messages(&self, f: impl FnMut(&MessagesCall) -> Result<Vec<Message>, PluginError> + 'static) -> &Self {
        self.0.borrow_mut().sessions.messages.on = Some(Box::new(f));
        self
    }

    /// The conversations the plugin read, in order.
    pub fn messages_read(&self) -> Vec<MessagesCall> {
        self.0.borrow().sessions.messages.calls.clone()
    }

    /// The messages the plugin sent, in order.
    pub fn inputs(&self) -> Vec<InputCall> {
        self.0.borrow().sessions.inputs.calls.clone()
    }

    /// The sessions the plugin asked to start, in order.
    pub fn launches(&self) -> Vec<LaunchOptions> {
        self.0.borrow().sessions.launches.calls.clone()
    }

    /// The ids the plugin asked to resume, in order.
    pub fn resumes(&self) -> Vec<String> {
        self.0.borrow().sessions.resumes.calls.clone()
    }

    /// The ids the plugin asked to wake, in order.
    pub fn wakes(&self) -> Vec<String> {
        self.0.borrow().sessions.wakes.calls.clone()
    }

    /// The ids of the sessions the plugin asked to end, in order.
    pub fn removed_sessions(&self) -> Vec<String> {
        self.0.borrow().sessions.removes.calls.clone()
    }
}
