// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Just Chat's part of Gasho's settings: the working server that new chats run on.

use gasho_plugin::PluginError;
use gasho_plugin::reads::Watch;
use gasho_plugin::tree::{EventValue, NodeRef, SelectOption, Tree, UiEvent};
use gasho_plugin::view::Context;

use super::servers::{self, CHOSEN, NO_SERVER, for_new_chats};

const HELP: &str =
    "新しいチャットを、この working server で起動する。今あるチャットは、作った working server で動き続ける。";

pub struct Settings {
    context: Context,
    chosen: Watch<(), Option<String>>,
}

impl Settings {
    pub fn new(instance: &str, context: Context) -> Self {
        let chosen = CHOSEN.with(|c| c.watch(instance, &context, ()));
        Self { context, chosen }
    }

    pub fn look(&self) {
        self.chosen.update(&self.context, ());
    }

    pub fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let servers = servers::all();
        if servers.is_empty() {
            return t.column([
                t.text("working server").strong(),
                t.text(HELP).small(),
                t.text(NO_SERVER).small(),
            ]);
        }
        let options = servers.iter().map(|s| {
            let (id, name) = (&*s.machine.id, &s.machine.name);
            match s.online {
                true => SelectOption::new(id, name),
                false => SelectOption::new(id, format!("{name}（オフライン）")).disabled(),
            }
        });
        let chosen = self.chosen.latest();
        let current = for_new_chats(&servers, chosen.value.as_ref().and_then(|c| c.as_deref()));
        let current = current.map_or("", |s| &s.machine.id);
        t.select("working-server", "working server", current, options)
            .hint(HELP)
            .on_change("choose")
            .key("working-server")
    }

    pub async fn handle(&self, event: UiEvent) -> Result<(), PluginError> {
        let ("choose", EventValue::Text(id)) = (&*event.action, event.value) else {
            return Ok(());
        };
        servers::choose(id).await.map_err(|e| match e {
            PluginError::User(why) => PluginError::user(format!("覚えられませんでした：{why}")),
            e => e,
        })
    }
}
