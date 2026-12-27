// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The answers that are kept, a file a session, as the daemon part in TypeScript wrote and read them.

mod common;

use std::fs;

use common::*;
use gasho_plugin::testing::FakeHost;
use gasho_plugin::view::Session;
use serde_json::json;

const DAY: u64 = 24 * 60 * 60;

/// Peeks, and gives what came of it.
fn answer(host: &FakeHost, id: &str, question: &str) -> String {
    peek(host, id, question).said()
}

/// The answers the panel shows of the session when it opens: the question, when, and the answer of each.
fn history(host: &FakeHost, session: Session) -> Vec<Vec<String>> {
    cards(&open(host, session))
}

/// The questions of these.
fn questions(host: &FakeHost, session: Session) -> Vec<String> {
    let question = |c: Vec<String>| c[0].strip_prefix("質問: ").unwrap_or_default().to_owned();
    history(host, session).into_iter().map(question).collect()
}

#[test]
fn each_peek_that_answered_is_kept_by_its_session_the_newest_first() {
    let host = new_host();
    let at = 1_798_081_200_000; // 2026-12-24 12:00:00 in Japan
    host.now(at);
    assert!(history(&host, session("s1")).is_empty());
    answer(&host, "s1", "");
    host.advance(secs(1));
    answer(&host, "s1", "なぜ");
    answer(&host, "s2", "別の");
    assert_eq!(
        history(&host, session("s1")),
        [
            ["質問: なぜ", "12:00:01 に覗いた", "s1: なぜ"],
            ["いまの様子", "12:00:00 に覗いた", "s1: "],
        ]
    );
    assert_eq!(questions(&host, session("s2")), ["別の"]);
    // The text is the one JSON.stringify gave, the oldest first.
    let file = fs::read_to_string(data("answers/s1.json")).unwrap();
    let first = format!(r#"{{"question":"","answer":"s1: ","at":{at}}}"#);
    let second = format!(r#"{{"question":"なぜ","answer":"s1: なぜ","at":{}}}"#, at + 1000);
    assert_eq!(file, format!(r#"{{"peeks":[{first},{second}]}}"#));
}

#[test]
fn a_shared_peek_is_kept_once_and_one_that_failed_or_was_stopped_is_not() {
    let host = new_host();
    host.settings(json!({ "timeoutSeconds": 10 }));
    let both = [peek(&host, "s1", "a 5"), peek(&host, "s1", "a 5")];
    both[0].stop(&host);
    host.advance(secs(5));
    assert_eq!(both[1].said(), "s1: a 5");
    let _late = peek(&host, "s1", "b 60");
    peek(&host, "s1", "c 5").stop(&host);
    host.advance(secs(60));
    assert_eq!(questions(&host, session("s1")), ["a 5"]);
}

#[test]
fn the_newest_fifty_peeks_of_a_session_are_kept() {
    let host = new_host();
    for n in 1..=52 {
        answer(&host, "s1", &format!("q{n}"));
        host.advance(secs(1));
    }
    let questions = questions(&host, session("s1"));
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
    assert!(history(&host, session("s1")).is_empty());

    written_ago("answers/s2.json", secs(31 * DAY));
    // Reading forgets nothing.
    assert_eq!(history(&host, session("s2")).len(), 1);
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
    let peeks = history(&host, session("s1"));
    assert_eq!(peeks[1][2], "切れた\u{fffd}…");
    assert_eq!(peeks[0][0], "質問: 後");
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
        assert!(history(&host, session(id)).is_empty());
        assert_eq!(fs::read_to_string(&file).unwrap(), text);

        answer(&host, id, "後");
        assert_eq!(questions(&host, session(id)), ["後"]);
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
    assert_eq!(answer(&host, "s1", "a"), "s1: a");
    // Neither read when the panel opened, nor written.
    assert_eq!(host.logs().len(), 2);
    assert_eq!(fs::read_to_string(data("answers")).unwrap(), "not a folder");
}

#[test]
fn an_answer_is_not_cut_in_the_middle_of_an_emoji() {
    let host = new_host();
    host.settings(json!({ "maxChars": 100 }));
    host.on_ask_copy(|_| Ok(Box::pin(async { Ok(format!("a{}", "😀".repeat(200))) })));
    let said = answer(&host, "s1", "");
    assert_eq!(said, format!("a{}…", "😀".repeat(149)));
}

#[test]
fn the_peeks_kept_under_the_ids_before_clear_are_the_session_s() {
    let host = new_host();
    let after = |ids: &[&str]| Session {
        previous_ids: ids.iter().map(|&id| id.to_owned()).collect(),
        ..session("s2")
    };
    fs::create_dir_all(data("answers")).unwrap();
    fs::write(
        data("x.json"),
        r#"{"peeks":[{"question":"外","answer":"外の答え","at":5}]}"#,
    )
    .unwrap();
    answer(&host, "s1", "前");
    host.advance(secs(1));
    answer(&host, "s2", "後");
    // Each once, and what is no id is not read.
    assert_eq!(
        questions(&host, after(&["s1", "s2", "s1", "../x", "", "none"])),
        ["後", "前"]
    );
    assert_eq!(questions(&host, session("s2")), ["後"]);

    // The newest fifty of them all.
    for n in 0..49 {
        host.advance(secs(1));
        answer(&host, "s2", &format!("q{n}"));
    }
    let all = questions(&host, after(&["s1"]));
    assert_eq!((all.len(), &*all[49]), (50, "後"));
}

#[test]
fn of_a_file_with_odd_peeks_those_that_can_be_read_show() {
    let host = new_host();
    fs::create_dir_all(data("answers")).unwrap();
    let odd = json!({ "more": 1, "peeks": [
        null, 1, "a", [], {},
        { "question": "残る", "answer": "残るの答え", "at": 3 },
        { "question": "", "answer": "at が無い" },
        { "question": "", "at": 2, "answer": 1 },
        { "answer": "", "at": 1 },
        { "question": "", "answer": "", "at": "1" },
        { "question": "余り", "answer": "余りの答え", "at": 2, "more": true },
    ] });
    for (id, text) in [
        ("some", odd.to_string()),
        ("empty", String::new()),
        ("null", "null".into()),
    ] {
        fs::write(data(&format!("answers/{id}.json")), text).unwrap();
    }
    assert_eq!(questions(&host, session("some")), ["残る", "余り"]);
    assert!(history(&host, session("empty")).is_empty() && history(&host, session("null")).is_empty());
    assert_eq!(fs::read_to_string(data("answers/some.json")).unwrap(), odd.to_string());
}
