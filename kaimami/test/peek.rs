// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A peek: what a copy of the session is asked, which peeks share a copy, which wait for their turn, and what stops one.

mod common;

use std::cell::Cell;
use std::fs;
use std::rc::Rc;

use common::*;
use gasho_plugin::PluginError;
use gasho_plugin::daemon::DaemonPlugin;
use gasho_plugin::time::{sleep, with_timeout};
use gasho_plugin_kaimami::Kaimami;
use serde::Deserialize;
use serde_json::{Value, json};

/// A peek of the TypeScript (test/fixtures/peeks.json).
#[derive(Deserialize)]
struct Recorded {
    name: String,
    agent: Option<String>,
    settings: Option<Value>,
    params: Option<Value>,
    says: Option<String>,
    asked: Asked,
    out: Value,
    kept: Option<String>,
}

#[derive(Deserialize)]
struct Asked {
    prompt: String,
    model: Option<String>,
}

#[test]
fn a_copy_is_asked_and_its_answer_given_as_the_typescript_did() {
    let recorded = include_str!("fixtures/peeks.json");
    let recorded: Vec<Recorded> = serde_json::from_str(recorded).unwrap();
    assert!(recorded.len() > 50);
    for r in recorded {
        std::thread::spawn(move || {
            let host = new_host();
            host.settings(r.settings.unwrap_or(json!({})));
            // Without an answer in time, a copy fails with the words of gasho-daemon, which are those of the TypeScript.
            let says = r
                .says
                .ok_or_else(|| PluginError::user(r.out["error"].as_str().unwrap()));
            host.on_ask_copy(move |_| {
                let says = says.clone();
                Ok(Box::pin(async move { says }))
            });
            let mut params = r.params.unwrap_or(json!({}));
            params["waiter"] = "w1".into();
            let agent = r.agent.map_or("claude", |a| &*a.leak());
            let out = host.run_until(call_of(agent, "s1".into(), "peek", params));
            let out = out.map_or_else(
                |e| json!({ "error": e.message() }),
                |v| json!({ "answer": v["answer"] }),
            );
            assert_eq!(out, r.out, "{}", r.name);

            let copies = host.copies();
            assert_eq!(copies.len(), 1, "{}", r.name);
            let to = &copies[0].call;
            assert_eq!(to.id, "s1");
            assert_eq!(to.prompt, r.asked.prompt, "{}", r.name);
            assert_eq!(to.options.model, r.asked.model, "{}", r.name);
            assert_eq!(to.options.effort, None);
            if let Some(why) = r.out["error"].as_str() {
                let seconds: u32 = why.split(' ').next().unwrap().parse().unwrap();
                assert_eq!(to.options.timeout_ms, Some(seconds * 1000), "{}", r.name);
            }
            let kept = host.run_until(call("s1", "history", json!({}))).unwrap();
            assert_eq!(kept["peeks"][0]["question"].as_str(), r.kept.as_deref(), "{}", r.name);
        })
        .join()
        .unwrap();
    }
}

#[test]
fn a_peek_asks_a_copy_once_and_runs_nothing_else() {
    let host = new_host();
    let at = gasho_plugin::time::now();
    let r = host.run_until(call("s1", "peek", json!({ "waiter": "w1", "question": "a 5" })));
    assert_eq!(
        r,
        Ok(json!({ "answer": "s1: a 5", "at": at })),
        "`at` is when the copy was made"
    );
    host.advance(secs(600));
    assert_eq!(host.copies().len(), 1);
    assert!(host.runs().is_empty() && host.children().is_empty() && host.github_calls().is_empty());
    assert_eq!(listed(""), ["answers"]);
    assert_eq!(host.pending_tasks(), 0);
}

#[test]
fn peeks_with_the_same_question_share_a_copy_and_another_question_has_its_own() {
    let host = new_host();
    let first = peek(&host, "s1", "w1", "a 10");
    host.advance(secs(4));
    let second = peek(&host, "s1", "w2", "  a 10 ");
    let other = peek(&host, "s1", "w3", "b 10");
    // The same question of another session is another.
    let elsewhere = peek(&host, "s2", "w4", "a 10");
    assert_eq!(asked(&host), ["a 10", "b 10", "a 10"]);
    host.advance(secs(6));
    assert_eq!((said(&first), said(&second)), ("s1: a 10".into(), "s1: a 10".into()));
    assert!(!other.is_done());
    host.advance(secs(4));
    assert_eq!((said(&other), said(&elsewhere)), ("s1: b 10".into(), "s2: a 10".into()));

    // Once it answered, the same question asks a new copy.
    let again = peek(&host, "s1", "w1", "a 10");
    assert_eq!(asked(&host).len(), 4);
    host.advance(secs(10));
    assert_eq!(said(&again), "s1: a 10");
}

