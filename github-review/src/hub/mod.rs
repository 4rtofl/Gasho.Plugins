// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The hub part of GitHub Review (hub.wasm), on the Gasho server: it puts the answers of the daemon part of every working
//! server together, and draws the review page, the panel of a pull request and the templates of the settings screen for
//! every device.

pub mod actions;
pub mod batch;
pub mod buttons;
pub mod detail;
pub mod fit;
pub mod listing;
pub mod lists;
pub mod page;
pub mod panel;
pub mod progress;
pub mod questions;
pub mod repos;
pub mod review;
pub mod row;
pub mod servers;
pub mod settings;
pub mod templates;
pub mod when;
pub mod work;

mod at_work;
mod told;

use gasho_plugin::PluginError;
use gasho_plugin::hub::{Call, HubPlugin};
use gasho_plugin::text::from_json;
use gasho_plugin::tree::{NodeRef, Tree, UiEvent};
use gasho_plugin::view::{Context, Notice, NoticeTone, Screen, View, ViewContext};

use crate::hub::panel::PrPanel;
use crate::hub::review::Review;
use crate::hub::settings::Templates;

pub struct Hub;

impl HubPlugin for Hub {
    type View = Views;

    fn changed(what: String, _key: Option<String>) {
        told::tell(&what);
    }

    async fn call(method: String, params: String, call: Call) -> Result<String, PluginError> {
        match (method.as_str(), call.machine) {
            // The daemon part of a working server removed a worktree or a session that was done with, or could not:
            // { text } says so to the person, { ok } whether it went.
            ("tidied", Some(machine)) if call.caller == "daemon" => {
                let p: Tidied =
                    from_json(&params).map_err(|e| PluginError::internal(format!("tidied of {machine}: {e}")))?;
                let tone = if p.ok { NoticeTone::Info } else { NoticeTone::Error };
                told::notify_all(&p.text, &Notice::default().tone(tone));
                lists::outdated(&machine);
                Ok("null".into())
            }
            _ => Err(PluginError::internal(format!("there is no method {method} here"))),
        }
    }
}

#[derive(serde::Deserialize)]
struct Tidied {
    text: String,
    ok: bool,
}

/// The views of the hub part, by their ids in gasho-plugin.json.
pub enum Views {
    Review(Review),
    Panel(PrPanel),
    Templates(Templates),
    /// An id of another version's.
    Unknown,
}

impl View for Views {
    fn new(instance: String, context: Context) -> Self {
        let id = context.get().id.clone();
        match id.as_str() {
            review::ID => Self::Review(Review::new(instance, context)),
            panel::ID => Self::Panel(PrPanel::new(instance, context)),
            settings::ID => Self::Templates(Templates::new(instance, context)),
            _ => Self::Unknown,
        }
    }

    fn update(&self, before: &ViewContext) {
        match self {
            Self::Review(v) => v.update(before),
            Self::Panel(v) => v.update(before),
            Self::Templates(v) => v.update(before),
            Self::Unknown => {}
        }
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        match self {
            Self::Review(v) => v.render(t),
            Self::Panel(v) => v.render(t),
            Self::Templates(v) => v.render(t),
            Self::Unknown => t.nothing(),
        }
    }

    async fn handle(&self, event: UiEvent, screen: Screen) -> Result<(), PluginError> {
        match self {
            Self::Review(v) => v.handle(event, screen).await,
            Self::Panel(v) => v.handle(event, screen).await,
            Self::Templates(v) => v.handle(event, screen).await,
            Self::Unknown => Ok(()),
        }
    }
}

gasho_plugin::hub_plugin!(Hub);
