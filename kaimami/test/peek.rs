// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A peek: what a copy of the session is asked, which peeks share a copy, which wait for their turn, and what stops one.

mod common;

use std::fs;

use common::*;
use gasho_plugin::PluginError;
use gasho_plugin::daemon::DaemonPlugin;
use gasho_plugin::time::sleep;
use gasho_plugin::view::Session;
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
            let params = r.params.unwrap_or(json!({}));
            let session = Session {
                agent: r.agent.unwrap_or("claude".into()),
                model: params["model"].as_str().map(str::to_owned),
                ..session("s1")
            };
            let peek = peek_of(&host, session.clone(), params["question"].as_str().unwrap_or_default());
            let out = r.out["answer"].as_str().or(r.out["error"].as_str());
            assert_eq!(Some(&*peek.said()), out, "{}", r.name);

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
            peek.close(&host);
            let kept = cards(&open(&host, session));
            let question = r.kept.map(|q| match &*q {
                "" => "いまの様子".into(),
                q => format!("質問: {q}"),
            });
            assert_eq!(kept.first().map(|c| c[0].clone()), question, "{}", r.name);
        })
        .join()
        .unwrap();
    }
}

#[test]
fn a_peek_asks_a_copy_once_and_runs_nothing_else() {
    let host = new_host();
    host.now(0);
    let peek = peek(&host, "s1", "a 5");
    host.advance(secs(5));
    assert_eq!(peek.said(), "s1: a 5");
    assert_eq!(peek.at(), "09:00:00 に覗いた", "it is when the copy was made");
    host.advance(secs(600));
    assert_eq!(host.copies().len(), 1);
    assert!(host.runs().is_empty() && host.children().is_empty() && host.github_calls().is_empty());
    assert_eq!(listed(""), ["answers"]);
    assert_eq!(host.pending_tasks(), 0);
}

#[test]
fn peeks_with_the_same_question_share_a_copy_and_another_question_has_its_own() {
    let host = new_host();
    let first = peek(&host, "s1", "a 10");
    host.advance(secs(4));
    let second = peek(&host, "s1", "  a 10 ");
    let other = peek(&host, "s1", "b 10");
    // The same question of another session is another.
    let elsewhere = peek(&host, "s2", "a 10");
    assert_eq!(asked(&host), ["a 10", "b 10", "a 10"]);
    host.advance(secs(6));
    assert_eq!((said(&first), said(&second)), ("s1: a 10".into(), "s1: a 10".into()));
    assert!(!other.is_done());
    host.advance(secs(4));
    assert_eq!((said(&other), said(&elsewhere)), ("s1: b 10".into(), "s2: a 10".into()));

    // Once it answered, the same question asks a new copy.
    let again = peek(&host, "s1", "a 10");
    assert_eq!(asked(&host).len(), 4);
    host.advance(secs(10));
    assert_eq!(said(&again), "s1: a 10");
}

#[test]
fn a_question_is_shared_by_the_setting_model_of_claude_code_and_by_the_model_of_the_others() {
    let host = new_host();
    let ask = |agent: &str, model: &str| {
        let session = Session {
            agent: agent.into(),
            model: Some(model.into()),
            ..session(agent)
        };
        peek_of(&host, session, "a 10")
    };
    // Claude Code's is a name, and no id of a model.
    let _claude = (ask("claude", "Opus 5.5"), ask("claude", "Sonnet 5.6"));
    assert_eq!(asked(&host).len(), 1);
    host.settings(json!({ "model": "haiku" }));
    let _haiku = ask("claude", "Opus 5.5");
    assert_eq!(asked(&host).len(), 2);
    let _codex = (ask("codex", "m-1"), ask("codex", "m-1"), ask("codex", "m-2"));
    assert_eq!(asked(&host).len(), 4);
}

#[test]
fn at_most_two_copies_of_a_session_and_four_in_all_run_and_the_others_wait_and_are_told_of() {
    let host = new_host();
    let mut peeks = vec![
        peek(&host, "s1", "a 10"),
        peek(&host, "s1", "b 40"),
        peek(&host, "s1", "c 40"),
    ];
    assert_eq!(asked(&host), ["a 10", "b 40"]);
    assert_eq!(queued(&peeks), [2]);
    peeks.push(peek(&host, "s2", "d 20"));
    peeks.push(peek(&host, "s2", "e 40"));
    peeks.push(peek(&host, "s2", "f 40"));
    // One more for a copy that waits, and a third session, which has none but for which there is no room.
    peeks.push(peek(&host, "s1", "c 40"));
    peeks.push(peek(&host, "s3", "g 40"));
    assert_eq!(asked(&host), ["a 10", "b 40", "d 20", "e 40"]);
    assert_eq!(queued(&peeks), [2, 5, 6, 7]);

    // One of s1 ends: c of s1 is the first that may run.
    host.advance(secs(10));
    assert_eq!(asked(&host)[4..], ["c 40"]);
    assert_eq!(queued(&peeks), [5, 7]);
    // One of s2 ends: f of s2, before g.
    host.advance(secs(10));
    assert_eq!(asked(&host)[5..], ["f 40"]);
    assert_eq!(queued(&peeks), [7]);
    host.advance(secs(100));
    assert_eq!(asked(&host)[6..], ["g 40"]);
    let said: Vec<String> = peeks.iter().map(said).collect();
    let answers = [
        "s1: a 10", "s1: b 40", "s1: c 40", "s2: d 20", "s2: e 40", "s2: f 40", "s1: c 40", "s3: g 40",
    ];
    assert_eq!(said, answers);
}

