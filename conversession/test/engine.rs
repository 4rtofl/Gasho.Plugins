// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the recorded meetings (meetings.rs) do not show: files, restarts, and commands that hang.

use std::cell::Cell;
use std::fs;
use std::io;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::daemon::{Call, DaemonPlugin};
use gasho_plugin::testing::FakeHost;
use gasho_plugin_conversession::Conversession;
use gasho_plugin_conversession::store::code_of;
use serde_json::{Value, json};

mod fake;
use fake::{Does, Kind, Part, clis, is_finished, params, searching, told, turn};

const ID: &str = "0a4f1c52-8b3d-4e6f-9a7b-1c2d3e4f5a6b";

/// Writes a file as another part would.
fn write(part: &Part, id: &str, text: &str) {
    fs::write(part.file(id), text).unwrap();
}

/// A host with a meeting in the middle of its discussion, whose part ended in a turn: the file's text.
fn left_in_a_turn(host: &FakeHost) -> (String, String) {
    clis(host, |kind, _| (kind == Kind::Discussing).then_some(Does::Hangs));
    let part = Part::new(host);
    let id = part.start(&json!({}));
    part.until(&id, |m| {
        m["status"] == "discussing" && m["speakingParticipantIds"] != json!([])
    });
    part.host.start({
        let engine = part.engine.clone();
        async move { engine.stop().await }
    });
    let text = fs::read_to_string(part.file(&id)).unwrap();
    (id, text)
}

// ---- restarts and files ----

#[test]
fn a_meeting_that_was_going_on_is_paused_after_a_restart_and_its_file_stays_until_something_is_done() {
    let host = FakeHost::new();
    let (id, before) = left_in_a_turn(&host);
    host.advance(Duration::from_secs(600));

    let part = Part::new(&host);
    let ran = host.spawns().len();
    let m = part.get(&id);
    assert_eq!(
        (&m["paused"], &m["systemPausedReason"]),
        (&json!(true), &json!("restarted"))
    );
    assert_eq!(
        (&m["runningSince"], &m["speakingParticipantIds"]),
        (&Value::Null, &json!([]))
    );
    assert_eq!(told(&m, "サーバーが再起動したため、一時停止しました。").len(), 1);
    assert_eq!(part.call("list", &json!({}))["activeMeetingId"], json!(id));
    part.advance(600);
    assert_eq!(part.get(&id), m);
    assert_eq!(fs::read_to_string(part.file(&id)).unwrap(), before);
    assert_eq!(host.spawns().len(), ran, "nothing goes on by itself");

    clis(&host, |_, _| None);
    part.call("resume", &json!({ "id": id }));
    assert_ne!(fs::read_to_string(part.file(&id)).unwrap(), before);
    let done = part.until(&id, is_finished);
    assert_eq!(told(&done, "再起動").len(), 1);
}

#[test]
fn a_refused_operation_does_not_write_the_file_after_a_restart() {
    let host = FakeHost::new();
    let (id, before) = left_in_a_turn(&host);
    let part = Part::new(&host);
    for (method, params) in [
        ("send", json!({ "id": id, "text": " " })),
        ("rejoin", json!({ "id": id, "participantId": "p9" })),
        ("retryMinutes", json!({ "id": id })),
        ("start", params(&json!({}))),
    ] {
        part.try_call(method, &params).unwrap_err();
    }
    assert_eq!(fs::read_to_string(part.file(&id)).unwrap(), before);
}

#[test]
fn what_the_part_before_still_writes_is_seen_until_something_is_done() {
    let host = FakeHost::new();
    let (id, before) = left_in_a_turn(&host);
    let part = Part::new(&host);
    part.get(&id);

    // The part of the version before says one more thing, and begins another meeting that is finished.
    let mut file: Value = serde_json::from_str(&before).unwrap();
    let entry = json!({ "seq": 3, "kind": "human", "at": file["updatedAt"], "text": "前の版からの発言" });
    file["entries"].as_array_mut().unwrap().push(entry);
    write(&part, &id, &file.to_string());
    file["id"] = json!(ID);
    file["status"] = json!("finished");
    write(&part, ID, &file.to_string());

    let m = part.get(&id);
    assert_eq!(m["entries"][2]["text"], "前の版からの発言");
    assert_eq!(m["systemPausedReason"], "restarted");
    assert_eq!(part.call("list", &json!({}))["meetings"].as_array().unwrap().len(), 2);

    // It removes one: the first thing done with it finds nothing, and makes no file.
    fs::remove_file(part.file(&id)).unwrap();
    part.try_call("resume", &json!({ "id": id })).unwrap_err();
    assert!(!part.file(&id).exists());
    assert_eq!(part.call("list", &json!({}))["activeMeetingId"], Value::Null);

    // One that this part goes on with is its own.
    let mine = part.start(&json!({}));
    write(&part, &mine, "{}");
    assert_eq!(part.get(&mine)["status"], "opening");
}

