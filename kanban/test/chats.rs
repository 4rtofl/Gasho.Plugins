// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The conversations about the board plugins (the methods `make`, `tell`, `open`, `forget` and `hold`), and the board
//! while Claude works on them.

use std::cell::Cell;
use std::fs;
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::sessions::{InputResult, LaunchError, Resumed, Session, Started};
use gasho_plugin::daemon::{Call, DaemonPlugin};
use gasho_plugin::testing::FakeHost;
use gasho_plugin_kanban::Kanban;
use gasho_plugin_kanban::card::{Cards, ChatState, Column, Desk};
use serde_json::{Value, json};

mod server;

use server::{NOW, Repo, call, card, cards, managed, repo, save, server};

const MINE: &str = r#"export const state = () => ({ column: "mine" });"#;
const REVIEW: &str = r#"export const state = () => ({ column: "review" });"#;
/// What its `fetch` gave decides the column.
const FETCHES: &str = r#"export const fetch = () => ({ column: "review" });
export const state = (_card, fetched) => ({ column: fetched?.column ?? "github" });"#;

fn host() -> FakeHost {
    let r = Repo {
        trees: vec![("/r/wt-a", "a", Some("feat/2-a"))],
        plugin: Some("flow"),
        ..repo("r")
    };
    let host = server(&[r], &[("flow/index.ts", MINE)]);
    host.on_send_input(|_| {
        Ok(InputResult {
            queued: false,
            warning: None,
            unapplied: Vec::new(),
        })
    });
    host.on_launch(|_| Ok("new".into()));
    host.on_resume(|id| {
        Ok(Resumed {
            id: format!("{id}-again"),
            warning: None,
        })
    });
    host
}

fn desk(host: &FakeHost) -> Desk {
    serde_json::from_value(call(host, "desk", json!({})).unwrap()).unwrap()
}

/// The conversation of `plugin`, and how it stands.
fn chat(host: &FakeHost, plugin: &str) -> Option<(String, ChatState)> {
    let chat = desk(host).chats.remove(plugin)?;
    Some((chat.session_id, chat.state))
}

fn kept(host: &FakeHost, file: &str) -> Value {
    serde_json::from_str(&fs::read_to_string(format!("{}/{file}", host.data_dir())).unwrap()).unwrap()
}

fn keep_chat(host: &FakeHost, plugin: &str, id: &str) {
    fs::write(
        format!("{}/chats.json", host.data_dir()),
        json!({ plugin: id }).to_string(),
    )
    .unwrap();
}

/// The session of a conversation, in the board plugins' folder.
fn talk(host: &FakeHost, id: &str, status: &str) -> Session {
    managed(id, &format!("{}/plugins", host.data_dir()), status, NOW)
}

/// Gasho has these sessions from now on.
fn list(host: &FakeHost, sessions: &[Session]) {
    host.sessions(sessions);
    Kanban::changed("sessions".into(), None);
    host.run_tasks();
}

fn sent(host: &FakeHost) -> Vec<(String, String)> {
    host.inputs().into_iter().map(|i| (i.id, i.text)).collect()
}

fn column(cards: &Cards) -> Column {
    card(cards, "wt-a").column
}

const SECOND: Duration = Duration::from_secs(1);

// ---- 4: a new board plugin ----

#[test]
fn a_new_board_plugin_gets_its_folder_and_the_repositories_and_the_board_waits_for_the_work() {
    let host = host();
    let made = call(
        &host,
        "make",
        json!({ "name": "ci", "sample": true, "repos": ["/r/r"] }),
    );
    assert_eq!(made.unwrap(), json!({ "repos": ["o/r"] }));
    assert_eq!(
        kept(&host, "watched.json"),
        json!({ "paths": ["/r/r"], "plugins": { "/r/r": "ci" } })
    );
    assert!(fs::exists(format!("{}/plugins/ci/index.ts", host.data_dir())).unwrap());
    // The board is as it was till Claude has written it; what is chosen shows in the panel.
    let (now, desk) = (cards(&host), desk(&host));
    assert_eq!((now.working.as_deref(), column(&now)), (Some("ci"), Column::Mine));
    assert_eq!(desk.watched[0].plugin.as_deref(), Some("ci"));
    assert_eq!(desk.version, now.version);

    let told = call(&host, "tell", json!({ "plugin": "ci", "text": "作って" })).unwrap();
    assert_eq!(told, json!({ "sessionId": "new" }));
    let launched = &host.launches()[0];
    assert_eq!(
        (launched.cwd.clone(), launched.trust),
        (format!("{}/plugins", host.data_dir()), false)
    );
    assert_eq!(sent(&host), [("new".into(), "作って".into())]);
    assert_eq!(kept(&host, "chats.json"), json!({ "ci": "new" }));
    assert_eq!(chat(&host, "ci"), Some(("new".into(), ChatState::Starting)));
    // The next goes to the same session, though Gasho has not listed it yet.
    call(&host, "tell", json!({ "plugin": "ci", "text": "もう一つ" })).unwrap();
    assert_eq!((host.launches().len(), sent(&host).len()), (1, 2));
}

