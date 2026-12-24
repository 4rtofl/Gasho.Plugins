// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The sessions and the worktrees that the part knows of: the hub part those of all working servers, the daemon part
//! those of its own.

use gasho_plugin::view::{Session, Worktree};

#[derive(Default)]
pub struct Known {
    pub sessions: Vec<Session>,
    pub worktrees: Vec<Worktree>,
}

impl Known {
    pub fn now() -> Self {
        #[cfg(feature = "hub")]
        let (sessions, worktrees) = (gasho_plugin::daemons::sessions(), gasho_plugin::daemons::worktrees());
        #[cfg(feature = "daemon")]
        let (sessions, worktrees) = (
            gasho_plugin::daemon::sessions::all(),
            gasho_plugin::daemon::worktrees::all(),
        );
        #[cfg(not(any(feature = "daemon", feature = "hub")))]
        let (sessions, worktrees) = Default::default();
        Self { sessions, worktrees }
    }
}

/// What a session is called.
pub fn title_of(session: &Session) -> String {
    let title = session.title.as_ref().or(session.name.as_ref());
    title.unwrap_or(&session.id).clone()
}