#[test]
fn the_time_used_up_to_the_last_save_counts_after_a_restart() {
    let host = FakeHost::new();
    let turns = Rc::new(Cell::new(0));
    let counted = turns.clone();
    clis(&host, move |kind, _| {
        if kind == Kind::Discussing {
            counted.set(counted.get() + 1);
        }
        (counted.get() == 2).then_some(Does::Hangs)
    });
    let part = Part::new(&host);
    let id = part.start(&json!({ "maxTurns": 80 }));
    part.until(&id, |_| turns.get() == 2);
    let file = part.saved(&id);
    let used = file["elapsedMs"].as_i64().unwrap() + file["updatedAt"].as_i64().unwrap()
        - file["runningSince"].as_i64().unwrap();
    assert!(used > 0);
    host.advance(Duration::from_secs(20));
    let after = Part::new(&host);
    assert_eq!(after.get(&id)["elapsedMs"], json!(used));
}

#[test]
fn minutes_cut_by_a_restart_are_written_when_asked_for_again() {
    let host = FakeHost::new();
    clis(&host, |kind, _| (kind == Kind::Minutes).then_some(Does::Hangs));
    let part = Part::new(&host);
    let id = part.start(&json!({}));
    part.until(&id, |m| m["generatingMinutes"] == true);

    clis(&host, |_, _| None);
    let part = Part::new(&host);
    let m = part.get(&id);
    assert_eq!(
        (&m["status"], &m["generatingMinutes"], &m["paused"]),
        (&json!("minutes"), &json!(false), &json!(false))
    );
    assert_eq!(m["minutesError"], "再起動により議事録の作成が中断されました。");
    assert_eq!(
        part.call("retryMinutes", &json!({ "id": id }))["generatingMinutes"],
        true
    );
    part.until(&id, is_finished);
}

#[test]
fn a_file_without_some_fields_or_with_half_a_letter_is_read_and_goes_on() {
    let host = FakeHost::new();
    let (id, before) = left_in_a_turn(&host);
    let mut file: Value = serde_json::from_str(&before).unwrap();
    for key in [
        "runningSince",
        "handRaised",
        "researchCount",
        "closingDoneIds",
        "pendingResearch",
        "mentionChainCount",
        "lastSpeakerId",
    ] {
        file.as_object_mut().unwrap().remove(key).unwrap();
    }
    file["participants"][0]
        .as_object_mut()
        .unwrap()
        .remove("researching")
        .unwrap();
    file["fromALaterVersion"] = json!({ "a": 1 });
    file["topic"] = json!("絵文字の途中 HALF");
    fs::write(
        Path::new(&host.data_dir()).join("meetings").join(format!("{id}.json")),
        file.to_string().replace("HALF", r"\ud83d"),
    )
    .unwrap();

    clis(&host, |_, _| None);
    let part = Part::new(&host);
    assert_eq!(part.get(&id)["topic"], "絵文字の途中 \u{fffd}");
    part.call("resume", &json!({ "id": id }));
    part.until(&id, is_finished);
    let saved = part.saved(&id);
    assert_eq!(saved["fromALaterVersion"], json!({ "a": 1 }));
    assert_eq!(saved["closingDoneIds"].as_array().unwrap().len(), 2);
}