#[test]
fn a_name_that_cannot_be_taken_says_why_and_changes_nothing() {
    let host = host();
    let before = kept(&host, "watched.json");
    for (name, why) in [
        ("", "名前を入れてください。"),
        ("flow", "flow は、もう置き場にあります。"),
        (
            "../x",
            "名前に使えるのは、英数字と - と _ です（64 文字まで。先頭は英数字）。",
        ),
    ] {
        let made = call(
            &host,
            "make",
            json!({ "name": name, "sample": false, "repos": ["/r/r"] }),
        );
        assert_eq!(made.unwrap_err(), why);
    }
    assert_eq!(kept(&host, "watched.json"), before);
    assert_eq!(cards(&host).working, None);
}

#[test]
fn the_name_of_a_plugin_that_is_gone_is_taken_while_its_conversation_stays() {
    let host = host();
    keep_chat(&host, "gone", "old");
    let make = || call(&host, "make", json!({ "name": "gone", "sample": false, "repos": [] }));
    assert_eq!(make().unwrap_err(), "gone は、もう置き場にあります。");
    assert!(!fs::exists(format!("{}/plugins/gone", host.data_dir())).unwrap());
    call(&host, "forget", json!({ "plugin": "gone" })).unwrap();
    make().unwrap();
}

// ---- which repositories are watched ----

fn two_repos() -> FakeHost {
    let one = Repo {
        plugin: Some("flow"),
        ..repo("r")
    };
    server(&[one, repo("s")], &[("flow/index.ts", MINE)])
}

#[test]
fn a_change_of_the_repositories_leaves_what_others_chose_meanwhile() {
    let host = two_repos();
    // Each says what it changed, whatever it saw before.
    let choose = |change: Value| call(&host, "choose", change).unwrap();
    choose(json!({ "add": [], "drop": ["/r/s"], "plugins": {} }));
    choose(json!({ "add": [], "drop": [], "plugins": { "/r/r": null } }));
    assert_eq!(kept(&host, "watched.json"), json!({ "paths": ["/r/r"], "plugins": {} }));
    choose(json!({ "add": ["/r/s", "/r/r"], "drop": [], "plugins": { "/r/s": "flow" } }));
    assert_eq!(
        kept(&host, "watched.json"),
        json!({ "paths": ["/r/r", "/r/s"], "plugins": { "/r/s": "flow" } })
    );
    // One taken off meanwhile stays off, though its board plugin is changed here.
    choose(json!({ "add": [], "drop": ["/r/s"], "plugins": {} }));
    choose(json!({ "add": [], "drop": [], "plugins": { "/r/s": "other" } }));
    assert_eq!(kept(&host, "watched.json"), json!({ "paths": ["/r/r"], "plugins": {} }));
}

#[test]
fn a_new_plugin_and_a_change_of_the_repositories_at_once_are_both_kept() {
    let host = two_repos();
    call(&host, "choose", json!({ "add": [], "drop": ["/r/s"], "plugins": {} })).unwrap();
    // Adding one asks git, a while.
    host.answers_after(SECOND);
    host.advance(Duration::from_secs(3600));
    let start =
        |method: &str, params: Value| host.start(Kanban::call(method.into(), params.to_string(), Call::default()));
    let choosing = start("choose", json!({ "add": ["/r/s"], "drop": [], "plugins": {} }));
    let making = start("make", json!({ "name": "ci", "sample": false, "repos": ["/r/r"] }));
    host.advance(30 * SECOND);
    choosing.take().expect("an answer").unwrap();
    let made: Value = serde_json::from_str(&making.take().expect("an answer").unwrap()).unwrap();
    assert_eq!(made, json!({ "repos": ["o/r"] }));
    assert_eq!(
        kept(&host, "watched.json"),
        json!({ "paths": ["/r/r", "/r/s"], "plugins": { "/r/r": "ci" } })
    );
}

