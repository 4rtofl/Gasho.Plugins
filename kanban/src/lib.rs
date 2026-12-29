// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! カンバン: the worktrees and my pull requests of the watched repositories, in columns by whose move is next. Its daemon
//! part (daemon.wasm) reads them on each working server, and runs the board plugins there; its hub part (hub.wasm) puts
//! what the working servers answer together and draws the board. One crate, a part a feature.

#[cfg(feature = "daemon")]
pub mod daemon;
#[cfg(feature = "hub")]
pub mod hub;

pub mod card;

#[cfg(feature = "daemon")]
pub use daemon::Kanban;
#[cfg(all(feature = "hub", not(feature = "daemon")))]
pub use hub::Kanban;

#[cfg(feature = "daemon")]
gasho_plugin::daemon_plugin!(Kanban);
#[cfg(all(feature = "hub", not(feature = "daemon")))]
gasho_plugin::hub_plugin!(Kanban);
