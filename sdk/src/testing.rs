// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A fake host, to test a plugin's parts on this machine's CPU (`cargo test`), with no component and no Gasho.
//!
//! [`FakeHost::new`] puts it in place of the host's imports on the thread that makes it (each test runs on its own):
//! the SDK's functions then answer from it (`crate::daemon::host` and the daemon part's other imports,
//! `crate::app::host`, `crate::hub::host`, `crate::daemons`, [`crate::time`], [`crate::invalidate`], [`crate::spawn`]),
//! and it keeps what they were asked. The bindings themselves ([`crate::bindings`]) are not faked: a part that calls them
//! is tested in a host.
//!
//! Time is the test's: nothing that waits for it goes on until the test moves the clock. [`FakeHost::start`] starts what
//! waits and [`FakeHost::advance`] moves the clock; [`FakeHost::run_until`] does both, to the end of what it is given.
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

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::task::{Context, Poll, Wake, Waker};
use std::time::Duration;

use serde_json::Value;

use crate::background::Task;
use crate::bindings::types::{LogLevel, MachineInfo};
#[cfg(feature = "daemon")]
use crate::error::ExecError;
use crate::error::PluginError;
use crate::tree::{UiEvent, WitTree};
use crate::view::{self, Kept, Screen, ScreenAction, View, ViewContext};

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
    /// The other options, as they were given: github.write has no max_age_seconds.
    pub max_age_seconds: Option<u32>,
    pub timeout_ms: Option<u32>,
    pub max_output: Option<u32>,
    /// What the operations log says of it (github.write_noted).
    pub summary: Option<String>,
}

/// What an import was asked, and what the test answers.
#[cfg(any(feature = "daemon", feature = "hub", feature = "app"))]
pub(crate) struct Asked<A, R> {
    pub(crate) calls: Vec<A>,
    pub(crate) on: Option<Answer<A, R>>,
}

#[cfg(any(feature = "daemon", feature = "hub", feature = "app"))]
type Answer<A, R> = Box<dyn FnMut(&A) -> R>;

#[cfg(any(feature = "daemon", feature = "hub", feature = "app"))]
impl<A, R> Default for Asked<A, R> {
    fn default() -> Self {
        Self {
            calls: Vec::new(),
            on: None,
        }
    }
}

/// What gasho-daemon says when gasho-plugin.json has no permission for what is asked.
pub(crate) fn not_permitted(permission: &str) -> String {
    let what = match permission {
        "github.read" => "GitHub を読む権限",
        "files.read" => "リポジトリのファイルを読む権限",
        "session.read" => "セッションの会話を読む権限",
        "session.ask" => "セッションの写しに聞く権限",
        _ => return format!("gasho-plugin.json の permissions に、この操作の権限がありません：{permission}"),
    };
    format!("このプラグインには、{what}（{permission}）がありません。")
}

/// What was asked of a screen.
type Actions = Rc<RefCell<Vec<ScreenAction>>>;

