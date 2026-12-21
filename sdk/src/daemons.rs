// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The working servers that have connected to the Gasho server, and the plugin's daemon part on each (WIT daemons): for
//! the hub part and the app part. [`call`] calls a method of the daemon part on one of them, with the caller "hub" or
//! "app".
//!
//! With the fake host ([`crate::testing::FakeHost`]), they are what the test gives it
//! ([`FakeHost::working_servers`], [`FakeHost::sessions`], [`FakeHost::worktrees`]), and a call is answered by
//! [`FakeHost::on_daemon_call`].

use crate::error::PluginError;
use crate::testing::{FakeHost, current};
use crate::view::{MachineInfo, Session, Worktree};

#[cfg(feature = "app")]
use crate::bindings::app::gasho::plugin::daemons as wit;
#[cfg(feature = "hub")]
use crate::bindings::hub::gasho::plugin::daemons as wit;

/// A working server that has connected to the Gasho server.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkingServer {
    pub machine: MachineInfo,
    /// Connected now.
    pub online: bool,
    /// The version of this plugin enabled there: none where it is not.
    pub plugin_version: Option<String>,
}

impl From<&wit::WorkingServer> for WorkingServer {
    fn from(w: &wit::WorkingServer) -> Self {
        Self {
            machine: w.machine(),
            online: w.online(),
            plugin_version: w.plugin_version(),
        }
    }
}

/// A call of a method of the daemon part ([`call`]), as the fake host keeps it ([`FakeHost::daemon_calls`]).
#[derive(Clone, Debug, PartialEq)]
pub struct DaemonCall {
    /// The id of the working server.
    pub machine: String,
    pub method: String,
    /// JSON.
    pub params: String,
}

/// Every working server that has connected to the Gasho server.
pub fn all() -> Vec<WorkingServer> {
    match current() {
        Some(f) => f.0.borrow().daemons.servers.clone(),
        None => wit::all().iter().map(WorkingServer::from).collect(),
    }
}

/// The sessions of all working servers (their `machine` says whose).
pub fn sessions() -> Vec<Session> {
    match current() {
        Some(f) => f.0.borrow().daemons.sessions.clone(),
        None => wit::sessions().iter().map(Session::from).collect(),
    }
}

/// The worktrees of all working servers.
pub fn worktrees() -> Vec<Worktree> {
    match current() {
        Some(f) => f.0.borrow().daemons.worktrees.clone(),
        None => wit::worktrees().iter().map(Worktree::from).collect(),
    }
}

/// Calls the method `method` of the plugin's daemon part on the working server `machine` (methods.call there): params
/// and result are JSON. A user error when the working server is not connected, or the plugin is not enabled there.
///
/// It is waited for with `.await`, in the component's own task: the host takes the part for waiting while the call is
/// with it, and not for being stuck.
pub async fn call(machine: &str, method: &str, params: &str) -> Result<String, PluginError> {
    match current() {
        Some(f) => f.daemon_call(DaemonCall {
            machine: machine.to_owned(),
            method: method.to_owned(),
            params: params.to_owned(),
        }),
        None => wit::call(machine.to_owned(), method.to_owned(), params.to_owned()).await,
    }
}

type OnCall = Box<dyn FnMut(&DaemonCall) -> Result<String, PluginError>>;

/// What the fake host keeps of the working servers.
#[derive(Default)]
pub(crate) struct Fake {
    servers: Vec<WorkingServer>,
    sessions: Vec<Session>,
    worktrees: Vec<Worktree>,
    calls: Vec<DaemonCall>,
    on_call: Option<OnCall>,
}

impl FakeHost {
    /// The working servers [`all`] gives from now on.
    pub fn working_servers(&self, servers: &[WorkingServer]) -> &Self {
        self.0.borrow_mut().daemons.servers = servers.to_vec();
        self
    }

    /// The sessions [`sessions`] gives from now on.
    pub fn sessions(&self, sessions: &[Session]) -> &Self {
        self.0.borrow_mut().daemons.sessions = sessions.to_vec();
        self
    }

    /// The worktrees [`worktrees`] gives from now on.
    pub fn worktrees(&self, worktrees: &[Worktree]) -> &Self {
        self.0.borrow_mut().daemons.worktrees = worktrees.to_vec();
        self
    }

    /// What a call of the daemon part gives ([`call`]): `f` is called once a call, after it is kept
    /// ([`FakeHost::daemon_calls`]). Without it, a call fails as one to a working server that is not connected.
    pub fn on_daemon_call(&self, f: impl FnMut(&DaemonCall) -> Result<String, PluginError> + 'static) -> &Self {
        self.0.borrow_mut().daemons.on_call = Some(Box::new(f));
        self
    }

    /// The calls of the daemon part the plugin made, in order.
    pub fn daemon_calls(&self) -> Vec<DaemonCall> {
        self.0.borrow().daemons.calls.clone()
    }

    fn daemon_call(&self, call: DaemonCall) -> Result<String, PluginError> {
        self.0.borrow_mut().daemons.calls.push(call.clone());
        // Not borrowed while it runs: it may read the host.
        let f = self.0.borrow_mut().daemons.on_call.take();
        let Some(mut f) = f else {
            return Err(PluginError::user(format!(
                "{} につながっていないため、呼べませんでした。",
                call.machine
            )));
        };
        let out = f(&call);
        self.0.borrow_mut().daemons.on_call.get_or_insert(f);
        out
    }
}
