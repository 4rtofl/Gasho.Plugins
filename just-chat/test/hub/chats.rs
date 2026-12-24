// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The list of chats, and what the page shows when it is opened.

use gasho_plugin::PluginError;
use gasho_plugin::hub::HubPlugin;
use gasho_plugin::tree::{Part, SplitNarrow, Target};
use gasho_plugin_just_chat::JustChatHub;
use serde_json::json;

use crate::common::*;

const MISSING: &str = "このチャットは見つかりません。削除されたか、その working server がオフラインです。";

fn narrow_side(tree: &gasho_plugin::tree::WitTree) -> SplitNarrow {
    let split = parts(tree).into_iter().find_map(|p| match p {
        Part::Split(s) => Some(s.narrow),
        _ => None,
    });
    split.expect("the list beside what is open")
}

#[test]
fn the_chats_of_all_working_servers_are_in_one_list_by_the_day_they_were_used_last() {
    let (host, answers) = new_host(&[studio(), laptop()]);
    host.sessions(&[
        session("m1", "s1", "旅行の計画", 3 * HOUR),
        session("m2", "s1", "別の話", MINUTE),
    ]);
    let codex = with(chat("c", Some("昨夜の話"), None, 13 * HOUR), "agent", "codex");
    answers.chats("m1", &[chat("a", None, Some("s1"), 90 * HOUR), codex]);
    let gemini = with(chat("e", None, None, 37 * HOUR), "agent", "antigravity");
    answers.chats("m2", &[chat("d", Some("献立"), Some("gone"), 11 * HOUR), gemini]);
    let page = page(&host, &[("new", "1")]);
    let tree = page.render();
    let days = [
        ("今日", vec!["旅行の計画", "献立"]),
        ("昨日", vec!["昨夜の話"]),
        ("それより前", vec!["新しいチャット"]),
    ];
    assert_eq!(listed(&tree), days);
    let rows: Vec<_> = parts(&tree)
        .into_iter()
        .filter_map(|p| match p {
            Part::Row(r) => Some((r.icon.clone().unwrap(), opens(r.press.as_ref().unwrap()), r.selected)),
            _ => None,
        })
        .collect();
    let marks: Vec<_> = rows
        .iter()
        .map(|(i, ..)| (&*i.name, i.label.as_deref().unwrap()))
        .collect();
    let claude = ("claude", "Claude Code");
    assert_eq!(
        marks,
        [claude, claude, ("codex", "Codex"), ("antigravity", "Antigravity")]
    );
    assert_eq!(rows[1].1, params_of(&[("machine", "m2"), ("chat", "d")]));
    assert!(rows.iter().all(|r| !r.2));

    // For a person in London, whose day began nine hours later.
    page.change(|c| c.app.utc_offset = 0);
    assert_eq!(listed(&page.render())[0], ("今日", vec!["旅行の計画"]));
}

#[test]
fn the_list_is_drawn_again_when_another_day_begins() {
    let (host, answers) = new_host(&[studio()]);
    answers.chats("m1", &[chat("a", Some("相談"), None, MINUTE)]);
    let page = page(&host, &[("new", "1")]);
    assert_eq!(listed(&page.render())[0].0, "今日");
    let before = host.invalidated().len();
    host.advance(seconds(12 * 3600));
    assert!(host.invalidated().len() > before);
    assert_eq!(listed(&page.render())[0].0, "昨日");
}

#[test]
fn a_working_server_whose_chats_could_not_be_read_says_why() {
    let mut off = server("m3", "pi");
    off.online = false;
    let mut old = server("m4", "old");
    old.profiles.clear();
    let (host, answers) = new_host(&[studio(), laptop(), off, old]);
    answers.chats("m1", &[chat("a", Some("相談"), None, 0)]);
    answers.set("m2", "list", Err(PluginError::user("chats.json を読めません。")));
    let page = page(&host, &[("new", "1")]);
    let tree = page.render();
    assert!(has_text(&tree, "laptop：chats.json を読めません。"));
    assert_eq!(listed(&tree), [("今日", vec!["相談"])]);
    assert!(
        calls(&host, "list")
            .iter()
            .all(|c| c.machine == "m1" || c.machine == "m2")
    );
}