pub(crate) struct State {
    id: String,
    version: String,
    api: String,
    machine: MachineInfo,
    settings: Value,
    folders: Vec<String>,
    data_dir: String,
    uuids: u32,
    logs: Vec<(LogLevel, String)>,
    invalidated: Vec<String>,
    refreshes: u32,
    pub(crate) clock: crate::time::Clock,
    /// What the plugin started (crate::spawn).
    tasks: Vec<Task>,
    /// FakeHost::stop.
    stopped: bool,
    /// What the test started (FakeHost::start), and the scripts of commands.
    started: Vec<Task>,
    /// A task is being polled: what it calls does not poll others.
    polling: bool,
    screen: Actions,
    /// How many views were made, what was asked of the screen of each, and those that show now.
    views: u32,
    view_screens: BTreeMap<String, Actions>,
    shown: BTreeSet<String>,
    /// What the plugin kept in the app (screen.keep).
    kept: BTreeMap<String, String>,
    denied: BTreeSet<String>,
    pub(crate) operations: Vec<String>,
    #[cfg(any(feature = "daemon", feature = "hub", feature = "app"))]
    delay: Duration,
    #[cfg(feature = "daemon")]
    runs: Asked<RunCall, Result<process::Output, ExecError>>,
    #[cfg(feature = "daemon")]
    github: Asked<GithubCall, Result<github::Output, ExecError>>,
    #[cfg(feature = "daemon")]
    attachments: Asked<String, Result<Option<github::Attachment>, ExecError>>,
    #[cfg(feature = "daemon")]
    pub(crate) files: crate::daemon::files::Fake,
    #[cfg(feature = "daemon")]
    pub(crate) spawns: crate::daemon::FakeSpawns,
    #[cfg(feature = "daemon")]
    pub(crate) sessions: crate::daemon::sessions::Fake,
    #[cfg(feature = "daemon")]
    pub(crate) worktrees: crate::daemon::worktrees::Fake,
    #[cfg(any(feature = "daemon", feature = "hub", feature = "app"))]
    pub(crate) shared: crate::shared::Fake,
    #[cfg(feature = "daemon")]
    pub(crate) hub: crate::daemon::hub::Fake,
    #[cfg(any(feature = "hub", feature = "app"))]
    pub(crate) daemons: crate::daemons::Fake,
    #[cfg(feature = "hub")]
    pub(crate) settings_set: crate::hub::FakeSettings,
}

thread_local! {
    static CURRENT: RefCell<Option<FakeHost>> = const { RefCell::new(None) };
}

/// The fake host of this thread, when a test made one. None in a component, where no test runs: the compiler then leaves
/// most of the fake out of it.
pub(crate) fn current() -> Option<FakeHost> {
    if cfg!(target_family = "wasm") {
        return None;
    }
    CURRENT.with(|c| c.borrow().clone())
}

thread_local! {
    /// The function of a view that runs and cannot wait.
    static QUICK: Cell<Option<&'static str>> = const { Cell::new(None) };
}

/// Runs `f`, a function of a view (`what`) that the host calls without letting it wait.
fn quick<T>(what: &'static str, f: impl FnOnce() -> T) -> T {
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            QUICK.set(None);
        }
    }
    QUICK.set(Some(what));
    let _done = Done;
    f()
}

/// Called by what waits for the disk ([`crate::files`]): in a component, the host stops a part that does so in an export
/// that is not async, and a test of a view is to fail there too.
pub(crate) fn waits() {
    if cfg!(target_family = "wasm") {
        return;
    }
    if let Some(what) = QUICK.get() {
        panic!("a view's {what} cannot wait: read and write files in a task (gasho_plugin::spawn)");
    }
}

/// What the fake host is held in: in a component there is none, and the code that would drop one is left out too.
#[cfg(not(target_family = "wasm"))]
type Held = Rc<RefCell<State>>;
#[cfg(target_family = "wasm")]
type Held = std::mem::ManuallyDrop<Rc<RefCell<State>>>;

/// A host for tests: what the plugin's imports answer, and what they were asked. Clones are the same host.
#[derive(Clone)]
pub struct FakeHost(pub(crate) Held);

