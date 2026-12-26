// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The hub part of Conversession (hub.wasm): its page, with the meetings of all working servers, and its settings.

use std::cell::RefCell;
use std::collections::BTreeSet;

use gasho_plugin::PluginError;
use gasho_plugin::hub::HubPlugin;
use gasho_plugin::tree::{NodeRef, Tree, UiEvent};
use gasho_plugin::view::{Context, Screen, View, ViewContext};

mod hands;
mod meetings;
mod models;
mod new_meeting;
mod page;
mod repositories;
mod room;
mod servers;
mod settings;

use page::Page;
use settings::Settings;

/// The page's id, in links too.
const PAGE: &str = "conversession";

gasho_plugin::part_static! {
    /// The views shown now.
    static SHOWN: RefCell<BTreeSet<String>> = RefCell::default();
}

pub struct ConversessionHub;

impl HubPlugin for ConversessionHub {
    type View = HubView;

    fn changed(what: String, key: Option<String>) {
        match (&*what, key.as_deref()) {
            // A view looks at them when it is drawn.
            ("machines", _) => SHOWN.with(|s| s.borrow().iter().for_each(|i| gasho_plugin::invalidate(i))),
            ("shared", Some(servers::WORKING_SERVER)) => servers::CHOSEN.with(|c| c.outdate(|()| true)),
            _ => {}
        }
    }
}

pub struct HubView {
    instance: String,
    part: Part,
}

enum Part {
    Page(Page),
    Settings(Settings),
}

impl View for HubView {
    fn new(instance: String, context: Context) -> Self {
        SHOWN.with(|s| s.borrow_mut().insert(instance.clone()));
        let part = match &*context.get().slot {
            "settings" => Part::Settings(Settings::new(&instance, context)),
            _ => Part::Page(Page::new(&instance, context)),
        };
        Self { instance, part }
    }

    fn update(&self, _before: &ViewContext) {
        match &self.part {
            Part::Page(p) => drop(p.look()),
            Part::Settings(s) => s.look(),
        }
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        match &self.part {
            Part::Page(p) => p.render(t),
            Part::Settings(s) => s.render(t),
        }
    }

    async fn handle(&self, event: UiEvent, screen: Screen) -> Result<(), PluginError> {
        match &self.part {
            Part::Page(p) => p.handle(event, screen).await,
            Part::Settings(s) => s.handle(event).await,
        }
    }
}

impl Drop for HubView {
    fn drop(&mut self) {
        SHOWN.with(|s| s.borrow_mut().remove(&self.instance));
    }
}

gasho_plugin::hub_plugin!(ConversessionHub);
