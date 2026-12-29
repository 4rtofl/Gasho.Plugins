// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The daemon part of KAIMAMI (daemon.wasm): a peek at a session, by a copy of it that gasho-daemon makes and asks once
//! (peek.rs), the session's peeks that answered (history.rs), and the panel that shows them (panel.rs).
#![cfg(feature = "daemon")]

use std::path::PathBuf;
use std::rc::Rc;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::{DaemonPlugin, host};

mod clock;
mod history;
mod left;
mod panel;
mod peek;
mod prompt;
mod slots;

pub use panel::Panel;
use peek::Peeks;

gasho_plugin::part_static! {
    static PEEKS: Rc<Peeks> = Rc::new(Peeks::new(PathBuf::from(host::data_dir())));
}

pub struct Kaimami;

impl DaemonPlugin for Kaimami {
    type View = Panel;

    /// Forgets the sessions not peeked at for long, and removes what the daemon.js before left.
    async fn run() -> Result<(), PluginError> {
        let peeks = PEEKS.with(Rc::clone);
        history::forget_stale(&peeks.data_dir);
        peeks.closing.unless_stopped(left::sweep(&peeks.data_dir)).await;
        Ok(())
    }

    async fn stop() {
        PEEKS.with(Rc::clone).stop();
    }
}

gasho_plugin::daemon_plugin!(Kaimami);