#[test]
fn a_folder_that_is_not_trusted_is_asked_about_and_the_board_goes_on_when_the_person_says_no() {
    let host = host();
    let asked = Cell::new(false);
    host.on_start(move |o| match (o.trust, asked.replace(true)) {
        (false, _) => Err(LaunchError::NeedsTrust(vec!["CLAUDE.md があります".into()])),
        (true, _) => Ok(Started {
            id: "new".into(),
            warning: None,
        }),
    });
    let tell = |trust: bool| {
        call(
            &host,
            "tell",
            json!({ "plugin": "flow", "text": "直して", "trust": trust }),
        )
        .unwrap()
    };
    assert_eq!(tell(false), json!({ "needsTrust": ["CLAUDE.md があります"] }));
    assert!(sent(&host).is_empty());
    assert_eq!(cards(&host).working.as_deref(), Some("flow"));
    call(&host, "hold", json!({ "plugin": "flow", "on": false })).unwrap();
    assert_eq!(cards(&host).working, None);
    assert_eq!(tell(true), json!({ "sessionId": "new" }));
}

// ---- 5, 6: the conversation ----

#[test]
fn a_conversation_whose_session_ended_is_opened_again_where_it_was_once_however_many_ask() {
    let host = host();
    keep_chat(&host, "flow", "old");
    assert_eq!(chat(&host, "flow"), Some(("old".into(), ChatState::Gone)));
    for _ in 0..2 {
        let opened = call(&host, "open", json!({ "plugin": "flow" })).unwrap();
        assert_eq!(opened, json!({ "sessionId": "old-again" }));
    }
    assert_eq!(host.resumes(), ["old"]);
    assert_eq!(kept(&host, "chats.json"), json!({ "flow": "old-again" }));
    list(&host, &[talk(&host, "old-again", "idle")]);
    assert_eq!(chat(&host, "flow"), Some(("old-again".into(), ChatState::Listed)));

    call(&host, "forget", json!({ "plugin": "flow" })).unwrap();
    assert_eq!((chat(&host, "flow"), kept(&host, "chats.json")), (None, json!({})));
}

#[test]
fn a_conversation_that_cannot_be_opened_again_says_why_and_a_message_starts_a_new_one() {
    let host = host();
    keep_chat(&host, "flow", "old");
    host.on_resume(|_| Err(PluginError::user("会話の記録がありません。")));
    let opened = call(&host, "open", json!({ "plugin": "flow" }));
    assert_eq!(opened.unwrap_err(), "会話の記録がありません。");
    assert_eq!(chat(&host, "flow"), Some(("old".into(), ChatState::Gone)));
    call(&host, "tell", json!({ "plugin": "flow", "text": "直して" })).unwrap();
    assert_eq!(sent(&host), [("new".into(), "直して".into())]);
    assert_eq!(kept(&host, "chats.json"), json!({ "flow": "new" }));
}

#[test]
fn a_session_that_never_came_among_gasho_s_is_not_opened_again() {
    let host = host();
    call(&host, "tell", json!({ "plugin": "flow", "text": "直して" })).unwrap();
    assert_eq!(chat(&host, "flow"), Some(("new".into(), ChatState::Starting)));
    host.advance(31 * SECOND);
    assert_eq!(chat(&host, "flow"), Some(("new".into(), ChatState::Unlisted)));
    call(&host, "open", json!({ "plugin": "flow" })).unwrap();
    assert!(host.resumes().is_empty());
    // One that was among them and ended can be.
    list(&host, &[talk(&host, "new", "idle")]);
    list(&host, &[]);
    assert_eq!(chat(&host, "flow"), Some(("new".into(), ChatState::Gone)));
}

