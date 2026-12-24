// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A chat that is open: its conversation, its name, and its end.

use gasho_plugin::PluginError;
use gasho_plugin::tree::{Part, Press, SubmitOn, WitTree, action};
use gasho_plugin::view::ScreenAction;
use serde_json::{Value, json};

use crate::common::*;

const CHAT: [(&str, &str); 2] = [("machine", "m1"), ("chat", "a")];
const REMOVING: &str = "このチャットは、削除の途中です。";

fn asked(host: &gasho_plugin::testing::FakeHost, method: &str) -> Vec<Value> {
    let calls = calls(host, method).into_iter();
    calls.map(|c| serde_json::from_str(&c.params).unwrap()).collect()
}

fn is_naming(tree: &WitTree) -> bool {
    parts(tree).iter().any(|p| matches!(p, Part::Dialog(_)))
}

#[test]
fn a_conversation_fills_the_page_with_a_chat_box_that_picks_the_model() {
    let (host, answers) = new_host(&[studio()]);
    host.sessions(&[session("m1", "s1", "旅行の計画", 0)]);
    answers.chats("m1", &[chat("a", None, Some("s1"), HOUR)]);
    let page = page(&host, &CHAT);
    let tree = page.render();
    assert!(tree.fill);
    assert_eq!(talks_with(&tree), Some(("m1", "s1")));
}

#[test]
fn a_chat_whose_session_is_gone_is_opened_again_once_by_itself() {
    let (host, answers) = new_host(&[studio()]);
    answers.chats("m1", &[chat("a", Some("相談"), Some("gone"), HOUR)]);
    let now_runs = chat("a", Some("相談"), Some("s2"), HOUR);
    answers.set(
        "m1",
        "reopen",
        Ok(json!({ "chat": now_runs, "warning": "モデルを切り替えられませんでした" })),
    );
    let page: Page = host.view(context("page", &CHAT));
    page.render();
    host.run_tasks();
    assert!(has_text(&page.render(), "会話を続きから開いています…"));
    answers.chats("m1", &[now_runs]);
    settle(&host, &page);
    let tree = page.render();
    assert_eq!(asked(&host, "reopen"), [json!({ "id": "a" })]);
    assert!(has_text(&tree, "モデルを切り替えられませんでした"));
    assert!(has_text(&tree, "セッションを待っています…"));
    let there = session("m1", "s2", "相談", 0);
    list_sessions(&host, std::slice::from_ref(&there));
    assert_eq!(talks_with(&page.render()), Some(("m1", "s2")));

    // When it goes again, that is another time.
    host.advance(seconds(60));
    list_sessions(&host, &[]);
    settle(&host, &page);
    assert_eq!(asked(&host, "reopen").len(), 2);
}

#[test]
fn a_session_that_is_never_listed_is_not_waited_for_without_end() {
    let (host, answers) = new_host(&[studio()]);
    let same = chat("a", None, Some("s1"), HOUR);
    answers.chats("m1", std::slice::from_ref(&same));
    answers.set("m1", "reopen", Ok(json!({ "chat": same })));
    let page = page(&host, &CHAT);
    assert!(has_text(&page.render(), "セッションを待っています…"));
    host.advance(seconds(31));
    settle(&host, &page);
    assert_eq!(asked(&host, "reopen").len(), 1);
    press(&page, "もう一度開く");
    settle(&host, &page);
    assert_eq!(asked(&host, "reopen").len(), 2);
}

#[test]
fn one_that_could_not_be_opened_says_why_and_is_opened_again_when_asked() {
    let (host, answers) = new_host(&[studio()]);
    answers.chats("m1", &[chat("a", Some("相談"), Some("gone"), HOUR)]);
    answers.set("m1", "reopen", Err(PluginError::user("会話の記録がありません。")));
    let page = page(&host, &CHAT);
    host.advance(seconds(40));
    settle(&host, &page);
    let tree = page.render();
    assert!(has_text(&tree, "このチャットの会話を、続きから開けませんでした。"));
    assert!(has_text(&tree, "会話の記録がありません。"));
    assert_eq!(asked(&host, "reopen").len(), 1);
    let new = button(&tree, "新しいチャットを始める");
    assert_eq!(opens(&new.press), params_of(&[("new", "1")]));
    press(&page, "もう一度開く");
    settle(&host, &page);
    assert_eq!(asked(&host, "reopen").len(), 2);
}

