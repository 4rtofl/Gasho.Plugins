// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The hub part of カンバン (hub.wasm), on the Gasho server: it puts the cards that the daemon part of each working server
//! answers together in one board, and draws it for every device, with the panels beside it.

pub mod boards;
pub mod card;
pub mod chat;
pub mod order;
pub mod page;
pub mod repos;
pub mod talk;
pub mod words;
pub mod work;

use gasho_plugin::PluginError;
use gasho_plugin::hub::HubPlugin;
use gasho_plugin::tree::{NodeRef, Tree, UiEvent};
use gasho_plugin::view::{Context, Screen, View, ViewContext};

use crate::hub::page::Page;

pub struct Kanban;

impl HubPlugin for Kanban {
    type View = Views;

    fn changed(what: String, _key: Option<String>) {
        match what.as_str() {
            "sessions" => boards::sessions_changed(),
            // Drawn again, the views look at the working servers there are now.
            "machines" => boards::draw_all(),
            _ => {}
        }
    }
}

/// The views of the hub part, by their ids in gasho-plugin.json.
pub enum Views {
    Page(Box<Page>),
    Repos(Box<repos::Panel>),
    Chat(Box<chat::Panel>),
    /// An id of another version's.
    Unknown,
}

impl View for Views {
    fn new(instance: String, context: Context) -> Self {
        let id = context.get().id.clone();
        match id.as_str() {
            page::ID => Self::Page(Box::new(Page::new(instance, context))),
            repos::ID => Self::Repos(Box::new(repos::Panel::new(instance, context))),
            chat::ID => Self::Chat(Box::new(chat::Panel::new(instance, context))),
            _ => Self::Unknown,
        }
    }

    fn update(&self, before: &ViewContext) {
        match self {
            Self::Page(v) => v.update(before),
            Self::Repos(v) => v.update(before),
            Self::Chat(v) => v.update(before),
            Self::Unknown => {}
        }
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        match self {
            Self::Page(v) => v.render(t),
            Self::Repos(v) => v.render(t),
            Self::Chat(v) => v.render(t),
            Self::Unknown => t.nothing(),
        }
    }

    async fn handle(&self, event: UiEvent, screen: Screen) -> Result<(), PluginError> {
        match self {
            Self::Page(v) => v.handle(event, screen).await,
            Self::Repos(v) => v.handle(event, screen).await,
            Self::Chat(v) => v.handle(event, screen).await,
            Self::Unknown => Ok(()),
        }
    }
}
