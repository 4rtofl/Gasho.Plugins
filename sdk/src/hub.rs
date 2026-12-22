// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A plugin's hub part (world gasho:plugin/hub-plugin, hub.wasm): what gasho-plugin-host gives it beside gasho-hub, on
//! the Gasho server, and the exports it has, made from a [`HubPlugin`] by [`crate::hub_plugin!`]. It has no commands
//! and no gh: it reads the working servers, their sessions and worktrees, and calls its daemon part on them
//! ([`crate::daemons`]).
//!
//! gasho-hub gives the hub part the lists of [`crate::daemons`] as plugin API 1's SessionListContext has them
//! (Gasho.Daemon's protocol, HubToPluginHost `daemons`), and gasho-plugin-host passes them on in that order:
//! [`crate::daemons::sessions`] the one used last first (its latest activity, or its start), and
//! [`crate::daemons::worktrees`] those of the sessions and the other worktrees of the repositories registered with each
//! working server, so that a worktree without sessions is one of a registered repository.

use std::marker::PhantomData;

use crate::bindings::hub::exports::gasho::plugin::{lifecycle, methods, ui};
use crate::bindings::{parts, types, ui_types};
use crate::error::PluginError;
use crate::view::{Session, View, ViewContext, Worktree};

pub use crate::call::Call;

/// This plugin's hub part, on the Gasho server (WIT hub-host).
pub mod host {
    use crate::bindings::hub::gasho::plugin::hub_host as wit;
    use crate::testing::current;

    pub use crate::bindings::types::LogLevel;

    /// The plugin's id (gasho-plugin.json `id`).
    pub fn id() -> String {
        current().map_or_else(wit::id, |f| f.id())
    }

    /// The version that runs (gasho-plugin.json `version`).
    pub fn version() -> String {
        current().map_or_else(wit::version, |f| f.version())
    }

    /// The plugin API the Gasho server serves ("2.3").
    pub fn api() -> String {
        current().map_or_else(wit::api, |f| f.api_version())
    }

    /// The values of the settings with scope "hub" (one value on the Gasho server), defaults included: a JSON object
    /// (an empty one when the host gives what is not JSON). Read it at each use: it changes when the setting does.
    pub fn settings() -> serde_json::Map<String, serde_json::Value> {
        let text = current().map_or_else(wit::settings, |f| f.settings_json());
        match serde_json::from_str(&text) {
            Ok(serde_json::Value::Object(o)) => o,
            _ => serde_json::Map::new(),
        }
    }

    /// The plugin's own folder on the Gasho server (an absolute path), the only one it can open.
    pub fn data_dir() -> String {
        current().map_or_else(wit::data_dir, |f| f.data_dir())
    }

    /// Writes to gasho-hub's log, with the plugin's id.
    pub fn log(level: LogLevel, message: &str) {
        match current() {
            Some(f) => f.log(level, message),
            None => wit::log(level, message),
        }
    }
}

/// A plugin's hub part. Every function has a default but [`HubPlugin::View`]: the part's views (pages, page panels,
/// home tiles, settings), made by gasho-plugin-host for each place an app shows one ([`crate::view::NoViews`] when it
/// has none). Export it with [`crate::hub_plugin!`].
#[allow(async_fn_in_trait)]
pub trait HubPlugin: 'static {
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

    /// Something it reads changed: "settings", "sessions", "worktrees", "machines" ([`crate::daemons`]), or "shared"
    /// with its `key`. What it puts in Gasho's lists is asked for again when it calls [`crate::refresh`].
    fn changed(what: String, key: Option<String>) {
        let _ = (what, key);
    }

    /// One of its methods (gasho-plugin.json `methods`): params and result are JSON. The daemon part calls them with
    /// hub.call (the caller "daemon", with its machine).
    async fn call(method: String, params: String, call: Call) -> Result<String, PluginError> {
        let _ = (params, call);
        Err(PluginError::internal(format!("there is no method {method}")))
    }

    /// What it puts in one of Gasho's lists ("session-categories", "worktree-groupings", "sidebar-badges"; asked for
    /// only where gasho-plugin.json `wasm.contributes` names it): nothing by default.
    fn contributions(place: String, session: Option<Session>, worktree: Option<Worktree>) -> parts::Tree {
        let _ = (place, session, worktree);
        parts::Tree { nodes: Vec::new() }
    }

    /// Something the person did to one of its contributions: a session dropped in another group, say.
    async fn contribution_event(
        place: String,
        event: parts::UiEvent,
        screen: crate::view::Screen,
    ) -> Result<(), PluginError> {
        let _ = (place, event, screen);
        Ok(())
    }
}

/// The exports of the hub part `P` (lifecycle, methods, ui), for wit-bindgen's export!: see [`crate::hub_plugin!`].
pub struct Export<P>(PhantomData<P>);

/// A view of `P`, as the resource ui.view.
pub struct ViewResource<V>(V);

impl<P: HubPlugin> lifecycle::Guest for Export<P> {
    fn init() -> Result<(), PluginError> {
        P::init()
    }

    async fn run() -> Result<(), PluginError> {
        P::run().await
    }

    async fn stop() {
        P::stop().await
    }

    fn changed(what: String, key: Option<String>) {
        P::changed(what, key)
    }
}

impl<P: HubPlugin> methods::Guest for Export<P> {
    async fn call(method: String, params: String, context: types::CallContext) -> Result<String, PluginError> {
        let call = Call::from(&context);
        P::call(method, params, call).await
    }
}

impl<P: HubPlugin> ui::Guest for Export<P> {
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

impl<V: View> ui::GuestView for ViewResource<V> {
    fn new(instance: String, context: ui_types::ViewContext) -> Self {
        Self(V::new(instance, ViewContext::from(&context)))
    }

    fn render(&self) -> parts::Tree {
        crate::view::render(&self.0)
    }

    async fn handle(&self, event: parts::UiEvent, screen: ui_types::Screen) -> Result<(), PluginError> {
        self.0.handle(event, screen.into()).await
    }
}

/// Exports a [`HubPlugin`] as the plugin's hub part (hub.wasm): once, in the crate built with the feature hub.
///
/// ```ignore
/// struct SessionListRewind;
/// impl gasho_plugin::hub::HubPlugin for SessionListRewind { type View = gasho_plugin::view::NoViews; /* … */ }
/// gasho_plugin::hub_plugin!(SessionListRewind);
/// ```
#[macro_export]
macro_rules! hub_plugin {
    ($plugin:ty) => {
        #[doc(hidden)]
        type __GashoHubExport = $crate::hub::Export<$plugin>;
        $crate::bindings::hub::export!(__GashoHubExport with_types_in $crate::bindings::hub);
    };
}
