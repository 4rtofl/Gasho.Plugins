// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The answers that are kept, a file a session, as the daemon part in TypeScript wrote and read them.

mod common;

use std::fs;

use common::*;
use gasho_plugin::testing::FakeHost;
use serde_json::{Value, json};

const DAY: u64 = 24 * 60 * 60;

fn answer(host: &FakeHost, id: &str, question: &str) -> Value {
    let params = json!({ "waiter": "w", "question": question });
    host.run_until(call(id, "peek", params)).unwrap()
}

fn history(host: &FakeHost, id: &str, params: Value) -> Vec<Value> {
    let out = host.run_until(call(id, "history", params)).unwrap();
    out["peeks"].as_array().unwrap().clone()
}

fn questions(host: &FakeHost, id: &str, params: Value) -> Vec<String> {
    let peeks = history(host, id, params);
    peeks
        .iter()
        .map(|p| p["question"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn each_peek_that_answered_is_kept_by_its_session_the_newest_first() {
    let host = new_host();
    assert_eq!(history(&host, "s1", json!({})), Vec::<Value>::new());
    let first = answer(&host, "s1", "");
    host.advance(secs(1));
    let second = answer(&host, "s1", "なぜ");
    answer(&host, "s2", "別の");
    let kept = [
        json!({ "question": "なぜ", "answer": "s1: なぜ", "at": second["at"] }),
        json!({ "question": "", "answer": "s1: ", "at": first["at"] }),
    ];
    assert_eq!(history(&host, "s1", json!({})), kept);
    assert_eq!(questions(&host, "s2", json!({})), ["別の"]);
    // The text is the one JSON.stringify gave, the oldest first.
    let [second, first] = kept.map(|p| (p["question"].clone(), p["answer"].clone(), p["at"].clone()));
    let text = |(q, a, at): (Value, Value, Value)| format!(r#"{{"question":{q},"answer":{a},"at":{at}}}"#);
    let file = fs::read_to_string(data("answers/s1.json")).unwrap();
    assert_eq!(file, format!(r#"{{"peeks":[{},{}]}}"#, text(first), text(second)));
    assert_eq!(listed("answers"), ["s1.json", "s2.json"]);
}

#[test]
fn a_shared_peek_is_kept_once_and_one_that_failed_or_was_stopped_is_not() {
    let host = new_host();
    host.settings(json!({ "timeoutSeconds": 10 }));
    let both = [peek(&host, "s1", "w1", "a 5"), peek(&host, "s1", "w2", "a 5")];
    cancel(&host, "w1");
    host.advance(secs(5));
    assert_eq!(both.each_ref().map(said), [STOPPED, "s1: a 5"]);
    let _late = peek(&host, "s1", "w3", "b 60");
    let _stopped = peek(&host, "s1", "w4", "c 5");
    cancel(&host, "w4");
    host.advance(secs(60));
    assert_eq!(questions(&host, "s1", json!({})), ["a 5"]);
}

#[test]
fn the_newest_fifty_peeks_of_a_session_are_kept() {
    let host = new_host();
    for n in 1..=52 {
        answer(&host, "s1", &format!("q{n}"));
        host.advance(secs(1));
    }
    let questions = questions(&host, "s1", json!({}));
    assert_eq!(questions.len(), 50);
    assert_eq!((&*questions[0], &*questions[49]), ("q52", "q3"));
}

#[test]
fn a_session_not_peeked_at_for_thirty_days_is_forgotten_at_the_start_and_when_a_peek_is_kept() {
    use gasho_plugin::daemon::DaemonPlugin;
    let host = new_host();
    answer(&host, "s1", "a");
    answer(&host, "s2", "a");
    written_ago("answers/s1.json", secs(30 * DAY + 60));
    written_ago("answers/s2.json", secs(30 * DAY - 60));
    host.run_until(gasho_plugin_kaimami::Kaimami::run()).unwrap();
    assert_eq!(listed("answers"), ["s2.json"]);
    assert!(history(&host, "s1", json!({})).is_empty());

    written_ago("answers/s2.json", secs(31 * DAY));
    // Reading forgets nothing.
    assert_eq!(history(&host, "s2", json!({})).len(), 1);
    answer(&host, "s1", "b");
    assert_eq!(listed("answers"), ["s1.json"]);
}

#[test]
fn what_1_2_0_kept_goes_on_with_half_of_an_emoji_it_cut() {
    let host = new_host();
    fs::create_dir_all(data("answers")).unwrap();
    let before = r#"{"peeks":[{"question":"前","answer":"切れた\ud83d…","at":1798081200000}]}"#;
    fs::write(data("answers/s1.json"), before).unwrap();
    answer(&host, "s1", "後");
    let peeks = history(&host, "s1", json!({}));
    assert_eq!(peeks[1]["answer"], "切れた\u{fffd}…");
    assert_eq!(peeks[1]["at"].as_i64(), Some(1_798_081_200_000));
    assert_eq!(peeks[0]["question"], "後");
}

#[test]
fn a_file_that_cannot_be_read_is_set_aside_and_never_written_over() {
    let host = new_host();
    fs::create_dir_all(data("answers")).unwrap();
    for (id, text) in [
        ("cut", "{\"peeks\":[{\"question\":\"\",\"answ"),
        ("list", "[]"),
        ("other", "{\"peeks\":{}}"),
    ] {
        let file = data(&format!("answers/{id}.json"));
        fs::write(&file, text).unwrap();
        // Only read: it stays where it is.
        assert!(history(&host, id, json!({})).is_empty());
        assert_eq!(fs::read_to_string(&file).unwrap(), text);

        answer(&host, id, "後");
        assert_eq!(questions(&host, id, json!({})), ["後"]);
        let aside = listed("answers")
            .into_iter()
            .find(|n| n.starts_with(&format!("{id}.json.broken-")));
        assert_eq!(
            fs::read_to_string(data(&format!("answers/{}", aside.unwrap()))).unwrap(),
            text
        );
    }
    assert_eq!(host.logs().len(), 3);
}

#[test]
fn a_peek_that_cannot_be_kept_is_answered_all_the_same() {
    let host = new_host();
    fs::create_dir_all(data("")).unwrap();
    fs::write(data("answers"), "not a folder").unwrap();
    assert_eq!(answer(&host, "s1", "a")["answer"], "s1: a");
    assert_eq!(host.logs().len(), 1);
    assert_eq!(fs::read_to_string(data("answers")).unwrap(), "not a folder");
}

#[test]
fn an_answer_is_not_cut_in_the_middle_of_an_emoji() {
    let host = new_host();
    host.settings(json!({ "maxChars": 100 }));
    host.on_ask_copy(|_| Ok(Box::pin(async { Ok(format!("a{}", "😀".repeat(200))) })));
    let said = answer(&host, "s1", "");
    assert_eq!(said["answer"], format!("a{}…", "😀".repeat(149)));
}

#[test]
fn the_peeks_kept_under_the_ids_before_clear_are_the_session_s() {
    let host = new_host();
    answer(&host, "s1", "前");
    host.advance(secs(1));
    answer(&host, "s2", "後");
    assert_eq!(
        questions(&host, "s2", json!({ "previousSessionIds": ["s1"] })),
        ["後", "前"]
    );
    assert_eq!(questions(&host, "s2", json!({})), ["後"]);
}
