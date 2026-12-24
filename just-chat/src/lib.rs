// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Just Chat: chats that belong to no folder. The daemon part (feature `daemon`, daemon.wasm) keeps the chats of its
//! working server and runs their sessions, and the hub part (feature `hub`, hub.wasm) draws the page and the settings,
//! for the chats of all working servers.

#[cfg(feature = "daemon")]
mod daemon;
#[cfg(feature = "daemon")]
pub use daemon::*;

#[cfg(feature = "hub")]
mod hub;
#[cfg(feature = "hub")]
pub use hub::*;