impl Default for FakeHost {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeHost {
    /// A host in place of the real one on this thread, until another is made: the plugin "plugin" 0.0.0 on the working
    /// server "machine-1", with plugin API 2.2, no settings, and a data-dir of its own in the system's temporary folder.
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
        let state = Rc::new(RefCell::new(State {
            id: "plugin".into(),
            version: "0.0.0".into(),
            api: "2.2".into(),
            machine: MachineInfo {
                id: "machine-1".into(),
                name: "machine".into(),
            },
            settings: Value::Object(Default::default()),
            folders: Vec::new(),
            data_dir,
            uuids: 0,
            logs: Vec::new(),
            invalidated: Vec::new(),
            refreshes: 0,
            clock: Default::default(),
            tasks: Vec::new(),
            stopped: false,
            started: Vec::new(),
            polling: false,
            screen: Rc::default(),
            views: 0,
            view_screens: BTreeMap::new(),
            shown: BTreeSet::new(),
            kept: BTreeMap::new(),
            denied: BTreeSet::new(),
            operations: Vec::new(),
            #[cfg(any(feature = "daemon", feature = "hub", feature = "app"))]
            delay: Duration::ZERO,
            #[cfg(feature = "daemon")]
            runs: Default::default(),
            #[cfg(feature = "daemon")]
            github: Default::default(),
            #[cfg(feature = "daemon")]
            attachments: Default::default(),
            #[cfg(feature = "daemon")]
            files: Default::default(),
            #[cfg(feature = "daemon")]
            spawns: Default::default(),
            #[cfg(feature = "daemon")]
            sessions: Default::default(),
            #[cfg(feature = "daemon")]
            worktrees: Default::default(),
            #[cfg(any(feature = "daemon", feature = "hub", feature = "app"))]
            shared: Default::default(),
            #[cfg(feature = "daemon")]
            hub: Default::default(),
            #[cfg(any(feature = "hub", feature = "app"))]
            daemons: Default::default(),
            #[cfg(feature = "hub")]
            settings_set: Default::default(),
        }));
        #[cfg(target_family = "wasm")]
        let state = std::mem::ManuallyDrop::new(state);
        let host = Self(state);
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