#[test]
fn a_file_that_cannot_be_read_as_a_meeting_is_neither_written_nor_moved_nor_removed() {
    let host = FakeHost::new();
    clis(&host, |_, _| None);
    let part = Part::new(&host);
    let files = [
        ("0a4f1c52-8b3d-4e6f-9a7b-000000000001", "{ not json"),
        ("0a4f1c52-8b3d-4e6f-9a7b-000000000002", "null"),
        (
            "0a4f1c52-8b3d-4e6f-9a7b-000000000003",
            r#"{"id":"0a4f1c52-8b3d-4e6f-9a7b-000000000003","topic":"t"}"#,
        ),
        (
            "0a4f1c52-8b3d-4e6f-9a7b-000000000004",
            r#"{"id":"0a4f1c52-8b3d-4e6f-9a7b-000000000004","topic":"t","participants":[],"entries":[null]}"#,
        ),
    ];
    for (id, text) in files {
        write(&part, id, text);
    }
    let part = Part::new(&host);
    assert_eq!(part.call("list", &json!({}))["meetings"], json!([]));
    for (id, _) in files {
        for method in [
            "get",
            "send",
            "handRaise",
            "pause",
            "resume",
            "wrapUp",
            "rejoin",
            "retryMinutes",
            "remove",
        ] {
            part.try_call(method, &json!({ "id": id, "text": "t", "participantId": "p1" }))
                .unwrap_err();
        }
    }
    let id = part.start(&json!({}));
    part.until(&id, is_finished);
    for (id, text) in files {
        assert_eq!(fs::read_to_string(part.file(id)).unwrap(), text);
    }
    assert_eq!(
        fs::read_dir(part.file(ID).parent().unwrap()).unwrap().count(),
        files.len() + 1
    );
}

#[test]
fn a_save_that_fails_is_told_once_and_tried_again_until_it_goes_well() {
    let host = FakeHost::new();
    clis(&host, |_, _| None);
    let part = Part::new(&host);
    let id = part.start(&json!({}));
    let dir = part.file(&id).parent().unwrap().to_owned();
    // No folder can be made where a file is.
    fs::remove_dir_all(&dir).unwrap();
    fs::write(&dir, "").unwrap();
    let done = part.until(&id, is_finished);
    let lines = told(&done, "保存できませんでした");
    assert_eq!(
        lines,
        ["会議を保存できませんでした（EEXIST）。保存できるまで繰り返し試します。"]
    );
    part.advance(25);
    assert_eq!(part.get(&id), done);

    fs::remove_file(&dir).unwrap();
    part.advance(11);
    let saved = part.saved(&id);
    assert_eq!(
        (&saved["status"], &saved["entries"]),
        (&json!("finished"), &done["entries"])
    );
    assert_eq!(host.pending_tasks(), 0);
}

#[test]
fn an_error_of_the_system_is_told_by_its_code_or_else_by_its_number() {
    assert_eq!(code_of(&io::Error::from(io::ErrorKind::StorageFull)), "ENOSPC");
    let told = code_of(&io::Error::from_raw_os_error(5));
    assert!(told.contains("os error 5"), "{told}");
}

// ---- a meeting goes on by itself ----

#[test]
fn a_meeting_goes_on_to_the_minutes_with_nobody_looking() {
    let host = FakeHost::new();
    clis(&host, |_, _| None);
    let call = |method: &'static str, params: Value| {
        let called =
            host.start(async move { Conversession::call(method.into(), params.to_string(), Call::default()).await });
        serde_json::from_str::<Value>(&called.take().unwrap().unwrap()).unwrap()
    };
    assert!(host.start(Conversession::run()).is_done());
    let id = call("start", params(&json!({})))["id"].clone();
    host.advance(Duration::from_secs(60));
    let m = call("get", json!({ "id": id }));
    assert_eq!(
        (&m["status"], &m["minutes"]),
        (&json!("finished"), &json!("## 合意点\n- 議事録まで進んだ"))
    );
    assert!(host.start(Conversession::stop()).is_done());
}

#[test]
fn the_searches_that_fail_are_told_as_failures() {
    let host = FakeHost::new();
    clis(&host, |kind, call| match kind {
        Kind::Opening if call.command == "claude" => Some(Does::Says(searching())),
        Kind::Research => Some(Does::Hangs),
        Kind::Discussing => Some(Does::Says(turn("まだ"))),
        _ => None,
    });
    let part = Part::new(&host);
    let id = part.start(&json!({ "maxTurns": 60 }));
    part.until(&id, is_finished);
    let after = host
        .children()
        .iter()
        .map(|c| c.stdin())
        .find(|p| p.contains("先ほど行った Web 検索の結果"));
    let after = after.unwrap();
    assert!(after.contains("検索できませんでした（時間切れ（60秒））"));
    assert!(!after.contains("見つかりませんでした"));
}

// ---- what runs is stopped ----

