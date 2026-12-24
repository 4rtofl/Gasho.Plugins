// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Remote Control Shell (daemon.wasm): the panel that a session's button "シェル" opens (gasho-plugin.json
//! `wasm.contributes`), with the terminal of the session's folder, which Gasho draws and keeps, and "終了" in its head,
//! which ends the shell at once (README.md「パネル」).
#![cfg(feature = "daemon")]

use gasho_plugin::PluginError;
use gasho_plugin::daemon::{DaemonPlugin, host};
use gasho_plugin::tree::{NodeRef, Tree, UiEvent};
use gasho_plugin::view::{Context, Screen, View};

pub struct Shell;

impl DaemonPlugin for Shell {
    type View = Panel;
}

pub struct Panel {
    context: Context,
}

impl View for Panel {
    fn new(_instance: String, context: Context) -> Self {
        Self { context }
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let head = t.header("シェル");
        let context = self.context.get();
        let Some(session) = &context.session else {
            return t.nothing();
        };
        head.subtitle(format!("{} · {}", host::machine().name, session.cwd))
            .actions([t.button("終了", "end")]);
        t.fill();
        t.terminal(&session.machine, &session.id).on_exit("ended")
    }

    async fn handle(&self, event: UiEvent, screen: Screen) -> Result<(), PluginError> {
        match (event.action.as_str(), &self.context.get().session) {
            // The panel stays until the shell ended: when it cannot be, the app says why.
            ("end", Some(session)) => screen.end_terminal(&session.machine, &session.id)?,
            // By "終了" here or on another screen, or by `exit`. The app tells it to each screen that shows the shell, and
            // says itself that a connection was lost, after which the shell may run on.
            ("ended", _) => screen.close_panel(),
            _ => {}
        }
        Ok(())
    }
}

gasho_plugin::daemon_plugin!(Shell);
