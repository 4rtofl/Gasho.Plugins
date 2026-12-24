// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A fake host, to test a plugin's parts on this machine's CPU (`cargo test`), with no component and no Gasho.
//!
//! [`FakeHost::new`] puts it in place of the host's imports on the thread that makes it (each test runs on its own):
//! the SDK's functions then answer from it ([`crate::daemon::host`], [`crate::daemon::process::run`],
//! [`crate::daemon::github`], `crate::app::host`, `crate::hub::host`, `crate::daemons`, [`crate::invalidate`], [`crate::spawn`]), and it
//! keeps what they were asked. The bindings
//! themselves ([`crate::bindings`]) are not faked: a part that calls them is tested in a host.
//!
//! ```
//! # #[cfg(feature = "daemon")] {
//! use gasho_plugin::daemon::process;
//! use gasho_plugin::testing::{FakeHost, block_on};
//!
//! let host = FakeHost::new();
//! host.on_run(|call| Ok(process::Output { stdout: format!("{} ran", call.command), stderr: String::new() }));
//! let out = block_on(process::run("claude", ["-p", "hi"], process::RunOptions::default())).unwrap();
//! assert_eq!(out.stdout, "claude ran");
//! assert_eq!(host.runs()[0].args, ["-p", "hi"]);
//! # }
//! ```

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use serde_json::Value;

use crate::bindings::types::{LogLevel, MachineInfo};
#[cfg(feature = "daemon")]
use crate::error::ExecError;
use crate::view::{Screen, ScreenAction};

#[cfg(feature = "daemon")]
use crate::daemon::{github, process};

/// A command the plugin ran (process.run).
#[cfg(feature = "daemon")]
#[derive(Clone, Debug, PartialEq)]
pub struct RunCall {
    pub command: String,
    pub args: Vec<String>,
    pub options: process::RunOptions,
}

/// A gh the plugin ran (github.read and github.write).
#[cfg(feature = "daemon")]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GithubCall {
    pub args: Vec<String>,
    /// github.write.
    pub write: bool,
    /// The repository its options named.
    pub repo: Option<String>,
    /// None of github.write.
    pub max_age_seconds: Option<u32>,
    pub timeout_ms: Option<u32>,
    pub max_output: Option<u32>,
}

#[cfg(feature = "daemon")]
type OnRun = Box<dyn FnMut(&RunCall) -> Result<process::Output, ExecError>>;
#[cfg(feature = "daemon")]
type OnGithub = Box<dyn FnMut(&GithubCall) -> Result<github::Output, ExecError>>;
type Task = Pin<Box<dyn Future<Output = ()>>>;

pub(crate) struct State {
    id: String,
    version: String,
    api: String,
    machine: MachineInfo,
    settings: Value,
    folders: Vec<String>,
    data_dir: String,
    now: Duration,
    uuids: u32,
    logs: Vec<(LogLevel, String)>,
    invalidated: Vec<String>,
    refreshes: u32,
    tasks: Vec<Task>,
    screen: Rc<RefCell<Vec<ScreenAction>>>,
    #[cfg(feature = "daemon")]
    runs: Vec<RunCall>,
    #[cfg(feature = "daemon")]
    on_run: Option<OnRun>,
    #[cfg(feature = "daemon")]
    github: Vec<GithubCall>,
    #[cfg(feature = "daemon")]
    on_github: Option<OnGithub>,
    #[cfg(any(feature = "hub", feature = "app"))]
    pub(crate) daemons: crate::daemons::Fake,
}

thread_local! {
    static CURRENT: RefCell<Option<FakeHost>> = const { RefCell::new(None) };
}

/// The fake host of this thread, when a test made one.
pub(crate) fn current() -> Option<FakeHost> {
    CURRENT.with(|c| c.borrow().clone())
}

/// A host for tests: what the plugin's imports answer, and what they were asked. Clones are the same host.
#[derive(Clone)]
pub struct FakeHost(pub(crate) Rc<RefCell<State>>);

