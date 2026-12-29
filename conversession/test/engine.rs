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

use gasho_plugin::daemon::process::SpawnCall;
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
    assert!(after.contains("検索できませんでした（時間切れ（120秒））"));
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
        (Kind::Occasion, json!({}), 1),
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
    // Its searches go on after it, for 2 minutes at most.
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
    assert!(host.children().iter().all(|c| !c.is_running()));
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

#[test]
fn concurrent_model_reads_share_one_run() {
    let host = FakeHost::new();
    host.on_spawn(|call, child| {
        let is_codex = call.command == "codex";
        Ok(Box::pin(async move {
            gasho_plugin::time::sleep(Duration::from_secs(2)).await;
            if !is_codex {
                child.print("gemini-4-neon-high   Gemini 4 Neon (High)\n").await;
                return 0;
            }
            let _ = child.read_line().await;
            child.println(r#"{"id":1,"result":{}}"#).await;
            let _ = child.read_line().await;
            child
                .println(r#"{"id":2,"result":{"data":[{"model":"gpt-5.4","displayName":"GPT-5.4"}]}}"#)
                .await;
            0
        }))
    });
    let part = Part::new(&host);
    let calls: Vec<_> = (0..3)
        .map(|_| {
            let e = part.engine.clone();
            host.start(async move { e.call("models", r#"{"wantAntigravity":true}"#).await })
        })
        .collect();
    host.advance(Duration::from_secs(3));
    for c in calls {
        let v: Value = serde_json::from_str(&c.take().unwrap().unwrap()).unwrap();
        assert_eq!(v["codex"][0]["id"], "gpt-5.4");
        assert_eq!(v["antigravity"][0]["id"], "gemini-4-neon");
    }
    assert_eq!(host.spawns().len(), 2);
}

// ---- pauses, router races, searches, closing rejoins and active exclusivity ----

#[test]
fn pausing_or_wrapping_up_while_opening_questions_are_chosen_holds_before_the_opening_turns() {
    // Pause or hand-raise while the router rewrites opening questions: opening turns must not launch while paused.
    for method in ["pause", "handRaise"] {
        let host = FakeHost::new();
        clis(&host, |_, _| None);
        let part = Part::new(&host);
        let id = part.start(&json!({}));
        host.advance(Duration::from_millis(500));
        let paused = part.call(method, &json!({ "id": id, "raised": true, "source": "typing" }));
        assert_eq!(paused["paused"], true, "{method}");
        part.advance(10);
        assert_eq!(host.spawns().len(), 1, "{method}: only the opening rewrite ran");
        assert_eq!(part.get(&id)["aiTurnCount"], 0, "{method}");
        part.call("resume", &json!({ "id": id }));
        part.until(&id, is_finished);
    }

    // Wrap-up while the router rewrites opening questions: goes straight to closing without running opening turns.
    let host = FakeHost::new();
    clis(&host, |_, _| None);
    let part = Part::new(&host);
    let id = part.start(&json!({}));
    host.advance(Duration::from_millis(500));
    part.call("wrapUp", &json!({ "id": id }));
    let done = part.until(&id, is_finished);
    assert_eq!(done["aiTurnCount"], 0);
    assert_eq!(part.saved(&id)["closingDoneIds"].as_array().unwrap().len(), 2);
}

#[test]
fn a_message_or_search_that_arrives_while_the_router_chooses_picks_the_next_speaker_anew() {
    // Human calls GPT-5.4 by name while the router is in the middle of picking Opus with an old hint.
    let host = FakeHost::new();
    host.on_spawn(|call, child| {
        let call = call.clone();
        Ok(Box::pin(async move {
            let prompt = String::from_utf8(child.read_to_end().await).unwrap();
            let kind = fake::kind_of(&prompt);
            if kind == Kind::Router {
                gasho_plugin::time::sleep(Duration::from_secs(4)).await;
                let text = json!({ "next": "p1", "prompt": "古いヒント" }).to_string();
                child
                    .print(json!({ "type": "result", "result": text }).to_string())
                    .await;
                return 0;
            }
            let over = |k, _: &_| (k == Kind::Discussing).then(|| Does::Says(turn("応答")));
            fake::run(child, &call, &over).await
        }))
    });
    let part = Part::new(&host);
    let three = json!({
        "maxTurns": 6,
        "participants": [
            { "agent": "claude", "model": "opus", "modelLabel": "Opus", "effort": "medium" },
            { "agent": "claude", "model": "sonnet", "modelLabel": "Sonnet", "effort": "medium" },
            { "agent": "codex", "model": "gpt-5.4", "modelLabel": "GPT-5.4", "effort": "medium" },
        ],
    });
    let id = part.start(&three);
    part.until(&id, |m| m["status"] == "discussing");
    host.advance(Duration::from_secs(1));
    part.call("send", &json!({ "id": id, "text": "GPT-5.4 に聞きたい" }));
    part.until(&id, |m| m["entries"].as_array().unwrap().len() >= 5);
    let m = part.get(&id);
    assert_eq!(m["entries"][4]["participantId"], "p3");
    assert!(
        !host.children().iter().any(|c| c.stdin().contains("古いヒント")),
        "stale router hint must be discarded"
    );
}

#[test]
fn wrapping_up_skips_retrying_a_malformed_turn() {
    let host = FakeHost::new();
    host.on_spawn(|call, child| {
        let call = call.clone();
        Ok(Box::pin(async move {
            let prompt = String::from_utf8(child.read_to_end().await).unwrap();
            let kind = fake::kind_of(&prompt);
            if kind == Kind::Discussing {
                gasho_plugin::time::sleep(Duration::from_secs(3)).await;
                child
                    .print(json!({ "type": "result", "result": "JSON ではない応答" }).to_string())
                    .await;
                return 0;
            }
            fake::run(child, &call, &|_, _| None).await
        }))
    });
    let part = Part::new(&host);
    let id = part.start(&json!({ "maxTurns": 10 }));
    part.until(&id, |m| {
        m["status"] == "discussing" && m["speakingParticipantIds"] != json!([])
    });
    host.advance(Duration::from_secs(1));
    part.call("wrapUp", &json!({ "id": id }));
    part.until(&id, is_finished);
    assert!(
        !host
            .children()
            .iter()
            .any(|c| c.stdin().contains("前回の応答は指定の JSON 形式ではありませんでした")),
        "no retry once wrap-up was requested"
    );
}

#[test]
fn a_search_result_stays_for_the_next_turn_when_reporting_it_fails_once() {
    let host = FakeHost::new();
    let failed = Rc::new(Cell::new(false));
    let flag = failed.clone();
    clis(&host, move |kind, call| match kind {
        Kind::Opening if call.command == "claude" => Some(Does::Says(searching())),
        Kind::Research => Some(Does::Says(
            json!({ "found": true, "summary": "貴重な調査結果", "sources": ["https://a.example/"] }).to_string(),
        )),
        Kind::Discussing if call.command == "claude" && !flag.get() => {
            flag.set(true);
            Some(Does::Fails("API Error: 529 Overloaded\n"))
        }
        _ => None,
    });
    let part = Part::new(&host);
    let id = part.start(&json!({ "maxTurns": 8 }));
    let done = part.until(&id, is_finished);
    let reported = done["entries"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["participantId"] == "p1" && e["sources"] == json!(["https://a.example/"]));
    assert!(reported, "the search result is shared on the next turn: {done}");
}

#[test]
fn an_ai_brought_back_in_the_last_round_speaks_its_closing_turn() {
    let host = FakeHost::new();
    let allow_codex = Rc::new(Cell::new(false));
    let allow = allow_codex.clone();
    host.on_spawn(move |call, child| {
        let (call, allow) = (call.clone(), allow.clone());
        Ok(Box::pin(async move {
            let prompt = String::from_utf8(child.read_to_end().await).unwrap();
            let kind = fake::kind_of(&prompt);
            if call.command == "codex" && !allow.get() {
                child.eprint("Not logged in\n").await;
                return 1;
            }
            if kind == Kind::Closing {
                gasho_plugin::time::sleep(Duration::from_secs(3)).await;
            }
            fake::run(child, &call, &|_, _| None).await
        }))
    });
    let part = Part::new(&host);
    let three = json!({
        "maxTurns": 6,
        "participants": [
            { "agent": "claude", "model": "opus", "modelLabel": "Opus", "effort": "medium" },
            { "agent": "claude", "model": "sonnet", "modelLabel": "Sonnet", "effort": "medium" },
            { "agent": "codex", "model": "gpt-5.4", "modelLabel": "GPT-5.4", "effort": "medium" },
        ],
    });
    let id = part.start(&three);
    part.until(&id, |m| m["participants"][2]["status"] == "departed");
    part.call("wrapUp", &json!({ "id": id }));
    part.until(&id, |m| m["status"] == "closing");
    allow_codex.set(true);
    part.call("rejoin", &json!({ "id": id, "participantId": "p3" }));
    let done = part.until(&id, is_finished);
    let closing_speakers: Vec<&str> = done["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["stage"] == "closing")
        .filter_map(|e| e["participantId"].as_str())
        .collect();
    assert!(
        closing_speakers.contains(&"p3"),
        "rejoined p3 must speak in closing: {closing_speakers:?}"
    );
}

#[test]
fn only_one_unfinished_meeting_may_go_on_and_active_tracks_what_remains() {
    let host = FakeHost::new();
    let (id_a, before) = left_in_a_turn(&host);
    let mut second: Value = serde_json::from_str(&before).unwrap();
    second["id"] = json!(ID);
    second["updatedAt"] = json!(second["updatedAt"].as_i64().unwrap() - 1_000);
    second["status"] = json!("minutes");
    second["minutesError"] = json!("一時失敗");
    let dir = Path::new(&host.data_dir()).join("meetings");
    fs::write(dir.join(format!("{ID}.json")), second.to_string()).unwrap();

    clis(&host, |_, _| None);
    let part = Part::new(&host);
    assert_eq!(part.call("list", &json!({}))["activeMeetingId"], json!(id_a));
    // While id_a is the active unfinished meeting, advancing ID is refused.
    let err = part.try_call("retryMinutes", &json!({ "id": ID })).unwrap_err();
    assert!(err.contains("別の会議が進行中"), "{err}");

    // Once id_a is removed, ID is the remaining unfinished meeting and becomes activeMeetingId.
    part.call("remove", &json!({ "id": id_a }));
    assert_eq!(part.call("list", &json!({}))["activeMeetingId"], json!(ID));
    assert!(part.try_call("start", &params(&json!({}))).is_err());

    part.call("retryMinutes", &json!({ "id": ID }));
    part.until(ID, is_finished);
    assert_eq!(part.call("list", &json!({}))["activeMeetingId"], Value::Null);
}

#[test]
fn minutes_wrapped_in_a_markdown_fence_are_unwrapped() {
    let host = FakeHost::new();
    clis(&host, |kind, _| {
        (kind == Kind::Minutes).then(|| {
            Does::Says("```markdown\n## 合意点\n- 決定事項\n\n## ネクストアクション\n- 実行する\n```\n".into())
        })
    });
    let part = Part::new(&host);
    let id = part.start(&json!({}));
    let done = part.until(&id, is_finished);
    assert_eq!(
        done["minutes"],
        "## 合意点\n- 決定事項\n\n## ネクストアクション\n- 実行する"
    );
}

// ---- what kind of talk it is ----

/// What the router reads of the topic, with something to search for each of `searches`.
fn occasion(searches: &[Option<&str>]) -> Does {
    let starts = searches.iter().map(|s| json!({ "start": "きっかけ", "search": s }));
    Does::Says(json!({ "occasion": "案を出し合う場。", "starts": starts.collect::<Vec<_>>() }).to_string())
}

/// What the commands of a kind were asked.
fn asked(host: &FakeHost, kind: Kind) -> Vec<String> {
    let prompts = host.children().into_iter().map(|c| c.stdin());
    prompts.filter(|p| fake::kind_of(p) == kind).collect()
}

fn router_says(next: &str) -> Does {
    Does::Says(json!({ "next": next, "prompt": null }).to_string())
}

#[test]
fn what_kind_of_talk_it_is_is_told_to_all_who_speak_and_who_write() {
    let host = FakeHost::new();
    clis(&host, |kind, _| {
        (kind == Kind::Occasion).then(|| occasion(&[None, None]))
    });
    let part = Part::new(&host);
    let id = part.start(&json!({}));
    part.until(&id, is_finished);
    for kind in [
        Kind::Opening,
        Kind::Router,
        Kind::Discussing,
        Kind::Closing,
        Kind::Minutes,
    ] {
        let prompts = asked(&host, kind);
        assert!(!prompts.is_empty(), "{kind:?}");
        assert!(
            prompts.iter().all(|p| p.contains("どんな場か：案を出し合う場。")),
            "{kind:?}"
        );
    }
    assert!(asked(&host, Kind::Research).is_empty());
}

#[test]
fn some_search_from_the_start_and_say_what_they_found_in_their_next_turn() {
    let host = FakeHost::new();
    clis(&host, |kind, _| match kind {
        Kind::Occasion => Some(occasion(&[Some("事例"), Some("価格"), Some("仕様")])),
        Kind::Research => Some(Does::Says(
            json!({ "found": true, "summary": "3 社が使う", "sources": [] }).to_string(),
        )),
        _ => None,
    });
    let part = Part::new(&host);
    let sonnet = json!({ "agent": "claude", "model": "sonnet", "modelLabel": "Sonnet", "effort": "low" });
    let id = part.start(&json!({ "maxTurns": 9, "participants": [sonnet, sonnet, sonnet] }));
    part.until(&id, is_finished);
    assert_eq!(asked(&host, Kind::Research).len(), 2, "one is left to talk with");
    let first = asked(&host, Kind::Opening);
    let searching = first.iter().filter(|p| p.contains("を Web で調べているところです"));
    assert_eq!((first.len(), searching.count()), (3, 2));
    let told = asked(&host, Kind::Discussing);
    assert_eq!(
        told.iter().filter(|p| p.contains("分かったこと：3 社が使う")).count(),
        2
    );
}

#[test]
fn a_meeting_searches_15_times() {
    let host = FakeHost::new();
    clis(&host, |kind, _| match kind {
        Kind::Opening | Kind::Discussing => Some(Does::Says(searching())),
        _ => None,
    });
    let part = Part::new(&host);
    let id = part.start(&json!({ "maxTurns": 100, "durationMinutes": 180 }));
    let done = part.until(&id, is_finished);
    assert_eq!(asked(&host, Kind::Research).len(), 15);
    assert_eq!(done["researchCount"], 15);
    let last = asked(&host, Kind::Discussing);
    assert!(last.last().unwrap().contains("今は新しく Web を検索できません"));
}

#[test]
fn the_only_one_not_searching_does_not_talk_to_itself_but_answers_the_person() {
    let host = FakeHost::new();
    clis(&host, |kind, call| match kind {
        Kind::Opening if call.command == "claude" => Some(Does::Says(searching())),
        Kind::Research => Some(Does::Hangs),
        _ => None,
    });
    let part = Part::new(&host);
    let id = part.start(&json!({ "maxTurns": 20 }));
    part.advance(60);
    let turns = || part.get(&id)["participants"][1]["turnCount"].clone();
    assert_eq!(turns(), 2);
    part.call("send", &json!({ "id": id, "text": "どう？" }));
    part.advance(5);
    assert_eq!(turns(), 3);
}

// ---- the person's part ----

/// A meeting whose router waits for the person whenever it may, and whose AIs ask something in each turn.
fn asking(over: &Value) -> (FakeHost, Part, String) {
    let host = FakeHost::new();
    clis(&host, |kind, _| match kind {
        Kind::Router => Some(router_says("human")),
        Kind::Opening | Kind::Discussing => Some(Does::Says(turn("いつからですか？"))),
        _ => None,
    });
    let part = Part::new(&host);
    let id = part.start(over);
    (host, part, id)
}

fn waits(m: &Value) -> usize {
    told(m, "返事を待っています").len()
}

#[test]
fn it_waits_for_the_person_with_its_clock_stopped_and_goes_on_once_they_speak() {
    let (host, part, id) = asking(&json!({ "maxTurns": 6 }));
    let m = part.until(&id, |m| waits(m) == 1);
    assert_eq!((&m["runningSince"], &m["paused"]), (&Value::Null, &json!(false)));
    let ran = host.spawns().len();
    part.advance(100);
    assert_eq!(host.spawns().len(), ran);
    assert_eq!(part.get(&id)["elapsedMs"], m["elapsedMs"]);

    part.call("send", &json!({ "id": id, "text": "先月から" }));
    part.advance(1);
    let m = part.get(&id);
    assert!(m["runningSince"].is_i64());
    assert!(host.spawns().len() > ran);
    assert!(told(&m, "返事が無かったので").is_empty());
    // Asked again, it waits again; longer, for they are there.
    part.until(&id, |m| waits(m) == 2);
    part.advance(500);
    assert!(told(&part.get(&id), "返事が無かったので").is_empty());
    part.advance(120);
    assert_eq!(told(&part.get(&id), "返事が無かったので").len(), 1);
}

#[test]
fn with_nobody_there_it_waits_once_and_comes_to_its_end() {
    let (_host, part, id) = asking(&json!({ "maxTurns": 12 }));
    part.until(&id, |m| waits(m) == 1);
    part.advance(119);
    assert!(told(&part.get(&id), "返事が無かったので").is_empty());
    part.advance(2);
    assert_eq!(told(&part.get(&id), "返事が無かったので").len(), 1);
    let done = part.until(&id, is_finished);
    assert_eq!((waits(&done), &done["aiTurnCount"]), (1, &json!(12)));
}

#[test]
fn it_does_not_wait_when_nobody_asked_or_while_it_is_paused_or_wrapped_up() {
    let host = FakeHost::new();
    clis(&host, |kind, _| (kind == Kind::Router).then(|| router_says("human")));
    let part = Part::new(&host);
    let id = part.start(&json!({}));
    assert_eq!(waits(&part.until(&id, is_finished)), 0);

    let (_host, part, id) = asking(&json!({}));
    part.until(&id, |m| waits(m) == 1);
    part.call("pause", &json!({ "id": id }));
    part.advance(300);
    let m = part.get(&id);
    assert_eq!(m["paused"], true);
    assert!(told(&m, "返事が無かったので").is_empty());
    part.call("resume", &json!({ "id": id }));
    part.until(&id, is_finished);

    let (_host, part, id) = asking(&json!({}));
    part.until(&id, |m| waits(m) == 1);
    part.call("wrapUp", &json!({ "id": id }));
    part.advance(1);
    assert_eq!(part.get(&id)["status"], "closing");
}

// ---- a talk for ideas ----

/// Commands of a talk that the router reads to be for ideas, or not; the others do what `over` says.
fn for_ideas(host: &FakeHost, is_for_ideas: bool, over: impl Fn(Kind) -> Option<Does> + 'static) {
    clis(host, move |kind, _| match kind {
        Kind::Occasion => {
            let starts = [json!({ "start": "A" }), json!({ "start": "B" })];
            Some(Does::Says(
                json!({ "occasion": "話す場。", "ideas": is_for_ideas, "starts": starts }).to_string(),
            ))
        }
        Kind::MoreIdeas => Some(over(kind).unwrap_or_else(|| Does::Says(turn("まるで別の案")))),
        _ => over(kind),
    });
}

/// What was said, and by whom, from the end of the discussion on.
fn said_at_the_end(m: &Value) -> Vec<(&str, &str)> {
    let entries = m["entries"].as_array().unwrap();
    let end = entries
        .iter()
        .position(|e| e["text"].as_str().is_some_and(|t| t.contains("ラスト1周に入ります")));
    let said = entries[end.unwrap()..].iter().filter(|e| e["kind"] == "ai");
    said.map(|e| (e["participantId"].as_str().unwrap(), e["speech"].as_str().unwrap()))
        .collect()
}

const APART: &str = "狙い・相手・やり方のどれかが大きく違うものを選ぶ";
const TAKES_UP: &str = "まず直前までの話を受ける";
const NOT_NARROWED: &str = "案を絞らせたり、1 つに決めさせたり、手順や試し方を詰めさせたりはしない";

#[test]
fn in_a_talk_for_ideas_they_are_told_to_keep_them_apart_and_one_looks_for_more_before_the_last_round() {
    let host = FakeHost::new();
    for_ideas(&host, true, |_| None);
    let part = Part::new(&host);
    let id = part.start(&json!({}));
    let done = part.until(&id, is_finished);
    let told = asked(&host, Kind::Discussing);
    assert!(!told.is_empty());
    assert!(told.iter().all(|p| p.contains(APART) && !p.contains(TAKES_UP)));
    let chosen = asked(&host, Kind::Router);
    assert!(!chosen.is_empty());
    assert!(
        chosen
            .iter()
            .all(|p| p.contains(NOT_NARROWED) && !p.contains("そろそろ決めるなら？"))
    );
    // The Claude of the two, whoever spoke least.
    assert_eq!(asked(&host, Kind::MoreIdeas).len(), 1);
    let said = said_at_the_end(&done);
    assert_eq!((said.len(), said[0]), (3, ("p1", "まるで別の案")));
    assert_eq!(asked(&host, Kind::Closing).len(), 2);
}

#[test]
fn in_another_talk_they_are_told_as_ever_and_nobody_looks_for_more_ideas() {
    let host = FakeHost::new();
    for_ideas(&host, false, |_| None);
    let part = Part::new(&host);
    let id = part.start(&json!({}));
    let done = part.until(&id, is_finished);
    let told = asked(&host, Kind::Discussing);
    assert!(!told.is_empty());
    assert!(told.iter().all(|p| !p.contains(APART) && p.contains(TAKES_UP)));
    assert!(asked(&host, Kind::Router).iter().all(|p| !p.contains(NOT_NARROWED)));
    assert!(asked(&host, Kind::MoreIdeas).is_empty());
    assert_eq!(said_at_the_end(&done).len(), 2);
    let kept = fs::read_to_string(part.file(&id)).unwrap();
    assert!(!kept.contains("Ideas"), "its file is as before");
}

#[test]
fn with_no_claude_another_looks_for_more_ideas() {
    let host = FakeHost::new();
    for_ideas(&host, true, |_| None);
    let part = Part::new(&host);
    let gpt = json!({ "agent": "codex", "model": "gpt-5.4", "modelLabel": "GPT-5.4", "effort": "low" });
    let id = part.start(&json!({ "participants": [gpt, gpt] }));
    let done = part.until(&id, is_finished);
    assert_eq!(asked(&host, Kind::MoreIdeas).len(), 1);
    assert_eq!(said_at_the_end(&done).len(), 3);
}

#[test]
fn a_talk_for_ideas_comes_to_its_minutes_when_looking_for_more_fails() {
    let host = FakeHost::new();
    for_ideas(&host, true, |kind| {
        (kind == Kind::MoreIdeas).then_some(Does::Fails("500 Internal Server Error"))
    });
    let part = Part::new(&host);
    let id = part.start(&json!({}));
    let done = part.until(&id, is_finished);
    assert_eq!(asked(&host, Kind::MoreIdeas).len(), 1);
    assert_eq!(said_at_the_end(&done), [("p2", "発言"), ("p1", "発言")]);
}

#[test]
fn one_looks_for_more_ideas_once_though_the_part_was_restarted_meanwhile() {
    let host = FakeHost::new();
    for_ideas(&host, true, |kind| (kind == Kind::MoreIdeas).then_some(Does::Hangs));
    let part = Part::new(&host);
    let id = part.start(&json!({}));
    part.until(&id, |m| {
        m["status"] == "closing" && m["speakingParticipantIds"] != json!([])
    });
    part.host.start({
        let engine = part.engine.clone();
        async move { engine.stop().await }
    });
    for_ideas(&host, true, |_| None);
    let part = Part::new(&host);
    part.call("resume", &json!({ "id": id }));
    let done = part.until(&id, is_finished);
    let said = said_at_the_end(&done);
    assert_eq!((said.len(), said[0]), (3, ("p1", "まるで別の案")));
}

// ---- its end ----

#[test]
fn it_ends_before_its_time_when_all_was_said_but_not_before_each_spoke_a_few_times() {
    let host = FakeHost::new();
    clis(&host, |kind, _| (kind == Kind::Router).then(|| router_says("end")));
    let part = Part::new(&host);
    let id = part.start(&json!({ "maxTurns": 80 }));
    let done = part.until(&id, is_finished);
    assert_eq!(told(&done, "話が出尽くしたため、ラスト1周に入ります。").len(), 1);
    assert_eq!(done["aiTurnCount"], 6);
}

// ---- the code of a repository ----

const SHOP: &str = "/home/u/shop";

/// A host with a repository that Gasho has, whose commands do what `over` says.
fn with_shop(over: impl Fn(Kind, &SpawnCall) -> Option<Does> + 'static) -> (FakeHost, Part) {
    let host = FakeHost::new();
    host.folders(&[SHOP, "/home/u/notes"])
        .repository(SHOP)
        .repository("/home/u/other")
        .repository_folder("/home/u/notes");
    clis(&host, over);
    let part = Part::new(&host);
    (host, part)
}

/// What an AI says that wants to know something of the code.
fn looking() -> Does {
    let turn = json!({ "speech": "見てみます", "monologue": null, "research": "決済の事例", "code": "カゴの上限" });
    Does::Says(turn.to_string())
}

/// The commands of a kind, as they were started.
fn started(host: &FakeHost, kind: Kind) -> Vec<SpawnCall> {
    let all = host.children().into_iter().zip(host.spawns());
    let those = all.filter(|(child, _)| fake::kind_of(&child.stdin()) == kind);
    those.map(|(_, call)| call).collect()
}

#[test]
fn only_a_git_repository_that_gasho_has_can_be_talked_about() {
    let (host, part) = with_shop(|_, _| None);
    let given = part.call("repositories", &json!({}));
    assert_eq!(given, json!({ "repositories": [{ "path": SHOP, "name": "shop" }] }));
    for not_one in [
        json!("/home/u/other"),
        json!("/home/u/notes"),
        json!("/home/u/shop/src"),
        json!(""),
        json!(5),
    ] {
        let refused = part.try_call("start", &params(&json!({ "repository": not_one })));
        assert!(
            refused.unwrap_err().starts_with("このリポジトリは選べません。"),
            "{not_one}"
        );
    }
    assert_eq!(part.call("list", &json!({}))["meetings"], json!([]));
    assert!(host.spawns().is_empty());

    let id = part.start(&json!({ "repository": SHOP }));
    assert_eq!(part.get(&id)["repository"], SHOP);
    assert_eq!(part.call("list", &json!({}))["meetings"][0]["repository"], SHOP);
}

#[test]
fn a_meeting_with_no_repository_reads_no_code_and_keeps_nothing_of_it() {
    let (host, part) = with_shop(|kind, _| matches!(kind, Kind::Opening | Kind::Discussing).then(looking));
    let id = part.start(&json!({}));
    let done = part.until(&id, is_finished);
    assert!(started(&host, Kind::CodeNotes).is_empty() && started(&host, Kind::Code).is_empty());
    assert!(!asked(&host, Kind::Research).is_empty());
    for (told, meeting) in [("get", done), ("the file", part.saved(&id))] {
        for key in ["repository", "codeNotes", "codeLookupCount"] {
            assert!(meeting.get(key).is_none(), "{key} in {told}");
        }
    }
}

#[test]
fn what_was_read_of_the_code_before_the_talk_is_given_to_all_who_speak() {
    let (host, part) = with_shop(|_, _| None);
    let id = part.start(&json!({ "repository": SHOP }));
    part.until(&id, is_finished);
    assert_eq!(started(&host, Kind::CodeNotes).len(), 1);
    for kind in [
        Kind::Occasion,
        Kind::Opening,
        Kind::Discussing,
        Kind::Closing,
        Kind::Minutes,
    ] {
        let prompts = asked(&host, kind);
        assert!(!prompts.is_empty(), "{kind:?}");
        assert!(
            prompts.iter().all(|p| p.contains(">\n- リポジトリ：お店\n")),
            "{kind:?}"
        );
    }
}

#[test]
fn an_ai_has_the_code_looked_into_while_the_others_talk_and_tells_of_it_next() {
    let has_asked = Rc::new(Cell::new(false));
    let asks = has_asked.clone();
    // The one of Codex asks, once.
    let (host, part) = with_shop(move |kind, call| {
        let is_first = kind == Kind::Opening && call.command == "codex" && !asks.replace(true);
        is_first.then(looking)
    });
    let id = part.start(&json!({ "repository": SHOP, "maxTurns": 8 }));
    let m = part.until(&id, |m| m["participants"][1]["researching"] != Value::Null);
    let looking = &m["participants"][1]["researching"];
    assert_eq!(
        (&looking["query"], &looking["inCode"]),
        (&json!("カゴの上限"), &json!(true))
    );
    part.until(&id, is_finished);

    let readers = started(&host, Kind::Code);
    assert_eq!(readers.len(), 1);
    assert_eq!(
        readers[0].command, "claude",
        "Codex reads outside of the repository too"
    );
    assert!(asked(&host, Kind::Research).is_empty(), "one thing at a time");
    let told = asked(&host, Kind::Discussing);
    let telling = "結果：上限は 5（cart.rs:42）";
    let first = told.iter().position(|p| p.contains(telling)).unwrap();
    assert!(told[first].contains("「GPT-5.4」です"));
    assert_eq!(told.iter().filter(|p| p.contains(telling)).count(), 1);
    // The others know it once it was told of.
    let noted = |p: &String| p.contains("話の途中で調べたこと：カゴの上限\n上限は 5（cart.rs:42）");
    assert!(!told[..=first].iter().any(noted) && told[first + 1..].iter().all(noted));
}

#[test]
fn the_code_is_read_in_the_repository_only_and_the_web_search_is_told_nothing_of_it() {
    let (host, part) = with_shop(|kind, call| match (kind, call.command.as_str()) {
        (Kind::Opening, "claude") => Some(looking()),
        (Kind::Opening, _) => Some(Does::Says(searching())),
        _ => None,
    });
    let id = part.start(&json!({ "repository": SHOP, "maxTurns": 8 }));
    part.until(&id, is_finished);
    for call in [Kind::CodeNotes, Kind::Code]
        .into_iter()
        .flat_map(|k| started(&host, k))
    {
        assert_eq!(call.options.cwd.as_deref(), Some(SHOP));
        let after = |name: &str| call.args.iter().skip_while(|a| *a != name).nth(1).cloned();
        assert_eq!(after("--tools").as_deref(), Some("Read,Grep,Glob"));
        assert_eq!(after("--allowedTools"), None, "with it they read anywhere");
        assert_eq!(after("--setting-sources").as_deref(), Some(""));
        let settings: Value = serde_json::from_str(&after("--settings").unwrap()).unwrap();
        let denied = settings["permissions"]["deny"].as_array().unwrap();
        for secret in ["Read(**/.env)", "Read(**/.env.*)", "Read(**/*.pem)", "Read(**/.git/**)"] {
            assert!(denied.contains(&json!(secret)), "{secret}");
        }
    }
    let searches = started(&host, Kind::Research);
    assert_eq!(searches.len(), 1);
    assert_ne!(searches[0].options.cwd.as_deref(), Some(SHOP));
    assert!(!asked(&host, Kind::Research)[0].contains("お店"));
}

#[test]
fn a_meeting_goes_on_to_the_minutes_when_the_code_cannot_be_read() {
    // Not there: it is not tried again. Every other AI goes on.
    let (host, part) = with_shop(|kind, _| match kind {
        Kind::CodeNotes => Some(Does::Fails("Something broke")),
        Kind::Opening | Kind::Discussing => Some(looking()),
        _ => None,
    });
    let id = part.start(&json!({ "repository": SHOP }));
    let done = part.until(&id, is_finished);
    let why = "コードを読めませんでした（Something broke）。このあとは、コードを調べずに話します。";
    assert_eq!(told(&done, "読めませんでした"), [why]);
    assert!(started(&host, Kind::Code).is_empty());
    assert_eq!(done["minutes"], "## 合意点\n- 議事録まで進んだ");

    // Too slow: one that asks for less may go well.
    let (host, part) = with_shop(|kind, _| match kind {
        Kind::CodeNotes | Kind::Code => Some(Does::Hangs),
        Kind::Opening => Some(looking()),
        _ => None,
    });
    let id = part.start(&json!({ "repository": SHOP, "maxTurns": 60 }));
    part.advance(300);
    let done = part.until(&id, is_finished);
    let slow = [
        "コードを読めませんでした（時間切れ（240秒））。",
        "コードを読めませんでした（時間切れ（120秒））。",
    ];
    assert_eq!(told(&done, "読めませんでした"), [slow[0], slow[1], slow[1]]);
    let turns = asked(&host, Kind::Discussing);
    assert!(
        turns
            .iter()
            .any(|p| p.contains("調べられませんでした（時間切れ（120秒））"))
    );
}

#[test]
fn a_meeting_looks_into_the_code_15_times_beside_its_searches() {
    let (host, part) = with_shop(|kind, _| matches!(kind, Kind::Opening | Kind::Discussing).then(looking));
    let id = part.start(&json!({ "repository": SHOP, "maxTurns": 150, "durationMinutes": 180 }));
    part.until(&id, is_finished);
    assert_eq!(asked(&host, Kind::Code).len(), 15);
    // The search it asked for each time has its turn once the code has none left.
    assert_eq!(asked(&host, Kind::Research).len(), 15);
    let last = asked(&host, Kind::Discussing);
    assert!(last.last().unwrap().contains("今は新しくコードを調べられません"));
}