#[test]
fn a_question_is_shared_by_the_setting_model_of_claude_code_and_by_the_model_of_the_others() {
    let host = new_host();
    let ask = |agent, waiter: &str, model: &str| {
        let params = json!({ "waiter": waiter, "question": "a 10", "model": model });
        start(&host, call_of(agent, agent.to_owned(), "peek", params))
    };
    let _claude = (ask("claude", "w1", "m-1"), ask("claude", "w2", "m-2"));
    assert_eq!(asked(&host).len(), 1);
    host.settings(json!({ "model": "haiku" }));
    let _haiku = ask("claude", "w3", "m-1");
    assert_eq!(asked(&host).len(), 2);
    let _codex = (
        ask("codex", "w4", "m-1"),
        ask("codex", "w5", "m-1"),
        ask("codex", "w6", "m-2"),
    );
    assert_eq!(asked(&host).len(), 4);
}

#[test]
fn at_most_two_copies_of_a_session_and_four_in_all_run_and_the_others_wait_and_are_told_of() {
    let host = new_host();
    assert_eq!(waiting(&host), json!([]));
    let mut peeks = vec![
        peek(&host, "s1", "w1", "a 10"),
        peek(&host, "s1", "w2", "b 40"),
        peek(&host, "s1", "w3", "c 40"),
    ];
    assert_eq!(asked(&host), ["a 10", "b 40"]);
    assert_eq!(waiting(&host), json!(["w3"]));
    peeks.push(peek(&host, "s2", "w4", "d 20"));
    peeks.push(peek(&host, "s2", "w5", "e 40"));
    peeks.push(peek(&host, "s2", "w6", "f 40"));
    // One more for a copy that waits, and a third session, which has none but for which there is no room.
    peeks.push(peek(&host, "s1", "w7", "c 40"));
    peeks.push(peek(&host, "s3", "w8", "g 40"));
    assert_eq!(asked(&host), ["a 10", "b 40", "d 20", "e 40"]);
    assert_eq!(waiting(&host), json!(["w3", "w7", "w6", "w8"]));

    // One of s1 ends: c of s1 is the first that may run.
    host.advance(secs(10));
    assert_eq!(asked(&host)[4..], ["c 40"]);
    assert_eq!(waiting(&host), json!(["w6", "w8"]));
    // One of s2 ends: f of s2, before g.
    host.advance(secs(10));
    assert_eq!(asked(&host)[5..], ["f 40"]);
    assert_eq!(waiting(&host), json!(["w8"]));
    host.advance(secs(100));
    assert_eq!(asked(&host)[6..], ["g 40"]);
    assert_eq!(waiting(&host), json!([]));
    let said: Vec<String> = peeks.iter().map(said).collect();
    let answers = [
        "s1: a 10", "s1: b 40", "s1: c 40", "s2: d 20", "s2: e 40", "s2: f 40", "s1: c 40", "s3: g 40",
    ];
    assert_eq!(said, answers);
}

#[test]
fn a_peek_that_has_no_room_lets_those_of_other_sessions_go_first() {
    let host = new_host();
    let _held = [peek(&host, "s1", "w1", "a 80"), peek(&host, "s1", "w2", "b 80")];
    let _waits = peek(&host, "s1", "w3", "c 1");
    let other = peek(&host, "s2", "w4", "d 1");
    host.advance(secs(1));
    assert_eq!(said(&other), "s2: d 1");
    assert_eq!(waiting(&host), json!(["w3"]));
}

#[test]
fn the_time_of_a_copy_starts_with_its_turn() {
    let host = new_host();
    host.settings(json!({ "timeoutSeconds": 30 }));
    let _held = [peek(&host, "s1", "w1", "a 25"), peek(&host, "s1", "w2", "b 25")];
    let waited = peek(&host, "s1", "w3", "c 25");
    let turn = gasho_plugin::time::now() + 25_000;
    host.advance(secs(50));
    assert_eq!(waited.take(), Some(Ok(json!({ "answer": "s1: c 25", "at": turn }))));
}