/// Starts a meeting whose commands of a kind hang, and waits until `count` of them do.
fn hanging(host: &FakeHost, hangs: Kind, over: &Value, count: usize) -> (Part, String) {
    clis(host, move |kind, _| match kind {
        _ if kind == hangs => Some(Does::Hangs),
        Kind::Opening if hangs == Kind::Research => Some(Does::Says(searching())),
        _ => None,
    });
    let part = Part::new(host);
    let id = part.start(over);
    part.until(&id, |_| {
        host.children().iter().filter(|c| c.is_running()).count() == count
    });
    (part, id)
}

#[test]
fn removing_a_meeting_ends_its_commands_and_its_file() {
    let codex = json!({ "minutesWriter": { "agent": "codex", "model": "", "modelLabel": "", "effort": "" } });
    for (hangs, over, count) in [
        (Kind::Rewrite, json!({}), 1),
        (Kind::Opening, json!({}), 2),
        (Kind::Research, json!({}), 2),
        (Kind::Router, json!({}), 1),
        (Kind::Minutes, json!({}), 1),
        (Kind::Minutes, codex, 1),
    ] {
        let host = FakeHost::new();
        let (part, id) = hanging(&host, hangs, &over, count);
        let ran = host.children().len();
        part.call("remove", &json!({ "id": id }));
        assert!(host.children().iter().all(|c| !c.is_running()), "{hangs:?}");
        part.advance(200);
        assert_eq!(host.children().len(), ran, "{hangs:?}: nothing more runs");
        assert_eq!(
            fs::read_dir(part.file(&id).parent().unwrap()).unwrap().count(),
            0,
            "{hangs:?}"
        );
        assert_eq!(host.pending_tasks(), 0, "{hangs:?}");
        assert!(host.logs().is_empty());
    }
}

#[test]
fn removing_a_meeting_leaves_the_commands_of_another() {
    let host = FakeHost::new();
    let (part, first) = hanging(&host, Kind::Research, &json!({}), 2);
    part.call("wrapUp", &json!({ "id": first }));
    // Its searches go on after it, for 60 s at most.
    part.until(&first, is_finished);
    let second = part.start(&json!({}));
    let running = || host.children().iter().filter(|c| c.is_running()).count();
    part.until(&second, |m| {
        m["participants"][0]["researching"] != Value::Null && m["participants"][1]["researching"] != Value::Null
    });
    assert_eq!(running(), 4);
    part.call("remove", &json!({ "id": first }));
    assert_eq!(running(), 2);
    part.call("remove", &json!({ "id": second }));
    assert_eq!(running(), 0);
}

#[test]
fn stopping_the_part_ends_its_commands_and_waits_for_those_that_take_long() {
    let host = FakeHost::new();
    host.on_spawn(|_, child| {
        child.trap_term();
        Ok(Box::pin(async move {
            child.killed().await;
            gasho_plugin::time::sleep(Duration::from_secs(2)).await;
            143
        }))
    });
    let part = Part::new(&host);
    let id = part.start(&json!({}));
    let models = part.engine.clone();
    host.start(async move { models.call("models", r#"{"wantAntigravity":true}"#).await });
    host.advance(Duration::from_secs(1));
    assert_eq!(host.children().iter().filter(|c| c.is_running()).count(), 3);
    let before = fs::read_to_string(part.file(&id)).unwrap();

    let engine = part.engine.clone();
    let stopped = host.start(async move { engine.stop().await });
    assert!(!stopped.is_done());
    host.advance(Duration::from_millis(4_100));
    assert!(stopped.is_done(), "gasho-daemon gives it 5 s");
    assert!(!host.children()[0].is_running());
    assert_eq!(
        fs::read_to_string(part.file(&id)).unwrap(),
        before,
        "no failure is recorded"
    );
}

#[test]
fn an_ai_that_fails_for_a_while_only_misses_its_turn() {
    let host = FakeHost::new();
    clis(&host, |kind, call| {
        (kind == Kind::Opening && call.command == "claude").then_some(Does::Fails("API Error: 529 Overloaded\n"))
    });
    let part = Part::new(&host);
    let id = part.start(&json!({ "topic": "認証の方式と、使用量の上限をどう決めるか" }));
    let done = part.until(&id, is_finished);
    assert_eq!(
        told(&done, "Opus "),
        ["Opus の発言を飛ばしました（API Error: 529 Overloaded）。"]
    );
    assert!(
        done["participants"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["status"] == "active")
    );
}
