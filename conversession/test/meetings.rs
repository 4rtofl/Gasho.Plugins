// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Whole meetings go as they were recorded (test/fixtures/meetings/; from the TypeScript, and anew with the prompts of
//! 1.1.2): every command with its arguments, stdin and time, every answer, and the files that are left.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::ExecError;
use gasho_plugin::testing::FakeHost;
use gasho_plugin::time::{now, sleep};
use gasho_plugin_conversession::engine::Engine;
use serde_json::{Value, json};

type Commands = Rc<RefCell<Vec<Value>>>;

/// Lets the CLIs answer as recorded: each command is one of those recorded at the same time.
fn answer(host: &FakeHost, recorded: Vec<Value>, start: u64) -> (Commands, Commands) {
    let left: Commands = Rc::new(RefCell::new(recorded));
    let unknown = Commands::default();
    let (from, others) = (left.clone(), unknown.clone());
    host.on_spawn(move |call, child| {
        let at = now() - start;
        assert!(call.options.cwd.as_ref().is_some_and(|c| c.ends_with("/work")));
        assert_eq!(call.options.env, [("NO_COLOR".to_owned(), "1".to_owned())]);
        let is_it = |r: &Value| r["at"] == at && r["command"] == call.command && r["args"] == json!(call.args);
        let missing = from
            .borrow()
            .iter()
            .position(|r| is_it(r) && r["answer"]["notFound"] == true);
        if let Some(missing) = missing {
            from.borrow_mut().remove(missing);
            return Err(ExecError::not_found(&call.command));
        }
        // Which of those that begin together this is, its stdin tells.
        let (from, others, call) = (from.clone(), others.clone(), call.clone());
        Ok(Box::pin(async move {
            let stdin = String::from_utf8(child.read_to_end().await).unwrap();
            let is_it = |r: &Value| {
                r["at"] == at && r["command"] == call.command && r["args"] == json!(call.args) && r["stdin"] == stdin
            };
            let found = from.borrow().iter().position(is_it);
            let Some(found) = found else {
                let ran = json!({ "at": at, "command": call.command, "args": call.args, "stdin": stdin });
                others.borrow_mut().push(ran);
                return 0;
            };
            let answer = from.borrow_mut().remove(found)["answer"].take();
            sleep(Duration::from_millis(answer["tookMs"].as_u64().unwrap())).await;
            child.print(answer["stdout"].as_str().unwrap_or_default()).await;
            child.eprint(answer["stderr"].as_str().unwrap_or_default()).await;
            i32::try_from(answer["exitCode"].as_i64().unwrap_or(0)).unwrap()
        }))
    });
    (left, unknown)
}

fn files(dir: &Path) -> BTreeMap<String, Value> {
    let read = |e: fs::DirEntry| {
        let text = fs::read_to_string(e.path()).unwrap();
        (
            e.file_name().into_string().unwrap(),
            serde_json::from_str(&text).unwrap(),
        )
    };
    fs::read_dir(dir).unwrap().map(|e| read(e.unwrap())).collect()
}

fn play(name: &str) {
    let file = format!("{}/test/fixtures/meetings/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let mut scene: Value = serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap();
    let start = scene["now"].as_u64().unwrap();
    let host = FakeHost::new();
    host.now(start);
    let Value::Array(recorded) = scene["commands"].take() else {
        panic!("{name} has no commands")
    };
    let (left, unknown) = answer(&host, recorded, start);

    let is_usual = scene["random"] == 0.99;
    assert!(is_usual || scene["random"] == 0.4);
    let random: fn() -> f64 = if is_usual { || 0.99 } else { || 0.4 };
    let new = || Rc::new(Engine::new(&host.data_dir()).with_random(random));
    let mut engine = new();
    engine.ready().unwrap();
    for step in scene["steps"].as_array().unwrap() {
        let at = step["at"].as_u64().unwrap();
        host.advance(Duration::from_millis(start + at - now()));
        if step["restart"] == true {
            let old = engine.clone();
            assert!(
                host.start(async move { old.stop().await }).is_done(),
                "{name}: it does not stop at {at}"
            );
            engine = new();
            engine.ready().unwrap();
            continue;
        }
        let method = step["method"].as_str().unwrap();
        let (called, params) = (engine.clone(), step["params"].to_string());
        let named = method.to_owned();
        let answer = host
            .start(async move { called.call(&named, &params).await })
            .take()
            .unwrap();
        let told = match answer {
            Ok(text) => json!({ "answer": serde_json::from_str::<Value>(&text).unwrap() }),
            Err(e) => json!({ "error": e.message() }),
        };
        for key in ["answer", "error"] {
            assert_eq!(told.get(key), step.get(key), "{name}: {method} at {at}");
        }
    }
    host.advance(Duration::from_millis(
        start + scene["forMs"].as_u64().unwrap() + 50 - now(),
    ));

    assert_eq!(
        *unknown.borrow(),
        [] as [Value; 0],
        "{name}: commands that were not run before"
    );
    assert_eq!(
        *left.borrow(),
        [] as [Value; 0],
        "{name}: commands that are not run any more"
    );
    assert_eq!(host.logs().len(), 0, "{name}");
    let kept = files(&Path::new(&host.data_dir()).join("meetings"));
    assert_eq!(json!(kept), scene["files"], "{name}: the files");
    let _ = fs::remove_dir_all(host.data_dir());
}

macro_rules! meetings {
    ($($(#[$about:meta])* $name:ident: $file:literal;)+) => {
        $($(#[$about])* #[test] fn $name() { play($file); })+

        #[test]
        fn every_recorded_meeting_is_played() {
            let played = [$(concat!($file, ".json")),+];
            for e in fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/test/fixtures/meetings")).unwrap() {
                let name = e.unwrap().file_name().into_string().unwrap();
                assert!(played.contains(&name.as_str()), "{name} is not played");
            }
        }
    };
}

meetings! {
    it_goes_from_the_opening_round_to_the_minutes: "to-the-minutes";
    searches_go_on_beside_the_discussion: "searches";
    all_wait_when_all_search: "all-search";
    a_raised_hand_pauses_it_and_a_message_goes_on: "hand-raised";
    a_hand_nobody_holds_falls_after_30_s: "hand-left";
    the_ones_that_fail_or_run_a_command_leave: "left-alone";
    one_that_left_is_put_back: "rejoins";
    it_waits_after_a_restart_and_goes_on_when_told: "restarts";
    the_first_questions_are_made_for_the_topic: "asks-anew";
    the_one_called_by_name_speaks_next: "calls-by-name";
    the_time_runs_out_and_the_minutes_are_tried_again: "out-of-time";
    it_wraps_up_when_told: "wraps-up";
    it_wraps_up_before_it_began: "wraps-up-first";
    the_last_round_follows_the_opening_round: "limits-at-once";
    one_that_is_removed_ends: "removed";
}