#[test]
fn a_chat_without_a_session_is_started_when_asked() {
    let (host, answers) = new_host(&[studio()]);
    answers.chats("m1", &[chat("a", None, None, HOUR)]);
    let page = page(&host, &CHAT);
    assert!(has_text(
        &page.render(),
        "このチャットのセッションは、まだ起動していません。"
    ));
    assert!(asked(&host, "reopen").is_empty());
    answers.set("m1", "reopen", Err(PluginError::user("Claude Code がありません。")));
    press(&page, "起動する");
    assert!(button(&page.render(), "起動しています…").busy);
    settle(&host, &page);
    assert!(has_text(&page.render(), "Claude Code がありません。"));
    answers.set("m1", "reopen", Ok(json!({ "chat": chat("a", None, Some("s1"), HOUR) })));
    press(&page, "起動する");
    host.run_tasks();
    assert!(has_text(&page.render(), "セッションを待っています…"));
}

#[test]
fn a_chat_that_another_screen_removes_is_not_opened_again_until_that_is_given_up() {
    let (host, answers) = new_host(&[studio()]);
    let kept = chat("a", Some("相談"), Some("s1"), HOUR);
    let there = session("m1", "s1", "相談", 0);
    host.sessions(std::slice::from_ref(&there));
    answers.chats("m1", std::slice::from_ref(&kept));
    let page = page(&host, &CHAT);
    // Its session ended before this screen read that it is being removed: the daemon part refuses.
    answers.chats("m1", &[with(kept.clone(), "removing", true)]);
    answers.set("m1", "reopen", Err(PluginError::user(REMOVING)));
    list_sessions(&host, &[]);
    settle(&host, &page);
    let tree = page.render();
    assert!(has_text(&tree, REMOVING));
    assert!(!has_button(&tree, "もう一度開く"));
    host.advance(seconds(6));
    settle(&host, &page);
    assert_eq!(asked(&host, "reopen").len(), 1);

    // Given up.
    answers.chats("m1", std::slice::from_ref(&kept));
    answers.set(
        "m1",
        "reopen",
        Ok(json!({ "chat": chat("a", Some("相談"), Some("s2"), HOUR) })),
    );
    host.advance(seconds(2));
    settle(&host, &page);
    assert_eq!(asked(&host, "reopen").len(), 2);

    // Gone.
    answers.chats("m1", &[]);
    host.advance(seconds(10));
    assert!(
        texts(&page.render())
            .iter()
            .any(|t| t.starts_with("このチャットは見つかりません。"))
    );
}

#[test]
fn the_list_keeps_the_id_the_session_went_on_with() {
    let (host, answers) = new_host(&[studio()]);
    let mut went_on = session("m1", "s2", "相談", 0);
    went_on.previous_ids = vec!["s1".into()];
    host.sessions(&[went_on]);
    answers.chats("m1", &[chat("a", None, Some("s1"), HOUR)]);
    answers.set("m1", "attach", Ok(chat("a", None, Some("s2"), HOUR)));
    let page = page(&host, &CHAT);
    assert_eq!(talks_with(&page.render()), Some(("m1", "s2")));
    settle(&host, &page);
    assert_eq!(asked(&host, "attach"), [json!({ "id": "a", "sessionId": "s2" })]);
}

#[test]
fn a_new_name_shows_in_the_list_and_the_head() {
    let (host, answers) = new_host(&[studio()]);
    host.sessions(&[session("m1", "s1", "旅行の計画", 0)]);
    answers.chats("m1", &[chat("a", None, Some("s1"), HOUR)]);
    answers.set("m1", "rename", Ok(chat("a", Some("夏の旅行"), Some("s1"), HOUR)));
    let page = page(&host, &CHAT);
    press(&page, "名前を変える");
    let tree = page.render();
    let field = parts(&tree).into_iter().find_map(|p| match p {
        Part::Field(f) => Some(f),
        _ => None,
    });
    let field = field.unwrap();
    assert_eq!(
        (&*field.label, field.placeholder.as_deref()),
        ("チャットの名前", Some("旅行の計画"))
    );
    assert_eq!(field.max_length, Some(200));
    assert!(field.autofocus);
    let by_enter = |p: &&Part| matches!(p, Part::Form(f) if f.submit_on == SubmitOn::Enter);
    assert!(parts(&tree).iter().any(by_enter));

    let Err(PluginError::User(why)) = save_name(&page, &"あ".repeat(201)) else {
        panic!("it is told")
    };
    assert_eq!(why, "名前は 200 字までです。");
    assert!(is_naming(&page.render()) && asked(&host, "rename").is_empty());

    save_name(&page, "夏の旅行").unwrap();
    let tree = page.render();
    assert!(!is_naming(&tree));
    assert_eq!((title(&tree), &listed(&tree)[0].1), ("夏の旅行", &vec!["夏の旅行"]));
    assert_eq!(asked(&host, "rename"), [json!({ "id": "a", "title": "夏の旅行" })]);

    // Esc leaves it.
    press(&page, "名前を変える");
    page.handle(action("keep-name m1/a")).unwrap();
    assert!(!is_naming(&page.render()));
}

