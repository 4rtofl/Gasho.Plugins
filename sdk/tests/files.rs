// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The files of the data-dir (files): written whole or not at all, and never over one that cannot be read.

use std::fs;
use std::io::Read;
use std::path::PathBuf;

use gasho_plugin::PluginError;
use gasho_plugin::files::{read_json, write_json, write_whole};
use gasho_plugin::testing::FakeHost;
use gasho_plugin::tree::{NodeRef, Tree, UiEvent, action};
use gasho_plugin::view::{Context, Screen, View, ViewContext};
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

/// Reads a file where its param "in" says.
struct Reader(Context);

fn read_in(context: &ViewContext, place: &str) {
    if context.param("in").as_deref() == Some(place) {
        let _ = read_json("/nowhere/a.json");
    }
}

impl View for Reader {
    fn new(_instance: String, context: Context) -> Self {
        read_in(&context.get(), "new");
        Self(context)
    }

    fn update(&self, _before: &ViewContext) {
        read_in(&self.0.get(), "update");
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        read_in(&self.0.get(), "render");
        let context = self.0.clone();
        gasho_plugin::spawn(async move { read_in(&context.get(), "spawn") });
        t.nothing()
    }

    async fn handle(&self, _event: UiEvent, _screen: Screen) -> Result<(), PluginError> {
        read_in(&self.0.get(), "handle");
        Ok(())
    }
}

/// Everything that happens to a view, which reads a file in `place`.
fn reads_in(place: &str) {
    let host = FakeHost::new();
    let mut context = ViewContext::default();
    context.params.push(("in".into(), place.into()));
    let view = host.view::<Reader>(context);
    view.change(|c| c.app.narrow = true);
    view.render();
    view.handle(action("a")).unwrap();
    host.run_tasks();
}

#[test]
fn a_file_is_read_in_handle_and_in_a_task_that_render_started() {
    reads_in("handle");
    reads_in("spawn");
}

#[test]
#[should_panic(expected = "a view's new cannot wait: read and write files in a task (gasho_plugin::spawn)")]
fn a_file_read_as_a_view_is_made_fails_the_test() {
    reads_in("new");
}

#[test]
#[should_panic(expected = "a view's update cannot wait")]
fn a_file_read_in_update_fails_the_test() {
    reads_in("update");
}

#[test]
#[should_panic(expected = "a view's render cannot wait")]
fn a_file_read_in_render_fails_the_test() {
    reads_in("render");
}
