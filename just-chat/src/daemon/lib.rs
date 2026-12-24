// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The daemon part of Just Chat in Rust (daemon.wasm), which will take the place of the one in TypeScript beside it
//! (index.ts; 4rtofl/Gasho.Epic#1671). It has no method yet.
#![cfg(feature = "daemon")]

use gasho_plugin::daemon::DaemonPlugin;
use gasho_plugin::view::NoViews;

pub struct JustChat;

impl DaemonPlugin for JustChat {
    type View = NoViews;
}

gasho_plugin::daemon_plugin!(JustChat);