#[test]
fn a_session_that_goes_on_under_another_id_keeps_its_conversation() {
    let host = host();
    keep_chat(&host, "flow", "one");
    list(&host, &[talk(&host, "one", "idle")]);
    let cleared = Session {
        previous_ids: vec!["zero".into(), "one".into()],
        ..talk(&host, "two", "idle")
    };
    list(&host, &[cleared]);
    assert_eq!(chat(&host, "flow"), Some(("two".into(), ChatState::Listed)));
    assert_eq!(kept(&host, "chats.json"), json!({ "flow": "two" }));
    call(&host, "tell", json!({ "plugin": "flow", "text": "続き" })).unwrap();
    assert_eq!(sent(&host), [("two".into(), "続き".into())]);
}

// ---- 7: the board while Claude works ----

#[test]
fn the_board_plugins_stay_as_they_were_while_claude_works_and_are_read_again_once() {
    let host = host();
    keep_chat(&host, "flow", "chat");
    list(&host, &[talk(&host, "chat", "idle")]);
    let before = cards(&host);
    assert_eq!((before.working.as_deref(), column(&before)), (None, Column::Mine));

    list(&host, &[talk(&host, "chat", "busy")]);
    save(&host, "flow/index.ts", REVIEW);
    save(&host, "other/index.ts", "half written");
    for status in ["busy", "waiting"] {
        list(&host, &[talk(&host, "chat", status)]);
        let during = cards(&host);
        assert_eq!(
            (during.working.as_deref(), column(&during)),
            (Some("flow"), Column::Mine)
        );
        assert_eq!((&during.version, &during.problems), (&before.version, &before.problems));
        // The panel says what there is in the folder now.
        let desk = desk(&host);
        assert_eq!((desk.version, desk.problems.len()), (before.version.clone(), 1));
        assert_eq!(desk.working.as_deref(), Some("flow"));
    }
    list(&host, &[talk(&host, "chat", "idle")]);
    let after = cards(&host);
    assert_eq!((after.working.as_deref(), column(&after)), (None, Column::Review));
    assert_eq!(after.problems.len(), 1);
    assert_ne!(after.version, before.version);
}

/// The board as it is now, without the clock moving.
fn at_once(host: &FakeHost) -> Cards {
    let asked = host.start(Kanban::call("cards".into(), "{}".into(), Call::default()));
    let text = asked.take().expect("at once").unwrap();
    serde_json::from_str(&text).unwrap()
}

/// Claude wrote a `fetch`, and its turn ended; git takes `git` from now on.
fn wrote_a_fetch(git: Duration) -> FakeHost {
    let host = host();
    keep_chat(&host, "flow", "chat");
    list(&host, &[talk(&host, "chat", "busy")]);
    assert_eq!(cards(&host).working.as_deref(), Some("flow"));
    host.answers_after(git);
    save(&host, "flow/index.ts", FETCHES);
    list(&host, &[talk(&host, "chat", "idle")]);
    host
}

#[test]
fn the_board_waits_for_the_new_fetch_after_the_work() {
    let host = wrote_a_fetch(Duration::from_millis(100));
    // Till the file is no longer being saved.
    host.advance(Duration::from_millis(350));
    // The reading that runs it began: the cards go once, to where it puts them.
    let reading = at_once(&host);
    assert_eq!((reading.checking, column(&reading)), (true, Column::Mine));
    host.advance(5 * SECOND);
    let after = at_once(&host);
    assert_eq!((after.working.as_deref(), column(&after)), (None, Column::Review));
}

#[test]
fn the_board_waits_no_longer_than_10_seconds_for_the_new_fetch() {
    let host = wrote_a_fetch(60 * SECOND);
    host.advance(9 * SECOND);
    let during = at_once(&host);
    assert_eq!(
        (during.checking, during.working.as_deref(), column(&during)),
        (true, Some("flow"), Column::Mine)
    );
    host.advance(2 * SECOND);
    let after = at_once(&host);
    assert_eq!((after.checking, after.working), (true, None));
}

#[test]
fn a_question_left_unanswered_holds_the_board_no_longer_than_10_minutes() {
    let host = host();
    keep_chat(&host, "flow", "chat");
    list(&host, &[talk(&host, "chat", "busy")]);
    save(&host, "flow/index.ts", REVIEW);
    list(&host, &[talk(&host, "chat", "waiting")]);
    host.advance(9 * 60 * SECOND);
    let waits = cards(&host);
    assert_eq!((waits.working.as_deref(), column(&waits)), (Some("flow"), Column::Mine));
    host.advance(61 * SECOND);
    let over = cards(&host);
    assert_eq!((over.working.as_deref(), column(&over)), (None, Column::Review));
    // Work that goes on longer than that is work still.
    list(&host, &[talk(&host, "chat", "busy")]);
    host.advance(60 * 60 * SECOND);
    assert_eq!(cards(&host).working.as_deref(), Some("flow"));
}

