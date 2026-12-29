// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The instructions of the cards' menus, sent to the worktrees' sessions, and the sessions started there (the methods
//! `send` and `start`).

use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::sessions::{InputResult, LaunchError, LaunchOptions, Started};
use gasho_plugin::daemon::{Call, DaemonPlugin};
use gasho_plugin::testing::{FakeHost, Started as Going};
use gasho_plugin_kanban::Kanban;
use serde_json::{Value, json};

mod server;

use server::{Repo, call, card, cards, managed, repo, save, server, session, told};

const PLUGIN: &str = r#"export const state = (c) => ({ column: "mine", actions: [{ label: "直す", text: "/fix it" }, { label: "見る", text: "/look" }] });"#;

fn sent(_: &gasho_plugin::daemon::sessions::InputCall) -> Result<InputResult, PluginError> {
    Ok(InputResult {
        queued: false,
        warning: None,
        unapplied: Vec::new(),
    })
}

fn started(id: &str) -> Result<Started, LaunchError> {
    Ok(Started {
        id: id.into(),
        warning: None,
    })
}

fn host() -> FakeHost {
    let r = Repo {
        trees: vec![("/r/wt-a", "a", Some("feat/2-a")), ("/r/wt-b", "b", Some("feat/3-b"))],
        plugin: Some("fix"),
        ..repo("r")
    };
    let host = server(&[r], &[("fix/index.ts", PLUGIN)]);
    host.on_send_input(sent);
    host
}

/// The params that send the instruction `n` of the card `label`, as it shows now.
fn pick(host: &FakeHost, label: &str, n: usize) -> Value {
    let now = cards(host);
    let card = card(&now, label);
    json!({ "card": card.state.id, "path": card.state.path, "n": n, "hash": card.actions[n].hash })
}

fn inputs(host: &FakeHost) -> Vec<(String, String)> {
    host.inputs().into_iter().map(|i| (i.id, i.text)).collect()
}

fn begin(host: &FakeHost, method: &str, params: &Value) -> Going<Result<String, PluginError>> {
    host.start(Kanban::call(method.into(), params.to_string(), Call::default()))
}

// 完了の条件 7
#[test]
fn an_instruction_goes_to_the_gasho_session_used_last_in_the_worktree() {
    let host = host();
    host.sessions(&[
        managed("old", "/r/wt-a", "idle", 5),
        managed("last", "/r/wt-a/src", "busy", 9),
        managed("other", "/r/wt-b", "idle", 20),
        session("by-hand", "/r/wt-a", "idle"),
    ]);
    let params = pick(&host, "wt-a", 1);
    assert_eq!(call(&host, "send", params).unwrap(), json!({ "sessionId": "last" }));
    assert_eq!(inputs(&host), [("last".into(), "/look".into())]);
    assert!(host.launches().is_empty());
}

// 完了の条件 7
#[test]
fn without_a_session_one_is_started_in_the_worktree_and_gets_the_instruction() {
    let host = host();
    host.on_start(|_| {
        Ok(Started {
            id: "new".into(),
            warning: Some("モデルを変えられませんでした。".into()),
        })
    });
    host.sessions(&[session("by-hand", "/r/wt-a", "idle")]);
    let params = pick(&host, "wt-a", 0);
    assert_eq!(
        call(&host, "send", params).unwrap(),
        json!({ "sessionId": "new", "warning": "モデルを変えられませんでした。" })
    );
    let as_the_person = LaunchOptions {
        tables: true,
        ..LaunchOptions::new("/r/wt-a")
    };
    assert_eq!(host.launches(), [as_the_person]);
    assert_eq!(inputs(&host), [("new".into(), "/fix it".into())]);
}

// 完了の条件 8
#[test]
fn two_instructions_picked_one_after_the_other_start_one_session_and_arrive_in_that_order() {
    let host = host();
    host.on_start(|_| started("new"));
    let (first, second) = (pick(&host, "wt-a", 1), pick(&host, "wt-a", 0));
    let elsewhere = pick(&host, "wt-b", 0);
    host.answers_after(Duration::from_secs(5));
    let first = begin(&host, "send", &first);
    let second = begin(&host, "send", &second);
    let elsewhere = begin(&host, "send", &elsewhere);
    // Another worktree waits for none of them.
    host.advance(Duration::from_secs(11));
    assert!(first.is_done() && elsewhere.is_done() && !second.is_done());
    host.advance(Duration::from_secs(10));
    assert_eq!(told("send", second.take().unwrap()).unwrap()["sessionId"], "new");
    let to_a: Vec<_> = host.inputs().into_iter().map(|i| i.text).collect();
    assert_eq!(to_a, ["/look", "/fix it", "/fix it"]);
    let launched: Vec<_> = host.launches().into_iter().map(|o| o.cwd).collect();
    assert_eq!(launched, ["/r/wt-a", "/r/wt-b"]);
}

