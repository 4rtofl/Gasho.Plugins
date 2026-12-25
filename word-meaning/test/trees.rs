// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The trees of the selection's popup (answer-selection "meaning"), as the daemon part's view and the app part's view
// both draw them (src/view.rs): the tests of both parts compare their render with these. They are written as the trees of
// revision 1 were (plugin API 2.0 and 2.1), and `revision_2` says what stands for the same in revision 2: the view looks
// as it did.

use serde_json::{Value, json};

/// A tree of revision 1 as one of revision 2 that looks the same: what the new revision added is empty.
pub fn revision_2(mut tree: Value) -> Value {
    for node in tree["nodes"].as_array_mut().unwrap() {
        let part = &mut node["part"];
        let tag = part["tag"].as_str().unwrap().to_owned();
        let val = part["val"].as_object_mut().unwrap();
        match tag.as_str() {
            "button" => {
                let action = val.remove("action").unwrap();
                val.insert("press".into(), json!({ "tag": "action", "val": action }));
                val.insert("busy".into(), json!(false));
            }
            "progress" => {
                val.insert("tone".into(), json!("neutral"));
            }
            "text" | "stack" => {}
            other => panic!("no tree here had a {other}"),
        }
    }
    tree["fill"] = json!(false);
    tree
}

pub fn button(label: &str, action: &str, icon: &str) -> Value {
    json!({ "part": { "tag": "button", "val": { "label": label, "action": action, "style": "ghost", "icon": icon, "disabled": false } } })
}

pub fn before_pressed() -> Value {
    revision_2(json!({ "nodes": [button("意味を調べる", "ask", "book-open")] }))
}

pub fn looking_up() -> Value {
    revision_2(json!({ "nodes": [{ "part": { "tag": "progress", "val": { "label": "意味を調べています…" } } }] }))
}

pub fn answered(word: &str, meaning: &str) -> Value {
    revision_2(json!({ "nodes": [
        { "part": { "tag": "text", "val": { "text": word, "style": "small", "tone": "neutral", "selectable": false } } },
        { "part": { "tag": "text", "val": { "text": meaning, "style": "normal", "tone": "neutral", "selectable": true } } },
        button("もう一度調べる", "retry", "refresh-cw"),
        button("コピー", "copy", "copy"),
        { "part": { "tag": "stack", "val": { "direction": "row", "gap": "small", "align": "start", "spread": false, "children": [2, 3] } } },
        { "part": { "tag": "stack", "val": { "direction": "column", "gap": "small", "align": "start", "spread": false, "children": [0, 1, 4] } } },
    ] }))
}

pub fn failed(message: &str) -> Value {
    revision_2(json!({ "nodes": [
        { "part": { "tag": "text", "val": { "text": message, "style": "normal", "tone": "danger", "selectable": false } } },
        button("もう一度調べる", "retry", "refresh-cw"),
        { "part": { "tag": "stack", "val": { "direction": "column", "gap": "small", "align": "start", "spread": false, "children": [0, 1] } } },
    ] }))
}
