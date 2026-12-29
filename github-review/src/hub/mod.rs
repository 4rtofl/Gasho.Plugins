// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The hub part of GitHub Review (hub.wasm), on the Gasho server: it puts the answers of the daemon part of every working
//! server together, and draws the review page, the panel of a pull request and the templates of the settings screen for
//! every device.

pub mod detail;
pub mod fit;
pub mod listing;
pub mod lists;
pub mod page;
pub mod panel;
pub mod progress;
pub mod repos;
pub mod review;
pub mod row;
pub mod servers;
pub mod settings;
pub mod templates;
pub mod when;
pub mod work;

mod told;

use gasho_plugin::PluginError;
use gasho_plugin::hub::HubPlugin;
use gasho_plugin::tree::{NodeRef, Tree, UiEvent};
use gasho_plugin::view::{Context, Screen, View, ViewContext};

use crate::hub::panel::PrPanel;
use crate::hub::review::Review;
use crate::hub::settings::Templates;

pub struct Hub;

impl HubPlugin for Hub {
    type View = Views;

    fn changed(what: String, _key: Option<String>) {
        told::tell(&what);
    }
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
