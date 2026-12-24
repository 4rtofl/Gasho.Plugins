// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The files of the data-dir (files): written whole or not at all, and never over one that cannot be read.

use std::fs;
use std::io::Read;
use std::path::PathBuf;

use gasho_plugin::files::{read_json, write_json, write_whole};
use gasho_plugin::testing::FakeHost;
use serde_json::json;

/// The fake host's data-dir, removed at the end.
struct Dir(FakeHost, PathBuf);

impl Dir {
    fn new() -> Self {
        let host = FakeHost::new();
        let dir = PathBuf::from(host.data_dir());
        Self(host, dir)
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&self.1)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.1);
    }
}

#[test]
fn a_file_is_written_as_the_typescript_wrote_it() {
    let dir = Dir::new();
    let file = dir.1.join("meetings/a.json");
    assert_eq!(read_json(&file).unwrap(), None, "none yet");
    let value = json!({"a": [1, "あ\n😀"], "b": {}, "c": [], "d": null});
    write_json(&file, &value).unwrap();
    // `${JSON.stringify(value, null, 2)}\n`
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "{\n  \"a\": [\n    1,\n    \"あ\\n😀\"\n  ],\n  \"b\": {},\n  \"c\": [],\n  \"d\": null\n}\n"
    );
    assert_eq!(read_json(&file).unwrap(), Some(value));
}

#[test]
fn a_write_puts_a_whole_new_file_in_place_of_the_old_one() {
    let dir = Dir::new();
    let file = dir.1.join("chats.json");
    write_json(&file, &json!({"n": 1})).unwrap();
    let mut old = fs::File::open(&file).unwrap();
    write_json(&file, &json!({"n": 2})).unwrap();
    // The old file was not written over: whoever stops half way leaves it as it was.
    let mut text = String::new();
    old.read_to_string(&mut text).unwrap();
    assert_eq!(text, "{\n  \"n\": 1\n}\n");
    assert_eq!(read_json(&file).unwrap(), Some(json!({"n": 2})));
    assert_eq!(dir.names(), ["chats.json"], "nothing else is left");
}

#[test]
fn a_write_that_stopped_or_failed_leaves_the_old_file() {
    let dir = Dir::new();
    let file = dir.1.join("chats.json");
    write_json(&file, &json!({"n": 1})).unwrap();
    // A part that stopped half way through a write.
    fs::write(dir.1.join("chats.json.0.tmp"), "{\"n\"").unwrap();
    assert_eq!(read_json(&file).unwrap(), Some(json!({"n": 1})));

    // A write that cannot be finished: a folder is in the way.
    let folder = dir.1.join("folder");
    fs::create_dir_all(folder.join("in")).unwrap();
    assert!(write_whole(&folder, "a").is_err());
    assert!(folder.join("in").is_dir());
    assert_eq!(dir.names(), ["chats.json", "chats.json.0.tmp", "folder"]);
}

#[test]
fn half_a_surrogate_pair_does_not_lose_the_file() {
    let dir = Dir::new();
    let file = dir.1.join("a.json");
    write_whole(&file, r#"{"text":"cut \ud83d","n":1}"#).unwrap();
    assert_eq!(read_json(&file).unwrap(), Some(json!({"text": "cut \u{fffd}", "n": 1})));
    assert_eq!(dir.names(), ["a.json"]);
    assert!(dir.0.logs().is_empty());
}

#[test]
fn a_file_that_cannot_be_read_is_set_aside_and_logged() {
    let dir = Dir::new();
    dir.0.now(1_000);
    let file = dir.1.join("a.json");
    for text in ["{\"n\": 1", ""] {
        write_whole(&file, text).unwrap();
        assert_eq!(read_json(&file).unwrap(), None);
        // Taken for none, a new one is written: what could not be read is still there.
        write_json(&file, &json!({"n": 2})).unwrap();
    }
    assert_eq!(dir.names(), ["a.json", "a.json.broken-1000", "a.json.broken-1000-2"]);
    assert_eq!(
        fs::read_to_string(dir.1.join("a.json.broken-1000")).unwrap(),
        "{\"n\": 1"
    );
    let logs = dir.0.logs();
    assert_eq!(logs.len(), 2);
    assert!(logs[0].1.contains("a.json.broken-1000"), "{}", logs[0].1);
}

#[test]
fn a_file_the_system_does_not_give_is_an_error_and_stays() {
    let dir = Dir::new();
    let folder = dir.1.join("a.json");
    fs::create_dir_all(&folder).unwrap();
    assert!(read_json(&folder).is_err());
    assert!(folder.is_dir());
}
