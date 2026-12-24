// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The daemon part of KAIMAMI (daemon.wasm).
#![cfg(feature = "daemon")]

use gasho_plugin::daemon::DaemonPlugin;
use gasho_plugin::view::NoViews;

pub struct Kaimami;

impl DaemonPlugin for Kaimami {
    type View = NoViews;
}

gasho_plugin::daemon_plugin!(Kaimami);