#[test]
fn work_that_ended_while_no_one_looked_is_on_the_board_the_next_work_holds() {
    let host = host();
    keep_chat(&host, "flow", "chat");
    let list_as = |status: &str| list(&host, &[talk(&host, "chat", status)]);
    list_as("busy");
    save(&host, "flow/index.ts", REVIEW);
    list_as("idle");
    host.advance(11 * SECOND);
    list_as("busy");
    save(&host, "flow/index.ts", MINE);
    let during = cards(&host);
    assert_eq!(
        (during.working.as_deref(), column(&during)),
        (Some("flow"), Column::Review)
    );
    // Also after a message whose work never showed, and a question left unanswered.
    list_as("waiting");
    host.advance(11 * 60 * SECOND);
    save(&host, "flow/index.ts", REVIEW);
    host.advance(11 * SECOND);
    list_as("busy");
    // Till the files are no longer being saved.
    host.advance(SECOND);
    save(&host, "flow/index.ts", MINE);
    assert_eq!(column(&cards(&host)), Column::Review);
}

#[test]
fn the_board_waits_from_a_message_sent_till_the_work_shows() {
    let host = host();
    keep_chat(&host, "flow", "chat");
    let idle = [talk(&host, "chat", "idle")];
    list(&host, &idle);
    call(&host, "hold", json!({ "plugin": "flow", "on": true })).unwrap();
    save(&host, "flow/index.ts", REVIEW);
    host.advance(19 * SECOND);
    assert_eq!(column(&cards(&host)), Column::Mine);
    // The work showed, and ended.
    list(&host, &[talk(&host, "chat", "busy")]);
    assert_eq!(column(&cards(&host)), Column::Mine);
    list(&host, &idle);
    assert_eq!(column(&cards(&host)), Column::Review);

    // Claude answered at once: nothing is waited for any more.
    call(&host, "hold", json!({ "plugin": "flow", "on": true })).unwrap();
    save(&host, "flow/index.ts", MINE);
    assert_eq!(column(&cards(&host)), Column::Review);
    host.advance(21 * SECOND);
    assert_eq!(column(&cards(&host)), Column::Mine);
}

#[test]
fn a_message_that_did_not_go_holds_the_board_no_longer() {
    let host = host();
    let tries = Rc::new(Cell::new(0));
    host.on_start(|_| Err(LaunchError::Failed("claude が見つかりません".into())));
    let told = call(&host, "tell", json!({ "plugin": "flow", "text": "直して" }));
    assert_eq!(told.unwrap_err(), "claude が見つかりません");
    assert_eq!((cards(&host).working, chat(&host, "flow")), (None, None));
    host.on_launch(|_| Ok("new".into()));
    let of = tries.clone();
    host.on_send_input(move |_| {
        of.set(of.get() + 1);
        Err(PluginError::user("送れませんでした。"))
    });
    let told = call(&host, "tell", json!({ "plugin": "flow", "text": "直して" }));
    assert_eq!((told.unwrap_err().as_str(), tries.get()), ("送れませんでした。", 1));
    // The session that was started is the conversation's.
    assert_eq!(cards(&host).working, None);
    assert_eq!(chat(&host, "flow"), Some(("new".into(), ChatState::Starting)));
}

// ---- 10: the person's files ----

#[test]
fn the_files_of_the_person_s_board_plugins_stay_as_they_are() {
    let host = host();
    save(&host, "flow/notes.md", "自分のメモ");
    let read = |name: &str| fs::read_to_string(format!("{}/plugins/{name}", host.data_dir())).unwrap();
    call(
        &host,
        "make",
        json!({ "name": "ci", "sample": true, "repos": ["/r/r"] }),
    )
    .unwrap();
    call(&host, "tell", json!({ "plugin": "flow", "text": "直して" })).unwrap();
    call(&host, "watch", json!({ "paths": ["/r/r"], "plugins": {} })).unwrap();
    call(&host, "forget", json!({ "plugin": "flow" })).unwrap();
    assert_eq!(
        (read("flow/index.ts"), read("flow/notes.md")),
        (MINE.into(), "自分のメモ".into())
    );
}
