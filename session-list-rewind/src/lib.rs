// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The hub part of Session List Rewind of plugin API 2 (hub.wasm): the sidebar's session list ("session-categories"),
//! the sessions of all working servers in one category per repository (categories.rs), as the web.js of plugin API 1
//! has it. gasho-plugin-host runs it on the Gasho server, and Gasho's apps draw its tree in place of their list of
//! worktrees. It has no daemon part and no views.

pub mod categories;
#[cfg(feature = "hub")]
mod hub;

#[cfg(feature = "hub")]
pub use hub::SessionListRewind;