#[test]
fn a_shared_copy_is_let_go_of_only_once_nobody_waits_for_it() {
    let host = new_host();
    let first = peek(&host, "s1", "w1", "a 60");
    let second = peek(&host, "s1", "w2", "a 60");
    cancel(&host, "w1");
    host.run_tasks();
    assert_eq!(said(&first), STOPPED);
    assert!(!host.copies()[0].is_stopped() && !second.is_done());
    cancel(&host, "w2");
    host.run_tasks();
    assert_eq!(said(&second), STOPPED);
    assert!(host.copies()[0].is_stopped());
    assert_eq!(host.pending_tasks(), 0);
    // Nobody waits any more: nothing to stop.
    cancel(&host, "w2");
}

#[test]
fn a_peek_just_stopped_leaves_its_turn_and_its_question_to_the_next() {
    let host = new_host();
    let _held = peek(&host, "s1", "w1", "a 60");
    let _stopped = peek(&host, "s1", "w2", "b 60");
    let next = peek(&host, "s1", "w3", "c 10");
    cancel(&host, "w2");
    // Not the copy that stops, which would give no answer.
    let same = peek(&host, "s1", "w4", "b 5");
    host.advance(secs(10));
    assert_eq!(said(&next), "s1: c 10");
    host.advance(secs(5));
    assert_eq!(said(&same), "s1: b 5");
}

#[test]
fn a_peek_stopped_while_it_waits_for_its_turn_asks_nothing() {
    let host = new_host();
    let held = [peek(&host, "s1", "w1", "a 10"), peek(&host, "s1", "w2", "b 10")];
    let queued = peek(&host, "s1", "w3", "c 1");
    cancel(&host, "w3");
    host.run_tasks();
    assert_eq!(said(&queued), STOPPED);
    assert_eq!(waiting(&host), json!([]));
    host.advance(secs(60));
    assert_eq!(held.each_ref().map(said), ["s1: a 10", "s1: b 10"]);
    assert_eq!(asked(&host), ["a 10", "b 10"]);
}

#[test]
fn a_peek_stopped_before_its_copy_is_asked_asks_nothing_and_gives_its_turn_back() {
    let host = new_host();
    // As many as run at a time for a session: one that kept its turn would hold up the next.
    for waiter in ["w1", "w2"] {
        let params = json!({ "waiter": waiter, "question": waiter });
        // Not `peek`, which goes on to where the copy is asked.
        let stopped = host.start(call("s1", "peek", params));
        assert_eq!(waiting(&host), json!([]), "its turn is now");
        cancel(&host, waiter);
        host.run_tasks();
        assert_eq!(said(&stopped), STOPPED);
    }
    assert!(host.copies().is_empty());
    let next = peek(&host, "s1", "w3", "c 1");
    host.advance(secs(1));
    assert_eq!(said(&next), "s1: c 1");
}

#[test]
fn a_call_that_gasho_daemon_gives_up_lets_go_of_its_copy() {
    let host = new_host();
    let params = json!({ "waiter": "w1", "question": "a 60" });
    let gone = host.run_until(async { with_timeout(secs(5), call("s1", "peek", params)).await.is_err() });
    assert!(gone);
    host.run_tasks();
    assert!(host.copies()[0].is_stopped());
}

#[test]
fn a_peek_waits_as_long_as_the_method_may_take() {
    let host = new_host();
    host.settings(json!({ "timeoutSeconds": 110 }));
    let held = [peek(&host, "s1", "w1", "a 100"), peek(&host, "s1", "w2", "b 100")];
    let late = peek(&host, "s1", "w3", "c 100");
    host.advance(secs(100));
    assert_eq!(held.each_ref().map(said), ["s1: a 100", "s1: b 100"]);
    assert!(!late.is_done());
    host.advance(secs(20));
    assert_eq!(said(&late), STOPPED);
    host.run_tasks();
    assert!(host.copies()[2].is_stopped());
}

