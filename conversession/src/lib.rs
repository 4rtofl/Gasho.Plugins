// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Conversession: several AIs and a person hold a meeting within a time limit, and it ends with minutes. The daemon part
//! (feature `daemon`, daemon.wasm) keeps the meetings of its working server and makes them go on, and the hub part
//! (feature `hub`, hub.wasm) draws the page and the settings, for the meetings of all working servers.

pub mod types;
mod words;

#[cfg(feature = "daemon")]
mod daemon;
#[cfg(feature = "daemon")]
pub use daemon::*;

#[cfg(feature = "hub")]
mod hub;
#[cfg(feature = "hub")]
pub use hub::*;