#[test]
fn a_peek_that_has_no_room_lets_those_of_other_sessions_go_first() {
    let host = new_host();
    let _held = [peek(&host, "s1", "a 80"), peek(&host, "s1", "b 80")];
    let waits = peek(&host, "s1", "c 1");
    let other = peek(&host, "s2", "d 1");
    host.advance(secs(1));
    assert_eq!(said(&other), "s2: d 1");
    assert!(waits.is_queued());
}

#[test]
fn the_time_of_a_copy_starts_with_its_turn() {
    let host = new_host();
    host.now(0).settings(json!({ "timeoutSeconds": 30 }));
    let _held = [peek(&host, "s1", "a 25"), peek(&host, "s1", "b 25")];
    let waited = peek(&host, "s1", "c 25");
    host.advance(secs(50));
    assert_eq!(
        (waited.said(), waited.at()),
        ("s1: c 25".into(), "09:00:25 に覗いた".into())
    );
}

#[test]
fn a_shared_copy_is_let_go_of_only_once_nobody_waits_for_it() {
    let host = new_host();
    let first = peek(&host, "s1", "a 60");
    let second = peek(&host, "s1", "a 60");
    first.stop(&host);
    assert!(!host.copies()[0].is_stopped() && !second.is_done());
    second.stop(&host);
    assert!(host.copies()[0].is_stopped());
    assert_eq!(host.pending_tasks(), 0);

    // So it is when their panels are closed.
    let [first, second] = [(); 2].map(|()| peek(&host, "s1", "b 60"));
    first.close(&host);
    assert!(!host.copies()[1].is_stopped() && !second.is_done());
    second.close(&host);
    assert!(host.copies()[1].is_stopped());
    assert_eq!(host.pending_tasks(), 0);
}

#[test]
fn a_peek_just_stopped_leaves_its_turn_and_its_question_to_the_next() {
    let host = new_host();
    let _held = peek(&host, "s1", "a 60");
    let stopped = peek(&host, "s1", "b 60");
    let next = peek(&host, "s1", "c 10");
    stopped.stop(&host);
    // Not the copy that stops, which would give no answer.
    let same = peek(&host, "s1", "b 60");
    assert!(same.is_queued());
    host.advance(secs(10));
    assert_eq!(said(&next), "s1: c 10");
    host.advance(secs(60));
    assert_eq!(said(&same), "s1: b 60");
}

#[test]
fn a_peek_stopped_while_it_waits_for_its_turn_asks_nothing() {
    let host = new_host();
    let held = [peek(&host, "s1", "a 10"), peek(&host, "s1", "b 10")];
    let queued = peek(&host, "s1", "c 1");
    queued.stop(&host);
    host.advance(secs(60));
    assert_eq!(held.each_ref().map(said), ["s1: a 10", "s1: b 10"]);
    assert_eq!(asked(&host), ["a 10", "b 10"]);
}

#[test]
fn a_peek_stopped_before_its_copy_is_asked_asks_nothing_and_gives_its_turn_back() {
    let host = new_host();
    // As many as run at a time for a session: one that kept its turn would hold up the next.
    let views = ["a 1", "b 1"].map(|question| {
        let view = open(&host, session("s1"));
        // Not `ask` and `stop`, which go on to where the copy is asked.
        view.handle(sent(question)).unwrap();
        assert_eq!(cards(&view)[0].last().unwrap(), PEEKING, "its turn is now");
        view.handle(pressed_stop(&view, 0)).unwrap();
        host.run_tasks();
        assert!(cards(&view).is_empty());
        view
    });
    assert!(host.copies().is_empty());
    let next = peek(&host, "s1", "c 1");
    host.advance(secs(1));
    assert_eq!(said(&next), "s1: c 1");
    drop(views);
}

#[test]
fn a_peek_whose_panel_is_closed_before_its_copy_is_asked_asks_nothing_and_gives_its_turn_back() {
    let host = new_host();
    for question in ["a 1", "b 1"] {
        let view = open(&host, session("s1"));
        view.handle(sent(question)).unwrap();
        assert_eq!(cards(&view)[0].last().unwrap(), PEEKING, "its turn is now");
        drop(view);
        host.run_tasks();
    }
    assert!(host.copies().is_empty());
    assert_eq!(host.pending_tasks(), 0);
    let next = peek(&host, "s1", "c 1");
    host.advance(secs(1));
    assert_eq!(said(&next), "s1: c 1");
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
    let peeks = ["refused", "failed", "broken", "never", "never 2", "last"].map(|q| peek(&host, "s1", q));
    host.advance(secs(30));
    let out = peeks.each_ref().map(said);
    assert_eq!(out[0], "このセッションは見つかりません。");
    assert_eq!(
        out[1],
        "このマシンの Codex にログインしてから、もう一度覗いてください（codex login）。"
    );
    assert_eq!(out[2], FAILED);
    assert_eq!(out[3], "10 秒のうちに答えが返らなかったので、止めました。");
    assert_eq!(out[5], "答え");
    assert_eq!(host.pending_tasks(), 0);
}

#[test]
fn stopping_the_part_lets_go_of_every_copy_and_ends_run() {
    let host = new_host();
    fs::create_dir_all(data("peeks/fresh")).unwrap();
    let run = host.start(Kaimami::run());
    assert!(!run.is_done());
    let peeks = ["a 60", "b 60", "c 60"].map(|q| peek(&host, "s1", q));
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
    assert_eq!(peek(&host, "s1", "").said(), "s1: ");
    host.advance(secs(130));
    assert_eq!(listed("peeks"), ["fresh"]);
    host.advance(secs(60));
    assert_eq!(listed(""), ["answers"]);
    assert_eq!(run.take(), Some(Ok(())));

    // With nothing left, it does not wait.
    let run = host.start(Kaimami::run());
    assert!(run.is_done());
}
