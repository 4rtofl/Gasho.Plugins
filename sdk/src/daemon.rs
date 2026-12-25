// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A plugin's daemon part (world gasho:plugin/daemon-plugin, daemon.wasm): what gasho-daemon gives it, and the
//! exports it has, made from a [`DaemonPlugin`] by [`crate::daemon_plugin!`].

use std::marker::PhantomData;

use crate::bindings::daemon::exports::gasho::plugin::{hooks, lifecycle, methods, ui_2};
use crate::bindings::{parts, types, ui_types};
use crate::error::PluginError;
use crate::view::{Context, Session, View, ViewContext, Worktree};

pub use crate::call::Call;
pub use hooks::Notification;

// Beside this file and not in a folder daemon/: the repository keeps that name for the plugins' daemon parts
// (.ael/system.k, daemon_side).
#[path = "child.rs"]
mod child;
#[path = "repository_files.rs"]
pub mod files;
#[path = "hub_call.rs"]
pub mod hub;
#[path = "images.rs"]
pub mod images;
#[path = "sessions.rs"]
pub mod sessions;
pub use crate::shared;
#[path = "worktrees.rs"]
pub mod worktrees;

pub(crate) use child::Fake as FakeSpawns;

/// This plugin's daemon part, on this working server (WIT host).
pub mod host {
    use crate::bindings::daemon::gasho::plugin::host as wit;
    use crate::testing::current;

    pub use crate::bindings::types::{LogLevel, MachineInfo};

    /// The plugin's id (gasho-plugin.json `id`).
    pub fn id() -> String {
        current().map_or_else(wit::id, |f| f.id())
    }

    /// The version that runs (gasho-plugin.json `version`).
    pub fn version() -> String {
        current().map_or_else(wit::version, |f| f.version())
    }

    /// The plugin API gasho-daemon serves ("2.3").
    pub fn api() -> String {
        current().map_or_else(wit::api, |f| f.api_version())
    }

    /// The working server.
    pub fn machine() -> MachineInfo {
        current().map_or_else(wit::machine, |f| f.machine_info())
    }

    /// The values of the settings with scope "server", defaults included: a JSON object (an empty one when gasho-daemon
    /// gives what is not JSON). Read it at each use: it changes when the setting does.
    pub fn settings() -> serde_json::Map<String, serde_json::Value> {
        let text = current().map_or_else(wit::settings, |f| f.settings_json());
        match serde_json::from_str(&text) {
            Ok(serde_json::Value::Object(o)) => o,
            _ => serde_json::Map::new(),
        }
    }

    /// The folders Gasho offers to start sessions in on this working server.
    pub fn folders() -> Vec<String> {
        current().map_or_else(wit::folders, |f| f.folder_list())
    }

    /// The plugin's own folder on this working server (an absolute path), the only one it can open.
    pub fn data_dir() -> String {
        current().map_or_else(wit::data_dir, |f| f.data_dir())
    }

    /// Writes to gasho-daemon's log, with the plugin's id.
    pub fn log(level: LogLevel, message: &str) {
        match current() {
            Some(f) => f.log(level, message),
            None => wit::log(level, message),
        }
    }
}

/// Commands of the working server (WIT process; the permission "process", and only those of gasho-plugin.json
/// `commands`).
pub mod process {
    use crate::bindings::daemon::gasho::plugin::process as wit;
    use crate::error::ExecError;
    use crate::testing::{RunCall, current};

    pub use super::child::{Child, FakeChild, Script, SpawnCall, collect, spawn};
    pub use wit::{ExitStatus, Output, RunOptions, SpawnOptions, StreamError};

    // The bindings derive no Default.
    #[allow(clippy::derivable_impls)]
    impl Default for RunOptions {
        fn default() -> Self {
            Self {
                cwd: None,
                env: Vec::new(),
                stdin: None,
                timeout_ms: None,
                max_output: None,
            }
        }
    }

    #[allow(clippy::derivable_impls)]
    impl Default for SpawnOptions {
        fn default() -> Self {
            Self {
                cwd: None,
                env: Vec::new(),
            }
        }
    }

    impl ExitStatus {
        /// It exited by itself, with 0.
        pub fn success(&self) -> bool {
            self.code == Some(0)
        }
    }

    /// Runs a command, without a shell, and waits for it to end. One that is stopped for taking too long gives nothing
    /// of what it wrote: [`collect`] does.
    pub async fn run<A: Into<String>>(
        command: &str,
        args: impl IntoIterator<Item = A>,
        options: RunOptions,
    ) -> Result<Output, ExecError> {
        let args: Vec<String> = args.into_iter().map(Into::into).collect();
        match current() {
            Some(f) => {
                f.run(RunCall {
                    command: command.to_owned(),
                    args,
                    options,
                })
                .await
            }
            None => wit::run(command.to_owned(), args, options).await,
        }
    }
}