#[test]
fn a_copy_that_fails_or_takes_too_long_gives_its_turn_back() {
    let host = new_host();
    host.settings(json!({ "timeoutSeconds": 10 }));
    host.on_ask_copy(|call| match question_of(&call.prompt) {
        "refused" => Err(PluginError::user("このセッションは見つかりません。")),
        "failed" => Ok(Box::pin(async {
            sleep(secs(1)).await;
            Err(PluginError::user(
                "このマシンの Codex にログインしてから、もう一度覗いてください（codex login）。",
            ))
        })),
        "broken" => Ok(Box::pin(async {
            Err(PluginError::internal("could not read Codex's MCP servers"))
        })),
        "never" => Ok(Box::pin(std::future::pending())),
        _ => Ok(Box::pin(async { Ok("答え".into()) })),
    });
    let peeks =
        ["refused", "failed", "broken", "never", "never 2", "last"].map(|q| peek(&host, "s1", &q.replace(' ', "-"), q));
    host.advance(secs(30));
    let out = peeks.each_ref().map(said);
    assert_eq!(out[0], "このセッションは見つかりません。");
    assert_eq!(
        out[1],
        "このマシンの Codex にログインしてから、もう一度覗いてください（codex login）。"
    );
    assert_eq!(out[2], "internal: could not read Codex's MCP servers");
    assert_eq!(out[3], "10 秒のうちに答えが返らなかったので、止めました。");
    assert_eq!(out[5], "答え");
    assert_eq!(host.pending_tasks(), 0);
}

#[test]
fn a_session_whose_copy_cannot_be_asked_says_why_and_asks_nothing() {
    let host = new_host();
    let why = "このセッションのアカウントは、Claude Code にログインしていません。";
    let can = Rc::new(Cell::new(false));
    let now = can.clone();
    host.on_can_ask_copy(move |_| if now.get() { Ok(()) } else { Err(why.into()) });
    let params = json!({ "waiter": "w1", "account": "0f8fad5b-d9cb-469f-a165-70867728950e" });
    let ask = || host.run_until(call("s1", "peek", params.clone()));
    assert_eq!(ask(), Err(PluginError::user(why)));
    assert!(host.copies().is_empty());
    // It takes no place, and its waiter can be used again. A session of another account is peeked at too.
    can.set(true);
    assert!(ask().is_ok());

    let why = "このエージェントのセッションは覗けません。";
    let qwen = host.run_until(call_of("qwen", "s1".into(), "peek", json!({ "waiter": "w1" })));
    assert_eq!(qwen, Err(PluginError::user(why)));
    assert_eq!(host.copies().len(), 1);
}

#[test]
fn a_waiter_peeks_once_at_a_time() {
    let host = new_host();
    let first = peek(&host, "s1", "w1", "a 10");
    let second = peek(&host, "s1", "w1", "b 10");
    assert_eq!(said(&second), "この覗きは、もう動いています。");
    host.advance(secs(10));
    assert_eq!(said(&first), "s1: a 10");
}

#[test]
fn stopping_the_part_lets_go_of_every_copy_and_ends_run() {
    let host = new_host();
    fs::create_dir_all(data("peeks/fresh")).unwrap();
    let run = host.start(Kaimami::run());
    assert!(!run.is_done());
    let peeks = ["a 60", "b 60", "c 60"].map(|q| peek(&host, "s1", &q.replace(' ', "-"), q));
    host.run_until(Kaimami::stop());
    host.run_tasks();
    assert_eq!(peeks.each_ref().map(said), [STOPPED, STOPPED, STOPPED]);
    assert!(host.copies().iter().all(|c| c.is_stopped()));
    assert_eq!(run.take(), Some(Ok(())));
    assert_eq!(host.pending_tasks(), 0);
}

#[test]
fn what_the_daemon_js_before_left_of_its_peeks_is_removed() {
    let host = new_host();
    let left = |name: &str| {
        fs::create_dir_all(data(&format!("peeks/{name}/memory"))).unwrap();
        fs::write(data(&format!("peeks/{name}/peek.json")), "{\"agyConversation\":\"f9\"}").unwrap();
    };
    left("old");
    written_ago("peeks/old", secs(300));
    // Of a peek that the daemon.js before may still answer: it goes on for up to 130 s once this part runs.
    left("fresh");
    let run = host.start(Kaimami::run());
    assert_eq!(listed("peeks"), ["fresh"]);
    assert!(!run.is_done());
    // Peeks go on meanwhile.
    assert!(host.run_until(call("s1", "peek", json!({ "waiter": "w1" }))).is_ok());
    host.advance(secs(130));
    assert_eq!(listed("peeks"), ["fresh"]);
    host.advance(secs(60));
    assert_eq!(listed(""), ["answers"]);
    assert_eq!(run.take(), Some(Ok(())));

    // With nothing left, it does not wait.
    let run = host.start(Kaimami::run());
    assert!(run.is_done());
}

#[test]
fn a_method_that_is_not_there_is_no_answer() {
    let host = new_host();
    assert!(matches!(
        host.run_until(call("s1", "none", json!({}))),
        Err(PluginError::Internal(_))
    ));
}