#[test]
fn opened_without_choosing_it_shows_the_chat_used_last_and_keeps_it() {
    let (host, answers) = new_host(&[studio(), laptop()]);
    let trip = |ago| session("m1", "s1", "旅行の計画", ago);
    let menu = |ago| session("m2", "s2", "献立", ago);
    host.sessions(&[trip(MINUTE), menu(HOUR)]);
    answers.chats("m1", &[chat("a", None, Some("s1"), HOUR)]);
    answers.chats("m2", &[chat("b", None, Some("s2"), HOUR)]);
    let page = page(&host, &[]);
    let tree = page.render();
    assert_eq!(title(&tree), "旅行の計画");
    assert_eq!(
        tree.header.as_ref().unwrap().subtitle.as_deref(),
        Some("studio · Claude Code")
    );
    assert_eq!(talks_with(&tree), Some(("m1", "s1")));
    let selected: Vec<_> = parts(&tree)
        .into_iter()
        .filter_map(|p| match p {
            Part::Row(r) if r.selected => Some(&*r.title),
            _ => None,
        })
        .collect();
    assert_eq!(selected, ["旅行の計画"]);

    // The other one is used later.
    list_sessions(&host, &[trip(MINUTE), menu(0)]);
    let tree = page.render();
    assert_eq!(listed(&tree)[0].1, ["献立", "旅行の計画"]);
    assert_eq!(title(&tree), "旅行の計画");

    // Until the person opens something else.
    go(&host, &page, &[("machine", "m1"), ("chat", "a")]);
    go(&host, &page, &[]);
    assert_eq!(title(&page.render()), "献立");
}

#[test]
fn it_opens_no_other_chat_by_itself_while_the_one_it_opened_is_away() {
    let (host, answers) = new_host(&[studio(), laptop()]);
    host.sessions(&[session("m1", "s1", "旅行の計画", 0)]);
    let trip = chat("a", None, Some("s1"), HOUR);
    answers.chats("m1", std::slice::from_ref(&trip));
    answers.chats("m2", &[chat("b", Some("献立"), None, HOUR)]);
    let page = page(&host, &[]);
    let servers = |online| {
        let studio = gasho_plugin::daemons::WorkingServer { online, ..studio() };
        host.working_servers(&[studio, laptop()]);
        JustChatHub::changed("machines".into(), None);
        settle(&host, &page);
    };
    servers(false);
    assert!(has_text(&page.render(), MISSING));
    servers(true);
    assert_eq!(title(&page.render()), "旅行の計画");

    // Another screen removed it.
    answers.chats("m1", &[]);
    host.advance(seconds(10));
    assert!(has_text(&page.render(), MISSING));
}

#[test]
fn a_link_opens_its_chat_or_says_that_there_is_none() {
    let (host, answers) = new_host(&[studio()]);
    host.sessions(&[session("m1", "s1", "旅行の計画", 0), session("m1", "s2", "献立", HOUR)]);
    answers.chats(
        "m1",
        &[chat("a", None, Some("s1"), HOUR), chat("b", None, Some("s2"), HOUR)],
    );
    let first: Page = host.view(context("page", &[("machine", "m1"), ("chat", "b")]));
    assert!(has_text(&first.render(), "読み込み中…"));
    settle(&host, &first);
    assert_eq!(title(&first.render()), "献立");
    for gone in [[("machine", "m1"), ("chat", "x")], [("machine", "m9"), ("chat", "a")]] {
        go(&host, &first, &gone);
        assert!(has_text(&first.render(), MISSING));
        // Also while the list is read again.
        host.advance(seconds(10));
        assert!(has_text(&first.render(), MISSING));
    }
    go(&host, &first, &[("new", "1")]);
    assert!(has_button(&first.render(), "Claude でチャットを始める"));
}

#[test]
fn a_chat_that_was_just_made_elsewhere_is_waited_for() {
    let (host, answers) = new_host(&[studio()]);
    let before = page(&host, &[("new", "1")]);
    drop(before);
    host.run_tasks();
    host.advance(seconds(20));
    answers.chats("m1", &[chat("a", Some("相談"), None, 0)]);
    let page: Page = host.view(context("page", &[("machine", "m1"), ("chat", "a")]));
    // The list kept from before does not have it.
    assert!(!has_text(&page.render(), MISSING));
    settle(&host, &page);
    assert_eq!(title(&page.render()), "相談");
}