#[test]
fn a_session_started_a_while_ago_that_is_there_no_more_is_not_sent_to() {
    let host = host();
    host.on_start(|_| started("new"));
    let params = pick(&host, "wt-a", 0);
    call(&host, "send", params.clone()).unwrap();
    host.advance(Duration::from_secs(120));
    call(&host, "send", params).unwrap();
    assert_eq!(host.launches().len(), 2);
}

// 完了の条件 9
#[test]
fn a_folder_that_is_not_trusted_starts_nothing_until_the_person_says_so() {
    let host = host();
    host.on_start(|o| match o.trust {
        true => started("new"),
        false => Err(LaunchError::NeedsTrust(vec!["MCP サーバーがあります".into()])),
    });
    let mut params = pick(&host, "wt-a", 0);
    let asks = json!({ "needsTrust": ["MCP サーバーがあります"] });
    assert_eq!(call(&host, "send", params.clone()).unwrap(), asks);
    assert!(host.inputs().is_empty());
    assert_eq!(call(&host, "start", json!({ "path": "/r/wt-a" })).unwrap(), asks);
    params["trust"] = true.into();
    assert_eq!(call(&host, "send", params).unwrap()["sessionId"], "new");
    assert_eq!(inputs(&host), [("new".into(), "/fix it".into())]);
}

#[test]
fn an_instruction_that_changed_since_it_was_shown_is_not_sent() {
    let host = host();
    host.sessions(&[managed("s", "/r/wt-a", "idle", 1)]);
    let params = pick(&host, "wt-a", 0);
    save(&host, "fix/index.ts", &PLUGIN.replace("/fix it", "/fix all"));
    let why = call(&host, "send", params).unwrap_err();
    assert!(why.contains("変わりました"), "{why}");
    let mut gone = pick(&host, "wt-a", 0);
    gone["card"] = "o/r:/r/gone".into();
    call(&host, "send", gone).unwrap_err();
    // A card without a worktree has nowhere to send to, and no other folder is taken for one.
    let mut other = pick(&host, "wt-a", 0);
    other["path"] = "/r/wt-b".into();
    call(&host, "send", other).unwrap_err();
    assert!(host.inputs().is_empty() && host.launches().is_empty());
}

#[test]
fn a_session_is_started_once_and_only_in_a_worktree_of_the_board() {
    let host = host();
    host.on_start(|_| started("new"));
    host.answers_after(Duration::from_secs(5));
    let params = json!({ "path": "/r/wt-a" });
    let (one, two) = (begin(&host, "start", &params), begin(&host, "start", &params));
    host.advance(Duration::from_secs(20));
    for going in [one, two] {
        assert_eq!(
            told("start", going.take().unwrap()).unwrap(),
            json!({ "sessionId": "new" })
        );
    }
    assert_eq!(host.launches().len(), 1);
    call(&host, "start", json!({ "path": "/etc" })).unwrap_err();
    assert_eq!(host.launches().len(), 1);
}

#[test]
fn a_session_that_does_not_start_or_takes_no_message_says_why_and_the_next_goes_on() {
    let host = host();
    host.on_start(|_| Err(LaunchError::Failed("起動できませんでした。".into())));
    let params = pick(&host, "wt-a", 0);
    assert_eq!(
        call(&host, "send", params.clone()).unwrap_err(),
        "起動できませんでした。"
    );
    host.sessions(&[managed("s", "/r/wt-a", "idle", 1)]);
    host.on_send_input(|_| Err(PluginError::user("送れませんでした。")));
    assert_eq!(call(&host, "send", params.clone()).unwrap_err(), "送れませんでした。");
    host.on_send_input(sent);
    call(&host, "send", params).unwrap();
}