    #[cfg(feature = "hub")]
    pub(crate) fn set_setting_value(&self, name: &str, value: &Value) {
        self.0.borrow_mut().settings[name] = value.clone();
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

    /// The next UUID of a row ([`crate::random_uuid`]).
    pub(crate) fn next_uuid(&self) -> String {
        let mut s = self.0.borrow_mut();
        s.uuids += 1;
        format!("00000000-0000-4000-8000-{:012}", s.uuids)
    }

    /// The plugin API the host serves ("2.2").
    pub fn api(&self, api: &str) -> &Self {
        self.0.borrow_mut().api = api.into();
        self
    }

    /// What a command the plugin runs gives: `f` is called once a command, after it is kept ([`FakeHost::runs`]).
    #[cfg(feature = "daemon")]
    pub fn on_run(&self, f: impl FnMut(&RunCall) -> Result<process::Output, ExecError> + 'static) -> &Self {
        self.0.borrow_mut().runs.on = Some(Box::new(f));
        self
    }

    /// What a gh the plugin runs gives.
    #[cfg(feature = "daemon")]
    pub fn on_github(&self, f: impl FnMut(&GithubCall) -> Result<github::Output, ExecError> + 'static) -> &Self {
        self.0.borrow_mut().github.on = Some(Box::new(f));
        self
    }

    /// What reading an image of GitHub gives ([`github::read_attachment`]): none for one that anyone may read. Without
    /// it, it fails as without the permission.
    #[cfg(feature = "daemon")]
    pub fn on_read_attachment(
        &self,
        mut f: impl FnMut(&str) -> Result<Option<github::Attachment>, ExecError> + 'static,
    ) -> &Self {
        self.0.borrow_mut().attachments.on = Some(Box::new(move |url| f(url)));
        self
    }

    /// The URLs of the images of GitHub the plugin asked for, in order.
    #[cfg(feature = "daemon")]
    pub fn attachments_read(&self) -> Vec<String> {
        self.0.borrow().attachments.calls.clone()
    }

    /// How long each answer of the daemon part's imports, of `shared` and of the working servers' daemon parts takes, by
    /// the clock ([`FakeHost::advance`]): none until then. It shows what the plugin does while it waits, and how much it asks at once.
    #[cfg(any(feature = "daemon", feature = "hub", feature = "app"))]
    pub fn answers_after(&self, delay: Duration) -> &Self {
        self.0.borrow_mut().delay = delay;
        self
    }

    /// The commands the plugin ran, in order.
    #[cfg(feature = "daemon")]
    pub fn runs(&self) -> Vec<RunCall> {
        self.0.borrow().runs.calls.clone()
    }

    /// The gh the plugin ran, in order.
    #[cfg(feature = "daemon")]
    pub fn github_calls(&self) -> Vec<GithubCall> {
        self.0.borrow().github.calls.clone()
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

    /// What was asked of the screen of the view `instance`, in its handle and by [`crate::screen_of`], in order: also when
    /// no app shows it any more.
    pub fn screen_actions_of(&self, instance: &str) -> Vec<ScreenAction> {
        let s = self.0.borrow();
        s.view_screens
            .get(instance)
            .map(|a| a.borrow().clone())
            .unwrap_or_default()
    }

    /// A view `V` that an app shows for `context`, until it is dropped.
    pub fn view<V: View>(&self, mut context: ViewContext) -> FakeView<V> {
        let instance = {
            let mut s = self.0.borrow_mut();
            s.views += 1;
            let instance = format!("view-{}", s.views);
            s.view_screens.insert(instance.clone(), Rc::default());
            s.shown.insert(instance.clone());
            s.kept.extend(context.app.kept.in_test());
            context.app.kept = Kept::of_test(s.kept.clone());
            instance
        };
        let context = view::Context::from(context);
        FakeView {
            host: self.clone(),
            view: Rc::new(quick("new", || V::new(instance.clone(), context.clone()))),
            instance,
            context,
        }
    }

    /// gasho-plugin.json has not this permission: what a view asks of its screen with it fails
    /// ([`Screen::end_terminal`], [`Screen::send_input`]). What the other imports need one for fails until the test
    /// answers it.
    pub fn without_permission(&self, permission: &str) -> &Self {
        self.0.borrow_mut().denied.insert(permission.into());
        self
    }

    /// What the operations log has of the plugin, in order: each change of GitHub, and each call of the daemon part that
    /// says what it does, in the words given, or a command as it is.
    pub fn operations(&self) -> Vec<String> {
        self.0.borrow().operations.clone()
    }

    pub(crate) fn screen_of(&self, instance: &str) -> Option<Screen> {
        let s = self.0.borrow();
        s.shown.get(instance)?;
        s.view_screens.get(instance).cloned().map(Screen::fake)
    }

    /// Why a screen does not take `action`.
    pub(crate) fn may_ask(&self, action: &ScreenAction) -> Result<(), String> {
        match view::permission_of(action).filter(|p| self.0.borrow().denied.contains(*p)) {
            Some(needs) => Err(not_permitted(needs)),
            None => Ok(()),
        }
    }

    /// What a screen does here with an action that reached the app.
    pub(crate) fn asked_of_screen(&self, action: &ScreenAction) {
        let mut s = self.0.borrow_mut();
        if let ScreenAction::Keep { name, value } = action {
            match value {
                Some(v) => s.kept.insert(name.clone(), v.clone()),
                None => s.kept.remove(name),
            };
        }
    }

    /// Runs a handler of the plugin as the host does: what it asks of its screen reaches the app, in `to`, once it ended,
    /// and none of it when it failed.
    async fn handler<F>(&self, to: Actions, handler: impl FnOnce(Screen) -> F) -> Result<(), PluginError>
    where
        F: Future<Output = Result<(), PluginError>>,
    {
        let asked = Actions::default();
        handler(Screen::fake_until_it_ends(asked.clone())).await?;
        for action in asked.take() {
            self.asked_of_screen(&action);
            to.borrow_mut().push(action);
        }
        Ok(())
    }

    /// Something the person did to one of the plugin's contributions, to its end:
    /// `host.contribution_event(|screen| MyPlugin::contribution_event(place, event, screen))`. What it asked of its screen
    /// is in [`FakeHost::screen_actions`], unless it failed.
    pub fn contribution_event<F>(&self, handler: impl FnOnce(Screen) -> F) -> Result<(), PluginError>
    where
        F: Future<Output = Result<(), PluginError>>,
    {
        let to = self.0.borrow().screen.clone();
        block_on(self.handler(to, handler))
    }

    /// The tasks the plugin started ([`crate::spawn`]) that have not run yet.
    pub fn pending_tasks(&self) -> usize {
        self.0.borrow().tasks.len()
    }

    /// Runs the tasks the plugin started ([`crate::spawn`]), with those they start, to their end, or to where they wait
    /// for what is not there yet (the clock, a [`crate::tasks::Stop`]): these stay in [`FakeHost::pending_tasks`].
    pub fn run_tasks(&self) {
        self.turn();
    }

    /// The part is stopped, after its own `stop`, which a test calls itself: what it started ([`crate::spawn`]) ends, and
    /// nothing starts any more.
    pub fn stop(&self) {
        let tasks = {
            let mut s = self.0.borrow_mut();
            s.stopped = true;
            std::mem::take(&mut s.tasks)
        };
        // Not borrowed while they end: they may ask the host.
        drop(tasks);
    }

    /// Starts a future of the plugin and runs it to where it waits. It goes on with [`FakeHost::advance`] and
    /// [`FakeHost::run_tasks`], beside the tasks the plugin started, which run too.
    pub fn start<F: Future<Output: 'static> + 'static>(&self, future: F) -> Started<F::Output> {
        let started = Started(Rc::new(RefCell::new((false, None))));
        let out = started.0.clone();
        self.run_beside(async move {
            let done = future.await;
            *out.borrow_mut() = (true, Some(done));
        });
        self.turn();
        started
    }

    /// Runs a future of the plugin to its end, and moves the clock to the next wait whenever all wait for it. It is how
    /// long the plugin takes, too: see [`crate::time::now`] before and after.
    pub fn run_until<F: Future>(&self, future: F) -> F::Output {
        let mut future = std::pin::pin!(future);
        let woken = Arc::new(Woken::default());
        let waker = Waker::from(woken.clone());
        for _ in 0..MAX_TURNS {
            woken.0.store(false, Ordering::Relaxed);
            if let Poll::Ready(out) = self.polling(|| future.as_mut().poll(&mut Context::from_waker(&waker))) {
                return out;
            }
            self.turn();
            if !woken.0.load(Ordering::Relaxed) && !self.go_to_next_wait(Duration::MAX) {
                panic!("the future waits for something the fake host does not give, and nothing waits for the clock");
            }
        }
        panic!("the future does not end, however far the clock goes");
    }

    /// Runs `task` beside the plugin's own, from the next turn on.
    pub(crate) fn run_beside(&self, task: impl Future<Output = ()> + 'static) {
        self.0.borrow_mut().started.push(Box::pin(task));
    }

    pub(crate) fn is_polling(&self) -> bool {
        self.0.borrow().polling
    }

    fn polling<T>(&self, poll: impl FnOnce() -> T) -> T {
        let before = std::mem::replace(&mut self.0.borrow_mut().polling, true);
        let out = poll();
        self.0.borrow_mut().polling = before;
        out
    }

    /// Polls the tasks `of` once each: whether one ended, or started another.
    fn poll_all(&self, of: fn(&mut State) -> &mut Vec<Task>, cx: &mut Context<'_>) -> bool {
        let tasks = std::mem::take(of(&mut self.0.borrow_mut()));
        let before = tasks.len();
        let mut waiting: Vec<Task> = Vec::new();
        for mut task in tasks {
            if self.polling(|| task.as_mut().poll(cx)).is_pending() {
                waiting.push(task);
            }
        }
        let ended = waiting.len() < before;
        let mut s = self.0.borrow_mut();
        let new = std::mem::replace(of(&mut s), waiting);
        let any = !new.is_empty();
        of(&mut s).extend(new);
        ended || any
    }

    /// Runs every task until all wait.
    pub(crate) fn turn(&self) {
        let woken = Arc::new(Woken::default());
        let waker = Waker::from(woken.clone());
        for _ in 0..MAX_TURNS {
            woken.0.store(false, Ordering::Relaxed);
            let mut cx = Context::from_waker(&waker);
            let plugin = self.poll_all(|s| &mut s.tasks, &mut cx);
            let beside = self.poll_all(|s| &mut s.started, &mut cx);
            if !plugin && !beside && !woken.0.load(Ordering::Relaxed) {
                return;
            }
        }
        panic!("a task goes on without an end, and without waiting for the clock");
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
        if !self.0.borrow().stopped {
            self.0.borrow_mut().tasks.push(task);
        }
    }

    #[cfg(feature = "daemon")]
    pub(crate) async fn run(&self, call: RunCall) -> Result<process::Output, ExecError> {
        self.asked(|s| &mut s.runs, call, |c| Err(ExecError::not_found(&c.command)))
            .await
    }

    #[cfg(feature = "daemon")]
    pub(crate) async fn gh(&self, call: GithubCall) -> Result<github::Output, ExecError> {
        if call.write {
            let command = || format!("gh {}", call.args.join(" "));
            let operation = call.summary.clone().unwrap_or_else(command);
            self.0.borrow_mut().operations.push(operation);
        }
        self.asked(|s| &mut s.github, call, |_| Err(ExecError::not_found("gh")))
            .await
    }

    #[cfg(feature = "daemon")]
    pub(crate) async fn attachment(&self, url: String) -> Result<Option<github::Attachment>, ExecError> {
        self.asked(
            |s| &mut s.attachments,
            url,
            |_| {
                Err(ExecError {
                    message: not_permitted("github.read"),
                    exit_code: None,
                    not_found: false,
                    killed: false,
                    stdout: String::new(),
                    stderr: String::new(),
                    for_person: true,
                })
            },
        )
        .await
    }

    /// Keeps `call` in `of`, and gives the test's answer, or `otherwise` without one.
    #[cfg(any(feature = "daemon", feature = "hub", feature = "app"))]
    pub(crate) async fn asked<A: Clone, R>(
        &self,
        of: fn(&mut State) -> &mut Asked<A, R>,
        call: A,
        otherwise: impl FnOnce(&A) -> R,
    ) -> R {
        of(&mut self.0.borrow_mut()).calls.push(call.clone());
        self.delay().await;
        self.answer(of, &call).unwrap_or_else(|| otherwise(&call))
    }

    /// Waits as long as an answer takes ([`FakeHost::answers_after`]).
    #[cfg(any(feature = "daemon", feature = "hub", feature = "app"))]
    pub(crate) async fn delay(&self) {
        let delay = self.0.borrow().delay;
        if !delay.is_zero() {
            crate::time::sleep(delay).await;
        }
    }

    /// The test's answer to `call`, when it gave one.
    #[cfg(any(feature = "daemon", feature = "hub", feature = "app"))]
    pub(crate) fn answer<A, R>(&self, of: fn(&mut State) -> &mut Asked<A, R>, call: &A) -> Option<R> {
        // Not borrowed while it answers: it may read the host.
        let answer = of(&mut self.0.borrow_mut()).on.take();
        let mut answer = answer?;
        let out = answer(call);
        of(&mut self.0.borrow_mut()).on.get_or_insert(answer);
        Some(out)
    }
}

/// A view that an app shows ([`FakeHost::view`]), until it is dropped: [`crate::screen_of`] then gives none for it.
pub struct FakeView<V> {
    host: FakeHost,
    instance: String,
    view: Rc<V>,
    context: view::Context,
}

impl<V: View> FakeView<V> {
    /// Its id, as the view was given it.
    pub fn instance(&self) -> &str {
        &self.instance
    }

    /// The view itself.
    pub fn view(&self) -> &V {
        &self.view
    }

    /// What it shows for.
    pub fn context(&self) -> view::Context {
        self.context.clone()
    }

    /// What it shows now. A tree with something that an app would not draw as it was meant panics
    /// ([`crate::tree`]), and so does a file read or written ([`crate::files`]) while the view renders, is made or
    /// updated: the host would stop the part.
    pub fn render(&self) -> WitTree {
        self.change(|_| {});
        quick("render", || view::render(&*self.view))
    }

    /// Changes what it shows for (its params, the app's settings, …): the view is told ([`View::update`]) when that is
    /// another than before, as it is of what was kept in the app meanwhile ([`Screen::keep`]).
    pub fn change(&self, change: impl FnOnce(&mut ViewContext)) {
        let before = self.context.get();
        let mut context = ViewContext::clone(&before);
        let kept = self.host.0.borrow().kept.clone();
        context.app.kept = Kept::of_test(kept);
        change(&mut context);
        self.host.0.borrow_mut().kept = context.app.kept.in_test();
        if context != *before {
            quick("update", || view::update(&*self.view, &self.context, context));
        }
    }

    /// Something the person does in it, to the end of its handle. What the handle started ([`crate::spawn`]) waits for
    /// [`FakeHost::run_tasks`] or [`FakeHost::advance`].
    pub fn handle(&self, event: UiEvent) -> Result<(), PluginError> {
        block_on(
            self.host
                .handler(self.actions(), |screen| self.view.handle(event, screen)),
        )
    }

    /// Starts a handle that waits for something: see [`FakeHost::start`].
    pub fn start(&self, event: UiEvent) -> Started<Result<(), PluginError>> {
        let (host, view, to) = (self.host.clone(), self.view.clone(), self.actions());
        self.host
            .start(async move { host.handler(to, |screen| view.handle(event, screen)).await })
    }

    /// What was asked of its screen and reached the app, in order: what a handle asked is there once it ended, and not when
    /// it failed.
    pub fn screen_actions(&self) -> Vec<ScreenAction> {
        self.host.screen_actions_of(&self.instance)
    }

    fn actions(&self) -> Actions {
        self.host.0.borrow().view_screens[&self.instance].clone()
    }
}

impl<V> Drop for FakeView<V> {
    fn drop(&mut self) {
        self.host.0.borrow_mut().shown.remove(&self.instance);
    }
}

/// What a test started with [`FakeHost::start`].
pub struct Started<T>(Rc<RefCell<(bool, Option<T>)>>);

impl<T> Started<T> {
    /// It came to its end.
    pub fn is_done(&self) -> bool {
        self.0.borrow().0
    }

    /// What it gave, once: none while it goes on.
    pub fn take(&self) -> Option<T> {
        self.0.borrow_mut().1.take()
    }
}

/// More polls than any test needs: what is not at its end by then never is.
const MAX_TURNS: usize = 100_000;

/// Whether a task was woken while it was polled.
#[derive(Default)]
struct Woken(AtomicBool);

impl Wake for Woken {
    fn wake(self: Arc<Self>) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Runs a future of the plugin to its end, on this thread, with the scripts of the commands it talks with. With the fake
/// host, what the plugin waits for is there at once, but for time: a future that waits for the clock is run with
/// [`FakeHost::run_until`] or [`FakeHost::start`]. One that is still waiting after many polls panics.
pub fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    let host = current();
    for _ in 0..MAX_TURNS {
        let Some(host) = &host else {
            if let Poll::Ready(out) = future.as_mut().poll(&mut cx) {
                return out;
            }
            continue;
        };
        if let Poll::Ready(out) = host.polling(|| future.as_mut().poll(&mut cx)) {
            return out;
        }
        host.poll_all(|s| &mut s.started, &mut cx);
    }
    panic!(
        "the future waits for something the fake host does not give: for the clock, use FakeHost::run_until, or \
         FakeHost::start and FakeHost::advance"
    );
}
