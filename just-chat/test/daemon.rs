// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The daemon part against what the one in TypeScript (up to 1.2.3) answered and wrote (test/samples/), and what a
//! sample, one call after another, does not show.

use std::fs;
use std::path::Path;

use gasho_plugin::daemon::{Call, DaemonPlugin};
use gasho_plugin::samples::Samples;
use gasho_plugin::testing::{FakeHost, block_on};
use gasho_plugin_just_chat::JustChat;
use serde_json::{Value, json};

async fn call(method: &str, params: Value) -> Value {
    let answer = JustChat::call(method.into(), params.to_string(), Call::default()).await;
    serde_json::from_str(&answer.unwrap()).unwrap()
}

#[test]
fn it_answers_and_writes_as_the_typescript_did() {
    Samples::read(concat!(env!("CARGO_MANIFEST_DIR"), "/test/samples")).check::<JustChat>();
}

#[test]
fn calls_at_once_lose_no_change() {
    let _host = FakeHost::new();
    let ids = block_on(async {
        let make = (0..8).map(|n| call("create", json!({ "agent": "claude", "title": n.to_string() })));
        let made = gasho_plugin::futures::future::join_all(make).await;
        made.iter().map(|c| c["id"].clone()).collect::<Vec<_>>()
    });
    let list = block_on(async {
        let name = ids[..4]
            .iter()
            .map(|id| call("rename", json!({ "id": id, "title": "新しい題" })));
        let attach = ids[4..]
            .iter()
            .map(|id| call("attach", json!({ "id": id, "sessionId": "s" })));
        gasho_plugin::futures::future::join(
            gasho_plugin::futures::future::join_all(name),
            gasho_plugin::futures::future::join_all(attach),
        )
        .await;
        call("list", Value::Null).await
    });
    let chats = list["chats"].as_array().unwrap();
    assert_eq!(chats.len(), 8);
    assert_eq!(chats.iter().filter(|c| c["title"] == "新しい題").count(), 4);
    assert_eq!(chats.iter().filter(|c| c["sessionId"] == "s").count(), 4);
}

#[test]
fn the_file_is_the_text_that_1_2_wrote_and_nothing_is_left_beside_it() {
    let host = FakeHost::new();
    host.now(1_798_070_400_000);
    let made = block_on(call(
        "create",
        json!({ "agent": "claude", "model": "opus", "title": "題 \"1\"" }),
    ));
    let id = made["id"].as_str().unwrap();
    block_on(call("attach", json!({ "id": id, "sessionId": "s1" })));
    block_on(call("startRemove", json!({ "id": id })));
    let dir = host.data_dir();
    let expected = format!(
        r#"{{
  "chats": [
    {{
      "id": "{id}",
      "title": "題 \"1\"",
      "agent": "claude",
      "model": "opus",
      "createdAt": 1798070400000,
      "sessionId": "s1",
      "removingAt": 1798070400000
    }}
  ]
}}
"#
    );
    assert_eq!(
        fs::read_to_string(Path::new(&dir).join("chats.json")).unwrap(),
        expected
    );
    let mut names: Vec<_> = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
    names.sort();
    assert_eq!(names, ["chats", "chats.json"]);
}
