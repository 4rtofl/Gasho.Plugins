// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A plugin's app part (world gasho:plugin/app-plugin, app.wasm), which Gasho.GPUI runs on the person's machine: what
//! the app gives it, and the exports it has, made from an [`AppPlugin`] by [`crate::app_plugin!`].
//!
//! It draws the plugin's views in the app, and handles what the person does in them there, with no round trip: what
//! takes work is asked of the daemon part ([`crate::daemons::call`]), with the caller "app". It runs no command and
//! reaches no network.

use std::marker::PhantomData;

use crate::bindings::app::exports::gasho::plugin::{lifecycle, ui_2};
use crate::bindings::{parts, types, ui_types};
use crate::error::PluginError;
use crate::view::{Context, Session, View, ViewContext, Worktree};

pub use crate::shared;

/// This plugin's app part, in the app that runs it (WIT app-host).
pub mod host {
    use crate::bindings::app::gasho::plugin::app_host as wit;
    use crate::testing::current;

    pub use crate::bindings::types::LogLevel;

    /// The plugin's id (gasho-plugin.json `id`).
    pub fn id() -> String {
        current().map_or_else(wit::id, |f| f.id())
    }

    /// The version installed on the Gasho server (gasho-plugin.json `version`).
    pub fn version() -> String {
        current().map_or_else(wit::version, |f| f.version())
    }

    /// The plugin API the app serves ("2.3").
    pub fn api() -> String {
        current().map_or_else(wit::api, |f| f.api_version())
    }

    /// The values of the settings with scope "app" (the app keeps its own), defaults included: a JSON object (an empty
    /// one when the app gives what is not JSON). Read it at each use: it changes when the setting does.
    pub fn settings() -> serde_json::Map<String, serde_json::Value> {
        let text = current().map_or_else(wit::settings, |f| f.settings_json());
        match serde_json::from_str(&text) {
            Ok(serde_json::Value::Object(o)) => o,
            _ => serde_json::Map::new(),
        }
    }

    /// The plugin's own folder in the app's data, on the person's machine (an absolute path), the only one it can open.
    pub fn data_dir() -> String {
        current().map_or_else(wit::data_dir, |f| f.data_dir())
    }

    /// Writes to the app's log, with the plugin's id.
    pub fn log(level: LogLevel, message: &str) {
        match current() {
            Some(f) => f.log(level, message),
            None => wit::log(level, message),
        }
    }
}

/// A plugin's app part. Every function has a default but [`AppPlugin::View`]: the part's views, made by the app for
/// each place it shows one. Export it with [`crate::app_plugin!`].
#[allow(async_fn_in_trait)]
pub trait AppPlugin: 'static {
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

    /// Something it reads changed: "settings", "sessions", "worktrees", "machines", "refresh" (its daemon part or hub
    /// part called ui-host.refresh), or "shared" with its `key`.
    fn changed(what: String, key: Option<String>) {
        let _ = (what, key);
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

/// The exports of the app part `P` (lifecycle, ui), for wit-bindgen's export!: see [`crate::app_plugin!`].
pub struct Export<P>(PhantomData<P>);

/// A view of `P`, as the resource ui-2.view, and what it shows for.
pub struct ViewResource<V> {
    view: V,
    context: Context,
}

impl<P: AppPlugin> lifecycle::Guest for Export<P> {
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

impl<P: AppPlugin> ui_2::Guest for Export<P> {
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

/// Exports an [`AppPlugin`] as the plugin's app part (app.wasm): once, in the crate built with the feature app.
///
/// ```ignore
/// struct WordMeaning;
/// impl gasho_plugin::app::AppPlugin for WordMeaning { type View = Meaning; }
/// gasho_plugin::app_plugin!(WordMeaning);
/// ```
#[macro_export]
macro_rules! app_plugin {
    ($plugin:ty) => {
        #[doc(hidden)]
        type __GashoAppExport = $crate::app::Export<$plugin>;
        $crate::bindings::app::export!(__GashoAppExport with_types_in $crate::bindings::app);
    };
}