impl Default for FakeHost {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeHost {
    /// A host in place of the real one on this thread, until another is made: the plugin "plugin" 0.0.0 on the working
    /// server "machine-1", with plugin API 2.0, no settings, and a data-dir of its own in the system's temporary folder.
    /// A command or a gh the plugin runs fails as not found until [`FakeHost::on_run`] or [`FakeHost::on_github`].
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let data_dir = std::env::temp_dir()
            .join(format!(
                "gasho-plugin-fake-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ))
            .to_string_lossy()
            .into_owned();
        let host = Self(Rc::new(RefCell::new(State {
            id: "plugin".into(),
            version: "0.0.0".into(),
            api: "2.0".into(),
            machine: MachineInfo {
                id: "machine-1".into(),
                name: "machine".into(),
            },
            settings: Value::Object(Default::default()),
            folders: Vec::new(),
            data_dir,
            now: Duration::from_millis(1_767_225_600_000),
            uuids: 0,
            logs: Vec::new(),
            invalidated: Vec::new(),
            refreshes: 0,
            tasks: Vec::new(),
            screen: Rc::default(),
            #[cfg(feature = "daemon")]
            runs: Vec::new(),
            #[cfg(feature = "daemon")]
            on_run: None,
            #[cfg(feature = "daemon")]
            github: Vec::new(),
            #[cfg(feature = "daemon")]
            on_github: None,
            #[cfg(any(feature = "hub", feature = "app"))]
            daemons: Default::default(),
        })));
        CURRENT.with(|c| *c.borrow_mut() = Some(host.clone()));
        host
    }

    /// The plugin's id and version (gasho-plugin.json).
    pub fn plugin(&self, id: &str, version: &str) -> &Self {
        let mut s = self.0.borrow_mut();
        s.id = id.into();
        s.version = version.into();
        self
    }

    /// The values of the settings (a JSON object), which host.settings gives from now on.
    pub fn settings(&self, settings: Value) -> &Self {
        self.0.borrow_mut().settings = settings;
        self
    }

    pub fn folders(&self, folders: &[&str]) -> &Self {
        self.0.borrow_mut().folders = folders.iter().map(|f| (*f).to_owned()).collect();
        self
    }

    pub fn machine(&self, id: &str, name: &str) -> &Self {
        self.0.borrow_mut().machine = MachineInfo {
            id: id.into(),
            name: name.into(),
        };
        self
    }

    /// The time of its clock, in milliseconds since the Unix epoch: 2026-01-01T00:00:00Z until set.
    pub fn now(&self, ms: u64) -> &Self {
        self.0.borrow_mut().now = Duration::from_millis(ms);
        self
    }

    /// Moves its clock on.
    pub fn advance(&self, by: Duration) -> &Self {
        self.0.borrow_mut().now += by;
        self
    }

    pub(crate) fn now_ms(&self) -> u64 {
        u64::try_from(self.0.borrow().now.as_millis()).unwrap_or(u64::MAX)
    }

    /// The next UUID of a row ([`crate::random_uuid`]).
    pub(crate) fn next_uuid(&self) -> String {
        let mut s = self.0.borrow_mut();
        s.uuids += 1;
        format!("00000000-0000-4000-8000-{:012}", s.uuids)
    }

    /// The plugin API the host serves ("2.0").
    pub fn api(&self, api: &str) -> &Self {
        self.0.borrow_mut().api = api.into();
        self
    }

    /// What a command the plugin runs gives: `f` is called once a command, after it is kept ([`FakeHost::runs`]).
    #[cfg(feature = "daemon")]
    pub fn on_run(&self, f: impl FnMut(&RunCall) -> Result<process::Output, ExecError> + 'static) -> &Self {
        self.0.borrow_mut().on_run = Some(Box::new(f));
        self
    }

    /// What a gh the plugin runs gives.
    #[cfg(feature = "daemon")]
    pub fn on_github(&self, f: impl FnMut(&GithubCall) -> Result<github::Output, ExecError> + 'static) -> &Self {
        self.0.borrow_mut().on_github = Some(Box::new(f));
        self
    }

    /// The commands the plugin ran, in order.
    #[cfg(feature = "daemon")]
    pub fn runs(&self) -> Vec<RunCall> {
        self.0.borrow().runs.clone()
    }

    /// The gh the plugin ran, in order.
    #[cfg(feature = "daemon")]
    pub fn github_calls(&self) -> Vec<GithubCall> {
        self.0.borrow().github.clone()
    }

    /// The views the plugin asked to draw again (ui-host.invalidate), in order.
    pub fn invalidated(&self) -> Vec<String> {
        self.0.borrow().invalidated.clone()
    }

    /// How many times the plugin asked for its contributions to be read again (ui-host.refresh).
    pub fn refreshes(&self) -> u32 {
        self.0.borrow().refreshes
    }

    /// What the plugin wrote to the log.
    pub fn logs(&self) -> Vec<(LogLevel, String)> {
        self.0.borrow().logs.clone()
    }

    /// A screen for a view's handle, which keeps what it is asked ([`FakeHost::screen_actions`]).
    pub fn screen(&self) -> Screen {
        Screen::fake(self.0.borrow().screen.clone())
    }

    /// What handlers asked of the screens of [`FakeHost::screen`], in order.
    pub fn screen_actions(&self) -> Vec<ScreenAction> {
        self.0.borrow().screen.borrow().clone()
    }

    /// The tasks the plugin started ([`crate::spawn`]) that have not run yet.
    pub fn pending_tasks(&self) -> usize {
        self.0.borrow().tasks.len()
    }

    /// Runs the tasks the plugin started ([`crate::spawn`]) to their end, with those they start.
    pub fn run_tasks(&self) {
        loop {
            let tasks = std::mem::take(&mut self.0.borrow_mut().tasks);
            if tasks.is_empty() {
                return;
            }
            for task in tasks {
                block_on(task);
            }
        }
    }

    /// The plugin's id.
    pub fn id(&self) -> String {
        self.0.borrow().id.clone()
    }

    /// The plugin's version.
    pub fn version(&self) -> String {
        self.0.borrow().version.clone()
    }

    /// The plugin API it serves.
    pub fn api_version(&self) -> String {
        self.0.borrow().api.clone()
    }

    /// The working server.
    pub fn machine_info(&self) -> MachineInfo {
        self.0.borrow().machine.clone()
    }

    /// The settings, as host.settings gives them.
    pub fn settings_json(&self) -> String {
        self.0.borrow().settings.to_string()
    }

    /// The folders of host.folders.
    pub fn folder_list(&self) -> Vec<String> {
        self.0.borrow().folders.clone()
    }

    /// The plugin's data-dir (host.data_dir).
    pub fn data_dir(&self) -> String {
        self.0.borrow().data_dir.clone()
    }

    /// Writes to the log, as host.log does.
    pub fn log(&self, level: LogLevel, message: &str) {
        self.0.borrow_mut().logs.push((level, message.to_owned()));
    }

    pub(crate) fn invalidate(&self, instance: &str) {
        self.0.borrow_mut().invalidated.push(instance.to_owned());
    }

    pub(crate) fn refresh(&self) {
        self.0.borrow_mut().refreshes += 1;
    }

    pub(crate) fn spawn(&self, task: Task) {
        self.0.borrow_mut().tasks.push(task);
    }

    #[cfg(feature = "daemon")]
    pub(crate) fn run(&self, call: RunCall) -> Result<process::Output, ExecError> {
        let command = call.command.clone();
        self.0.borrow_mut().runs.push(call.clone());
        // Not borrowed while it runs: it may read the host.
        let f = self.0.borrow_mut().on_run.take();
        let Some(mut f) = f else {
            return Err(ExecError::not_found(&command));
        };
        let out = f(&call);
        self.0.borrow_mut().on_run.get_or_insert(f);
        out
    }

    #[cfg(feature = "daemon")]
    pub(crate) fn gh(&self, call: GithubCall) -> Result<github::Output, ExecError> {
        self.0.borrow_mut().github.push(call.clone());
        let f = self.0.borrow_mut().on_github.take();
        let Some(mut f) = f else {
            return Err(ExecError::not_found("gh"));
        };
        let out = f(&call);
        self.0.borrow_mut().on_github.get_or_insert(f);
        out
    }
}

/// Runs a future of the plugin to its end, on this thread. With the fake host, what the plugin waits for is there at
/// once: a future that is still waiting after many polls panics.
pub fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    for _ in 0..100_000 {
        if let Poll::Ready(out) = future.as_mut().poll(&mut cx) {
            return out;
        }
    }
    panic!("the future waits for something the fake host does not give");
}