/// gh of the working server, run by gasho-daemon (WIT github). A plugin of wasm.api 2.1 or later needs the permission
/// "github.read" to read, and "github.write" to write.
pub mod github {
    use crate::bindings::daemon::gasho::plugin::github as wit;
    use crate::error::ExecError;
    use crate::testing::{GithubCall, current};

    pub use wit::{Output, ReadOptions, WriteOptions};

    #[allow(clippy::derivable_impls)]
    impl Default for ReadOptions {
        fn default() -> Self {
            Self {
                max_age_seconds: None,
                repo: None,
                timeout_ms: None,
                max_output: None,
            }
        }
    }

    impl WriteOptions {
        /// The options of a write to `repo` (owner/name).
        pub fn repo(repo: impl Into<String>) -> Self {
            Self {
                repo: repo.into(),
                timeout_ms: None,
                max_output: None,
            }
        }
    }

    /// Reads GitHub: answered from what gh said for the same arguments when that is new enough.
    pub async fn read<A: Into<String>>(
        args: impl IntoIterator<Item = A>,
        options: ReadOptions,
    ) -> Result<Output, ExecError> {
        let args: Vec<String> = args.into_iter().map(Into::into).collect();
        match current() {
            Some(f) => {
                f.gh(GithubCall {
                    args,
                    write: false,
                    repo: options.repo,
                    max_age_seconds: options.max_age_seconds,
                    timeout_ms: options.timeout_ms,
                    max_output: options.max_output,
                    summary: None,
                })
                .await
            }
            None => wit::read(args, options).await,
        }
    }

    /// An image attached to an issue, a pull request or a comment on GitHub (WIT github.attachment).
    #[derive(Clone, Debug, PartialEq)]
    pub struct Attachment {
        /// "image/png", "image/jpeg", …
        pub media_type: String,
        /// Its bytes: at most 8 MB.
        pub data: Vec<u8>,
        /// What an image of a view takes to show it ([`crate::tree::Tree::image`], [`crate::tree::NodeRef::swap_image`]), in
        /// the daemon part's views and in the hub part's: the app asks this working server for the bytes.
        pub src: String,
    }

    /// The image at `https://github.com/user-attachments/assets/<uuid>`: none when anyone may read it there (the app
    /// shows it by that URL), else as the account of gh reads it (needs the permission "github.read"). gasho-daemon keeps
    /// it for a while. Any other URL fails. Since plugin API 2.1.
    pub async fn read_attachment(url: &str) -> Result<Option<Attachment>, ExecError> {
        if let Some(f) = current() {
            return f.attachment(url.to_owned()).await;
        }
        let image = wit::read_attachment(url.to_owned()).await?;
        Ok(image.map(|a| Attachment {
            media_type: a.media_type(),
            data: a.data(),
            src: a.src(),
        }))
    }

    /// What an image of a view takes to show the one at `url` of [`read_attachment`]: the URL itself when anyone may read it
    /// there, else [`Attachment::src`]. Since plugin API 2.2.
    pub async fn attachment_src(url: &str) -> Result<String, ExecError> {
        let src = match current() {
            Some(f) => f.attachment(url.to_owned()).await?.map(|a| a.src),
            None => wit::read_attachment(url.to_owned()).await?.map(|a| a.src()),
        };
        Ok(src.unwrap_or_else(|| url.to_owned()))
    }

    /// Changes GitHub, from a "write" method or from what the person did in a view: the operations log has the command.
    pub async fn write<A: Into<String>>(
        args: impl IntoIterator<Item = A>,
        options: WriteOptions,
    ) -> Result<Output, ExecError> {
        let args: Vec<String> = args.into_iter().map(Into::into).collect();
        match current() {
            Some(f) => f.gh(written(None, args, options)).await,
            None => wit::write(args, options).await,
        }
    }

    /// [`write`], with what the operations log says of it in place of the command: a few words for the person ("#17 の
    /// ラベルを変える"). Since plugin API 2.2.
    pub async fn write_noted<A: Into<String>>(
        summary: &str,
        args: impl IntoIterator<Item = A>,
        options: WriteOptions,
    ) -> Result<Output, ExecError> {
        let args: Vec<String> = args.into_iter().map(Into::into).collect();
        match current() {
            Some(f) => f.gh(written(Some(summary.to_owned()), args, options)).await,
            None => wit::write_noted(summary.to_owned(), args, options).await,
        }
    }

    fn written(summary: Option<String>, args: Vec<String>, options: WriteOptions) -> GithubCall {
        GithubCall {
            args,
            write: true,
            repo: Some(options.repo),
            max_age_seconds: None,
            timeout_ms: options.timeout_ms,
            max_output: options.max_output,
            summary,
        }
    }
}

