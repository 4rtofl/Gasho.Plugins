// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The trees of the selection's popup (answer-selection "meaning"), as the daemon part's view and the app part's view
// both draw them (src/view.rs): the tests of both parts compare their render with these.

use serde_json::{Value, json};

pub fn button(label: &str, action: &str, icon: &str) -> Value {
    json!({ "part": { "tag": "button", "val": { "label": label, "action": action, "style": "ghost", "icon": icon, "disabled": false } } })
}

pub fn before_pressed() -> Value {
    json!({ "nodes": [button("意味を調べる", "ask", "book-open")] })
}

pub fn looking_up() -> Value {
    json!({ "nodes": [{ "part": { "tag": "progress", "val": { "label": "意味を調べています…" } } }] })
}

pub fn answered(word: &str, meaning: &str) -> Value {
    json!({ "nodes": [
        { "part": { "tag": "text", "val": { "text": word, "style": "small", "tone": "neutral", "selectable": false } } },
        { "part": { "tag": "text", "val": { "text": meaning, "style": "normal", "tone": "neutral", "selectable": true } } },
        button("もう一度調べる", "retry", "refresh-cw"),
        button("コピー", "copy", "copy"),
        { "part": { "tag": "stack", "val": { "direction": "row", "gap": "small", "align": "start", "spread": false, "children": [2, 3] } } },
        { "part": { "tag": "stack", "val": { "direction": "column", "gap": "small", "align": "start", "spread": false, "children": [0, 1, 4] } } },
    ] })
}

pub fn failed(message: &str) -> Value {
    json!({ "nodes": [
        { "part": { "tag": "text", "val": { "text": message, "style": "normal", "tone": "danger", "selectable": false } } },
        button("もう一度調べる", "retry", "refresh-cw"),
        { "part": { "tag": "stack", "val": { "direction": "column", "gap": "small", "align": "start", "spread": false, "children": [0, 1] } } },
    ] })
}
