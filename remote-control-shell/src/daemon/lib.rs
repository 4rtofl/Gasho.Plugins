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
        // Which shell it is of: an event of this tree may come once the panel is another session's.
        let of = |what: &str| format!("{what} {} {}", session.machine, session.id);
        head.subtitle(format!("{} · {}", host::machine().name, session.cwd))
            .actions([t.button("終了", of("end"))]);
        t.fill();
        t.terminal(&session.machine, &session.id).on_exit(of("ended"))
    }

    async fn handle(&self, event: UiEvent, screen: Screen) -> Result<(), PluginError> {
        let mut words = event.action.splitn(3, ' ');
        let (Some(what), Some(machine), Some(id)) = (words.next(), words.next(), words.next()) else {
            return Ok(());
        };
        let context = self.context.get();
        let shown = context
            .session
            .as_ref()
            .is_some_and(|s| s.machine == machine && s.id == id);
        match what {
            // The panel stays until the shell ended: when it cannot be, the app says why.
            "end" => screen.end_terminal(machine, id)?,
            // By "終了" here or on another screen, or by `exit`. The app tells it to each screen that shows the shell, and
            // says itself that a connection was lost, after which the shell may run on.
            "ended" if shown => screen.close_panel(),
            _ => {}
        }
        Ok(())
    }
}

gasho_plugin::daemon_plugin!(Shell);