/// A plugin's daemon part. Every function has a default but [`DaemonPlugin::View`]: the part's views, made by
/// gasho-daemon for each place an app shows one ([`crate::view::NoViews`] when it has none). Export it with
/// [`crate::daemon_plugin!`].
#[allow(async_fn_in_trait)]
pub trait DaemonPlugin: 'static {
    type View: View;

    /// Once, when it starts: before any other call. Quick; work that goes on goes in `run`.
    fn init() -> Result<(), PluginError> {
        Ok(())
    }

    /// Work that goes on without calls, for as long as the part runs.
    async fn run() -> Result<(), PluginError> {
        Ok(())
    }

    /// Before it is stopped; after 5 s it is stopped anyway.
    async fn stop() {}

    /// Something it reads changed: "settings", "folders", "sessions", or "shared" with its `key`.
    fn changed(what: String, key: Option<String>) {
        let _ = (what, key);
    }

    /// One of its methods (gasho-plugin.json `methods`): params and result are JSON.
    async fn call(method: String, params: String, call: Call) -> Result<String, PluginError> {
        let _ = (params, call);
        Err(PluginError::internal(format!("there is no method {method}")))
    }

    /// A session started from Gasho ended a turn (the permission "session.notification"): the notification to send in
    /// place of Gasho's own.
    async fn session_stopped(session: Session) -> Option<Notification> {
        let _ = session;
        None
    }

    /// What it puts in one of Gasho's lists ("session-header", "worktree-tabs"): nothing by default.
    fn contributions(place: String, session: Option<Session>, worktree: Option<Worktree>) -> parts::Tree {
        let _ = (place, session, worktree);
        crate::tree::nothing()
    }

    /// Something the person did to one of its contributions.
    async fn contribution_event(
        place: String,
        event: parts::UiEvent,
        screen: crate::view::Screen,
    ) -> Result<(), PluginError> {
        let _ = (place, event, screen);
        Ok(())
    }
}

/// The exports of the daemon part `P` (lifecycle, methods, hooks, ui), for wit-bindgen's export!: see
/// [`crate::daemon_plugin!`].
pub struct Export<P>(PhantomData<P>);

/// A view of `P`, as the resource ui-2.view, and what it shows for.
pub struct ViewResource<V> {
    view: V,
    context: Context,
}

impl<P: DaemonPlugin> lifecycle::Guest for Export<P> {
    fn init() -> Result<(), PluginError> {
        P::init()
    }

    async fn run() -> Result<(), PluginError> {
        crate::background::beside(P::run()).await
    }

    async fn stop() {
        P::stop().await;
        crate::background::stop();
    }

    fn changed(what: String, key: Option<String>) {
        P::changed(what, key)
    }
}

impl<P: DaemonPlugin> methods::Guest for Export<P> {
    async fn call(method: String, params: String, context: types::CallContext) -> Result<String, PluginError> {
        let call = Call::from(&context);
        P::call(method, params, call).await
    }
}

impl<P: DaemonPlugin> hooks::Guest for Export<P> {
    async fn session_stopped(session: types::Session) -> Option<Notification> {
        P::session_stopped(Session::from(&session)).await
    }
}

impl<P: DaemonPlugin> ui_2::Guest for Export<P> {
    type View = ViewResource<P::View>;

    fn contributions(place: String, session: Option<types::Session>, worktree: Option<types::Worktree>) -> parts::Tree {
        P::contributions(
            place,
            session.as_ref().map(Session::from),
            worktree.as_ref().map(Worktree::from),
        )
    }

    async fn contribution_event(
        place: String,
        event: parts::UiEvent,
        screen: ui_types::Screen,
    ) -> Result<(), PluginError> {
        P::contribution_event(place, event, screen.into()).await
    }
}

impl<V: View> ui_2::GuestView for ViewResource<V> {
    fn new(instance: String, context: ui_types::ViewContext) -> Self {
        let context = Context::from(ViewContext::from(&context));
        Self {
            view: V::new(instance, context.clone()),
            context,
        }
    }

    fn update(&self, context: ui_types::ViewContext) {
        crate::view::update(&self.view, &self.context, ViewContext::from(&context));
    }

    fn render(&self) -> parts::Tree {
        crate::view::render(&self.view)
    }

    async fn handle(&self, event: parts::UiEvent, screen: ui_types::Screen) -> Result<(), PluginError> {
        self.view.handle(event, screen.into()).await
    }
}

/// Exports a [`DaemonPlugin`] as the plugin's daemon part (daemon.wasm): once, in the crate built with the feature
/// daemon.
///
/// ```ignore
/// struct WordMeaning;
/// impl gasho_plugin::daemon::DaemonPlugin for WordMeaning { type View = Meaning; /* … */ }
/// gasho_plugin::daemon_plugin!(WordMeaning);
/// ```
#[macro_export]
macro_rules! daemon_plugin {
    ($plugin:ty) => {
        #[doc(hidden)]
        type __GashoDaemonExport = $crate::daemon::Export<$plugin>;
        $crate::bindings::daemon::export!(__GashoDaemonExport with_types_in $crate::bindings::daemon);
    };
}
