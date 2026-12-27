// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Git: the open issues and pull requests of a session's repository. Its daemon part (daemon.wasm) reads them with the
//! working server's gh, and draws the panels beside the session; its hub part (hub.wasm) draws the tile of the home
//! screen, over all working servers. One crate, a part a feature.

#[cfg(feature = "daemon")]
pub mod daemon;
#[cfg(feature = "hub")]
pub mod hub;

pub mod place;

#[cfg(feature = "daemon")]
pub use daemon::Git;
#[cfg(all(feature = "hub", not(feature = "daemon")))]
pub use hub::Git;

#[cfg(feature = "daemon")]
gasho_plugin::daemon_plugin!(Git);
#[cfg(all(feature = "hub", not(feature = "daemon")))]
gasho_plugin::hub_plugin!(Git);