#[test]
fn a_chat_is_removed_after_asking_and_the_one_used_last_opens() {
    for params in [&CHAT[..], &[]] {
        let (host, answers) = new_host(&[studio()]);
        host.sessions(&[session("m1", "s1", "旅行の計画", 0), session("m1", "s2", "献立", HOUR)]);
        let menu = chat("b", None, Some("s2"), HOUR);
        answers.chats("m1", &[chat("a", None, Some("s1"), HOUR), menu.clone()]);
        answers.set("m1", "end", Ok(json!({ "id": "a" })));
        let page = page(&host, params);
        let tree = page.render();
        let confirm = button(&tree, "削除").confirm.as_ref().unwrap();
        assert_eq!(
            (&*confirm.text, confirm.button.as_deref()),
            ("セッションも終了します。", Some("削除する"))
        );
        press(&page, "削除");
        // Its session ends first: it is not opened again for that.
        list_sessions(&host, &[session("m1", "s2", "献立", HOUR)]);
        assert!(has_text(&page.render(), REMOVING));
        answers.chats("m1", &[menu]);
        host.run_tasks();
        assert_eq!(asked(&host, "end"), [json!({ "id": "a" })]);
        let opened = page.screen_actions();
        let is_page = |a: &ScreenAction| matches!(a, ScreenAction::OpenPage { params, .. } if params.is_empty());
        assert!(opened.len() == 1 && is_page(&opened[0]));
        // Also before the page is told of it.
        for _ in 0..2 {
            let tree = page.render();
            assert_eq!((title(&tree), &listed(&tree)[0].1), ("献立", &vec!["献立"]));
            go(&host, &page, &[]);
        }
        assert!(asked(&host, "reopen").is_empty());
        drop(page);
        host.run_tasks();
    }
}

#[test]
fn what_was_pressed_for_a_chat_does_nothing_to_the_one_that_shows_by_then() {
    let (host, answers) = new_host(&[studio()]);
    host.sessions(&[session("m1", "s1", "旅行の計画", 0), session("m1", "s2", "献立", HOUR)]);
    let (trip, menu) = (chat("a", None, Some("s1"), HOUR), chat("b", None, Some("s2"), HOUR));
    answers.chats("m1", &[trip.clone(), menu]);
    answers.set("m1", "end", Ok(json!({ "id": "b" })));
    let page = page(&host, &[("machine", "m1"), ("chat", "b")]);
    let of_b = page.render();
    let name = |label: &str| match &button(&of_b, label).press {
        Press::Action(name) => action(name),
        _ => panic!("{label} is no action"),
    };
    go(&host, &page, &CHAT);
    page.handle(name("名前を変える")).unwrap();
    assert!(!is_naming(&page.render()));
    page.handle(name("削除")).unwrap();
    answers.chats("m1", &[trip]);
    host.run_tasks();
    assert_eq!(asked(&host, "end"), [json!({ "id": "b" })]);
    // The one that shows stays open.
    assert!(page.screen_actions().is_empty());
    let tree = page.render();
    assert_eq!((title(&tree), &listed(&tree)[0].1), ("旅行の計画", &vec!["旅行の計画"]));
}

#[test]
fn a_chat_that_could_not_be_removed_stays_and_says_why() {
    let (host, answers) = new_host(&[studio()]);
    host.sessions(&[session("m1", "s1", "旅行の計画", 0)]);
    answers.chats("m1", &[chat("a", None, Some("s1"), HOUR)]);
    let why = "セッションを終了できませんでした：応答がありません。";
    answers.set("m1", "end", Err(PluginError::user(why)));
    let page = page(&host, &CHAT);
    press(&page, "削除");
    settle(&host, &page);
    let tree = page.render();
    assert!(has_text(&tree, why));
    assert_eq!(talks_with(&tree), Some(("m1", "s1")));
    assert!(!button(&tree, "削除").disabled);
}
