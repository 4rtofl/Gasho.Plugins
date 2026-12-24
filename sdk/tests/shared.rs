// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The values the Gasho server keeps for all of a plugin's parts (WIT shared), on the fake host: the same functions in the
// daemon part, the hub part and the app part.
#![cfg(any(feature = "daemon", feature = "hub", feature = "app"))]

use std::cell::RefCell;

use gasho_plugin::PluginError;
#[cfg(feature = "app")]
use gasho_plugin::app::{AppPlugin as Plugin, shared};
#[cfg(feature = "daemon")]
use gasho_plugin::daemon::{DaemonPlugin as Plugin, shared};
#[cfg(feature = "hub")]
use gasho_plugin::hub::{HubPlugin as Plugin, shared};
use gasho_plugin::testing::{FakeHost, block_on};
use gasho_plugin::view::NoViews;
use serde_json::json;

thread_local! {
    static CHANGED: RefCell<Vec<(String, Option<String>)>> = const { RefCell::new(Vec::new()) };
}

struct Watching;

impl Plugin for Watching {
    type View = NoViews;

    fn changed(what: String, key: Option<String>) {
        CHANGED.with(|c| c.borrow_mut().push((what, key)));
    }
}

#[test]
fn shared_values_are_read_written_and_changed_from_outside() {
    let host = FakeHost::new();
    assert_eq!(block_on(shared::get("order")), Ok(None));
    host.shared_value("order", json!(["a"]));
    assert_eq!(block_on(shared::get("order")), Ok(Some(json!(["a"]))));

    block_on(shared::set("order", &json!(["b", "a"]))).unwrap();
    assert_eq!(block_on(shared::get("order")), Ok(Some(json!(["b", "a"]))));
    assert_eq!(host.shared_sets(), [("order".to_owned(), json!(["b", "a"]))]);

    // Another part writes it: the plugin hears of it, and reads the new value.
    host.change_shared::<Watching>("order", json!([]));
    assert_eq!(
        CHANGED.with(|c| c.borrow().clone()),
        [("shared".to_owned(), Some("order".to_owned()))]
    );
    assert_eq!(block_on(shared::get("order")), Ok(Some(json!([]))));
}

#[test]
fn a_shared_value_that_is_refused_is_not_kept() {
    let host = FakeHost::new();
    // As the Gasho server does: 64 KB a key.
    let large = json!("a".repeat(64 * 1024));
    assert!(matches!(block_on(shared::set("k", &large)), Err(PluginError::User(_))));
    assert_eq!(block_on(shared::get("k")), Ok(None));
    host.on_shared_set(|_| Err(PluginError::user("つながっていません。")));
    assert_eq!(
        block_on(shared::set("k", &json!(1))),
        Err(PluginError::user("つながっていません。"))
    );
    assert_eq!(block_on(shared::get("k")), Ok(None));
}