#[test]
fn without_chats_it_shows_the_first_screen_until_there_is_one() {
    let (host, answers) = new_host(&[studio()]);
    let page = page(&host, &[]);
    let tree = page.render();
    assert!(has_text(&tree, "チャットはまだありません。"));
    assert!(has_button(&tree, "Claude でチャットを始める"));
    let new = button(&tree, "新しいチャット");
    assert_eq!(opens(&new.press), params_of(&[("new", "1")]));
    // One of a working server that connects later opens, and stays.
    answers.chats("m2", &[chat("b", Some("献立"), None, HOUR)]);
    host.working_servers(&[studio(), laptop()]);
    JustChatHub::changed("machines".into(), None);
    settle(&host, &page);
    assert_eq!(title(&page.render()), "献立");
    answers.chats("m1", &[chat("a", Some("相談"), None, 0)]);
    host.advance(seconds(10));
    let tree = page.render();
    assert_eq!(listed(&tree)[0].1, ["相談", "献立"]);
    assert_eq!(title(&tree), "献立");
}

#[test]
fn the_first_screen_stays_when_the_person_asked_for_it_or_started_a_chat_there() {
    for params in [&[("new", "1")][..], &[]] {
        let (host, answers) = new_host(&[studio()]);
        answers.set("m1", "start", Err(PluginError::user("claude が見つかりません。")));
        let page = page(&host, params);
        if params.is_empty() {
            press(&page, "Claude でチャットを始める");
        }
        answers.chats("m1", &[chat("a", Some("相談"), None, 0)]);
        for _ in 0..2 {
            host.advance(seconds(10));
            let tree = page.render();
            assert_eq!(listed(&tree)[0].1, ["相談"]);
            assert!(has_button(&tree, "Claude でチャットを始める"));
            assert_eq!(has_text(&tree, "claude が見つかりません。"), params.is_empty());
        }
        drop(page);
        host.run_tasks();
    }
}

/// The page is as wide as the window less Gasho's sidebar: on an upright iPad, there is no way back and no list otherwise.
#[test]
fn both_parts_always_show_on_a_screen_that_is_not_narrow() {
    let (host, answers) = new_host(&[studio()]);
    answers.chats("m1", &[chat("a", Some("相談"), None, 0)]);
    let page = page(&host, &[]);
    let least = |page: &Page| {
        let tree = page.render();
        let mut splits = parts(&tree).into_iter().filter_map(|p| match p {
            Part::Split(s) => Some(s.main_width),
            _ => None,
        });
        (splits.next().unwrap(), tree.header.as_ref().unwrap().back.is_some())
    };
    assert_eq!(least(&page), (Some(160), false));
    page.change(|c| c.app.narrow = true);
    assert_eq!(least(&page), (None, true));
}

#[test]
fn a_narrow_screen_shows_what_is_open_or_the_list() {
    let (host, answers) = new_host(&[studio()]);
    answers.chats("m1", &[chat("a", Some("相談"), Some("gone"), 0)]);
    answers.set("m1", "reopen", Err(PluginError::user("会話の記録がありません。")));
    let mut narrow = context("page", &[("list", "1")]);
    narrow.app.narrow = true;
    let page: Page = host.view(narrow);
    settle(&host, &page);
    let tree = page.render();
    assert_eq!(narrow_side(&tree), SplitNarrow::SideOnly);
    assert!(tree.header.is_none());
    // Nothing is opened behind it.
    assert!(calls(&host, "reopen").is_empty());

    go(&host, &page, &[]);
    let tree = page.render();
    assert_eq!((narrow_side(&tree), title(&tree)), (SplitNarrow::MainOnly, "相談"));
    let back = tree.header.as_ref().unwrap().back.clone().unwrap();
    let Target::Page(back) = back else {
        panic!("it goes to no page")
    };
    assert_eq!(back.params, params_of(&[("list", "1")]));
    for params in [[("new", "1")], [("chat", "x")]] {
        go(&host, &page, &params);
        let tree = page.render();
        assert_eq!(narrow_side(&tree), SplitNarrow::MainOnly);
        assert!(tree.header.as_ref().unwrap().back.is_some());
    }
}

#[test]
fn a_chat_from_a_later_version_shows_still() {
    let (host, answers) = new_host(&[studio()]);
    let later = with(chat("a", Some("相談"), None, 0), "agent", "other");
    answers.chats("m1", &[with(later, "more", json!({ "x": 1 }))]);
    let page = page(&host, &[("new", "1")]);
    assert_eq!(listed(&page.render())[0].1, ["相談"]);
}
