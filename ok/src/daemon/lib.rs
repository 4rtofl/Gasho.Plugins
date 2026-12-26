// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The daemon part of OK (daemon.wasm): the prompts the person is likely to send next to a session, predicted from the
//! end of its conversation (predict.rs) and shown below the latest reply (suggestions.rs), and the history of what the
//! person sent after the suggestions (history.rs), which the settings screen counts and removes (settings.rs).
#![cfg(feature = "daemon")]

pub mod history;
pub mod predict;
mod prompt;
mod settings;
mod suggestions;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::DaemonPlugin;
use gasho_plugin::tree::{NodeRef, Tree, UiEvent};
use gasho_plugin::view::{Context, Screen, View, ViewContext};

use settings::Settings;
use suggestions::Suggestions;

pub struct Ok;

impl DaemonPlugin for Ok {
    type View = Views;

    fn changed(what: String, _key: Option<String>) {
        match what.as_str() {
            "sessions" => suggestions::follow(),
            "settings" => suggestions::draw_all(),
            _ => {}
        }
    }
}

/// The views of gasho-plugin.json, by their ids.
pub enum Views {
    Suggestions(Suggestions),
    Settings(Settings),
    /// An id of another version's.
    Unknown,
}

impl View for Views {
    fn new(instance: String, context: Context) -> Self {
        let id = context.get().id.clone();
        match id.as_str() {
            "suggestions" => Self::Suggestions(Suggestions::new(instance, context)),
            "settings" => Self::Settings(Settings::new(instance, context)),
            _ => Self::Unknown,
        }
    }

    fn update(&self, before: &ViewContext) {
        match self {
            Self::Suggestions(v) => v.update(before),
            Self::Settings(v) => v.update(before),
            Self::Unknown => {}
        }
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        match self {
            Self::Suggestions(v) => v.render(t),
            Self::Settings(v) => v.render(t),
            Self::Unknown => t.nothing(),
        }
    }

    async fn handle(&self, event: UiEvent, screen: Screen) -> Result<(), PluginError> {
        match self {
            Self::Suggestions(v) => v.handle(event, screen).await,
            Self::Settings(v) => v.handle(event, screen).await,
            Self::Unknown => Result::Ok(()),
        }
    }
}

gasho_plugin::daemon_plugin!(Ok);
