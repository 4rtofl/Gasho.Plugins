// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the tests of gh.rs and git.rs share: the answers recorded of the plugins' TypeScript.
#![allow(dead_code)]

use serde_json::Value;

/// The rows of the function `name` in fixtures/github.json: its input, and what it answered (null for undefined).
pub fn fixture(name: &str) -> Vec<(Value, Value)> {
    let all: Value = serde_json::from_str(include_str!("../fixtures/github.json")).unwrap();
    let rows = all[name].as_array().unwrap();
    assert!(!rows.is_empty());
    rows.iter().map(|r| (r[0].clone(), r[1].clone())).collect()
}

/// `v` without its fields that are null: an answer has no field for what is not there.
pub fn optional(mut v: Value) -> Value {
    if let Some(o) = v.as_object_mut() {
        o.retain(|_, v| !v.is_null());
    }
    v
}
