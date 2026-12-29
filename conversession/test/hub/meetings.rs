// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The list of meetings, and what the page shows when it is opened.

use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::hub::HubPlugin;
use gasho_plugin::tree::{Part, SplitNarrow, Target, Tone};
use gasho_plugin_conversession::ConversessionHub;
use serde_json::{Value, json};

use crate::common::*;

fn seconds(n: u64) -> Duration {
    Duration::from_secs(n)
}

#[test]
fn the_meetings_of_all_working_servers_are_in_one_list_by_day_the_newest_first() {
    let (host, answers) = new_host(&[studio(), laptop()]);
    answers.meetings(
        "m1",
        &[
            meeting("a", "今朝の相談", 3 * HOUR),
            meeting("b", "夜の相談", 13 * HOUR),
            meeting("c", "一昨日の相談", 37 * HOUR),
        ],
    );
    answers.meetings(
        "m2",
        &[
            going_on(meeting("d", "いまの相談", MINUTE), false),
            going_on(meeting("e", "零時すぎの相談", 11 * HOUR), true),
        ],
    );
    let page = page(&host, &[("new", "1")]);
    let tree = page.render();
    let days = [
        ("今日", vec!["いまの相談", "今朝の相談", "零時すぎの相談"]),
        ("昨日", vec!["夜の相談"]),
        ("それより前", vec!["一昨日の相談"]),
    ];
    assert_eq!(listed(&tree), days);
    let rows: Vec<_> = parts(&tree)
        .into_iter()
        .filter_map(|p| match p {
            Part::Row(r) => Some((&*r.title, r.icon.clone().unwrap(), opens(r.press.as_ref().unwrap()))),
            _ => None,
        })
        .collect();
    let states: Vec<_> = rows
        .iter()
        .map(|(_, i, _)| (i.label.as_deref().unwrap(), i.tone))
        .collect();
    assert_eq!(
        states[..3],
        [
            ("進行中", Tone::Success),
            ("終了", Tone::Neutral),
            ("一時停止中", Tone::Warning)
        ]
    );
    assert_eq!(rows[0].2, params_of(&[("machine", "m2"), ("meeting", "d")]));

    // For a person in London, whose day began nine hours later.
    page.change(|c| c.app.utc_offset = 0);
    let tree = page.render();
    assert_eq!(listed(&tree)[0], ("今日", vec!["いまの相談", "今朝の相談"]));
}

#[test]
fn the_list_says_of_which_repository_a_meeting_is() {
    let (host, answers) = new_host(&[studio()]);
    let mut of_one = meeting("a", "決済の直し方", HOUR);
    of_one["repository"] = "/work/shop".into();
    answers.meetings("m1", &[of_one, meeting("b", "名前の相談", 2 * HOUR)]);
    let tree = page(&host, &[("new", "1")]).render();
    let rows = parts(&tree).into_iter().filter_map(|p| match p {
        Part::Row(r) => Some((&*r.title, r.subtitle.as_deref())),
        _ => None,
    });
    let rows: Vec<_> = rows.collect();
    assert_eq!(rows, [("決済の直し方", Some("shop")), ("名前の相談", None)]);
}

#[test]
fn the_list_is_drawn_again_when_another_day_begins() {
    let (host, answers) = new_host(&[studio()]);
    answers.meetings("m1", &[meeting("a", "今朝の相談", 3 * HOUR)]);
    let page = page(&host, &[("new", "1")]);
    assert_eq!(listed(&page.render())[0].0, "今日");
    page.change(|c| c.app.visible = false);
    let drawn = host.invalidated().len();
    host.advance(seconds(12 * 3600 + 1));
    assert_eq!(host.invalidated().len(), drawn + 1);
    assert_eq!(listed(&page.render())[0].0, "昨日");
}

#[test]
fn a_working_server_that_cannot_be_read_says_why_and_the_others_stay() {
    let (host, answers) = new_host(&[studio(), laptop()]);
    answers.meetings("m1", &[meeting("a", "相談", HOUR)]);
    answers.set("m2", "list", Err(PluginError::user("会議を読めませんでした。")));
    let page = page(&host, &[("new", "1")]);
    let tree = page.render();
    assert_eq!(listed(&tree), [("今日", vec!["相談"])]);
    assert!(texts(&tree).contains(&"laptop：会議を読めませんでした。"));

    // It could be read before: its meetings stay, with why they are not newer.
    answers.meetings("m2", &[meeting("b", "別の相談", 2 * HOUR)]);
    host.advance(seconds(8));
    assert_eq!(listed(&page.render()), [("今日", vec!["相談", "別の相談"])]);
    answers.set("m2", "list", Err(PluginError::user("つながりません。")));
    host.advance(seconds(8));
    let tree = page.render();
    assert_eq!(listed(&tree), [("今日", vec!["相談", "別の相談"])]);
    assert!(texts(&tree).contains(&"laptop：つながりません。"));
}

#[test]
fn a_working_server_that_is_offline_or_has_not_the_plugin_is_not_asked() {
    let (mut off, mut without) = (laptop(), server("m3", "mini"));
    off.online = false;
    without.plugin_version = None;
    let (host, _) = new_host(&[studio(), off, without]);
    let page = page(&host, &[]);
    let asked: Vec<_> = host.daemon_calls().into_iter().map(|c| (c.machine, c.method)).collect();
    // The list, and what the form of a new meeting offers.
    assert_eq!(asked, ["list", "repositories"].map(|m| ("m1".to_owned(), m.to_owned())));
    assert!(texts(&page.render()).contains(&"会議はまだありません。"));

    // It is connected again.
    host.working_servers(&[studio(), laptop()]);
    ConversessionHub::changed("machines".into(), None);
    assert!(host.invalidated().contains(&page.instance().to_owned()));
    page.render();
    host.run_tasks();
    assert_eq!(calls(&host, "list").last().unwrap().machine, "m2");
}

#[test]
fn opened_without_choosing_it_shows_the_newest_meeting_once_every_list_was_read() {
    let (host, answers) = new_host(&[studio(), laptop()]);
    answers.meetings("m1", &[meeting("a", "古い相談", 2 * HOUR)]);
    answers.meetings("m2", &[meeting("b", "新しい相談", HOUR)]);
    let page: Page = host.view(context("page", &[]));
    let tree = page.render();
    assert_eq!(title(&tree), "");
    assert!(texts(&tree).contains(&"読み込み中…"));
    host.run_tasks();
    let tree = page.render();
    assert_eq!(title(&tree), "新しい相談");
    let selected: Vec<_> = parts(&tree)
        .into_iter()
        .filter(|p| matches!(p, Part::Row(r) if r.selected && r.title == "新しい相談"))
        .collect();
    assert_eq!(selected.len(), 1);

    // It stays while others become newer, and when it is deleted elsewhere.
    answers.meetings("m1", &[meeting("a", "古い相談", 0)]);
    host.advance(seconds(8));
    assert_eq!(title(&page.render()), "新しい相談");
    answers.meetings("m2", &[]);
    host.advance(seconds(8));
    let missing = "この会議は見つかりません。削除されたか、working server がオフラインです。";
    assert!(texts(&page.render()).contains(&missing));
}

#[test]
fn opened_without_choosing_it_goes_by_what_is_read_now_and_not_by_what_was_kept() {
    let (host, answers) = new_host(&[studio()]);
    answers.meetings("m1", &[meeting("a", "古い相談", 2 * HOUR)]);
    drop(page(&host, &[]));
    answers.meetings(
        "m1",
        &[meeting("a", "古い相談", 2 * HOUR), meeting("b", "新しい相談", HOUR)],
    );
    host.advance(seconds(5));
    let again: Page = host.view(context("page", &[]));
    assert_eq!(title(&again.render()), "");
    host.run_tasks();
    assert_eq!(title(&again.render()), "新しい相談");
}

#[test]
fn without_a_meeting_it_shows_the_form_of_a_new_one() {
    let (host, _) = new_host(&[studio()]);
    let page = page(&host, &[]);
    assert_eq!(title(&page.render()), "新しい会議");
    assert!(form(&page.render()).submits[0].disabled);
}

#[test]
fn the_form_stays_while_another_working_server_connects_and_a_meeting_starts_elsewhere() {
    let (host, answers) = new_host(&[studio()]);
    let page = page(&host, &[]);
    let is_form = || title(&page.render()) == "新しい会議";
    assert!(is_form());
    answers.meetings("m2", &[meeting("b", "別の相談", HOUR)]);
    host.working_servers(&[studio(), laptop()]);
    ConversessionHub::changed("machines".into(), None);
    assert!(is_form());
    host.run_tasks();
    assert!(is_form());
    answers.meetings("m1", &[meeting("a", "相談", 0)]);
    host.advance(seconds(8));
    assert!(is_form());
    assert_eq!(listed(&page.render()), [("今日", vec!["相談", "別の相談"])]);
}

#[test]
fn a_link_opens_its_meeting_or_says_that_it_is_not_there() {
    let (host, answers) = new_host(&[studio(), laptop()]);
    answers.meetings("m1", &[meeting("a", "相談", HOUR), meeting("b", "別の相談", 2 * HOUR)]);
    let page: Page = host.view(context("page", &[("machine", "m1"), ("meeting", "b")]));
    assert!(texts(&page.render()).contains(&"読み込み中…"));
    host.run_tasks();
    assert_eq!(title(&page.render()), "別の相談");
    let missing = "この会議は見つかりません。削除されたか、working server がオフラインです。";
    for (machine, id) in [("m1", "gone"), ("m2", "b"), ("m9", "b")] {
        page.change(|c| c.params = params_of(&[("machine", machine), ("meeting", id)]));
        assert!(texts(&page.render()).contains(&missing), "{machine} {id}");
    }
}

#[test]
fn a_narrow_screen_shows_the_newest_meeting_or_the_list_when_asked_for() {
    let (host, answers) = new_host(&[studio()]);
    answers.meetings("m1", &[meeting("a", "相談", HOUR)]);
    let page = page(&host, &[]);
    page.change(|c| c.app.narrow = true);
    let narrow = |page: &Page| {
        let tree = page.render();
        let split = parts(&tree).into_iter().find_map(|p| match p {
            Part::Split(s) => Some((s.narrow, s.side_first, s.side_width, s.main_width)),
            _ => None,
        });
        let back = tree.header.as_ref().map(|h| h.back.clone());
        (split.unwrap(), back)
    };
    let side = |narrow| (narrow, true, Some(288), None);
    // Opened without choosing: the newest, as on a wide one.
    let list = Target::page("conversession").param("list", "1");
    assert_eq!(narrow(&page), (side(SplitNarrow::MainOnly), Some(Some(list.clone()))));
    page.change(|c| c.params = params_of(&[("list", "1")]));
    assert_eq!(narrow(&page), (side(SplitNarrow::SideOnly), None));
    for params in [&[("new", "1")][..], &[("machine", "m1"), ("meeting", "a")]] {
        page.change(|c| c.params = params_of(params));
        assert_eq!(narrow(&page), (side(SplitNarrow::MainOnly), Some(Some(list.clone()))));
    }

    // On a wider one, both always show: there is no way back. The page is as wide as the window less Gasho's sidebar.
    page.change(|c| c.app.narrow = false);
    let (split, back) = narrow(&page);
    assert_eq!((split.3, back), (Some(160), Some(None)));
}

#[test]
fn five_hundred_meetings_are_shown() {
    let (host, answers) = new_host(&[studio(), laptop()]);
    let many = |of: &str| -> Vec<Value> {
        (0..500i64)
            .map(|n| {
                meeting(
                    &format!("{of}-{n}"),
                    &format!("{} {of} {n}", "議題".repeat(200)),
                    n * HOUR,
                )
            })
            .collect()
    };
    answers.meetings("m1", &many("a"));
    answers.meetings("m2", &many("b"));
    // `render` panics past a limit of the host.
    let tree = page(&host, &[]).render();
    let shown: usize = listed(&tree).iter().map(|(_, meetings)| meetings.len()).sum();
    assert_eq!(shown, 1000);
}

#[test]
fn many_pages_ask_once_and_none_asks_once_nobody_can_see_one() {
    let (host, answers) = new_host(&[studio()]);
    answers.meetings("m1", &[meeting("a", "相談", HOUR)]);
    let pages: Vec<Page> = (0..5).map(|_| host.view(context("page", &[]))).collect();
    let draw = || pages.iter().for_each(|p| drop(p.render()));
    draw();
    host.run_tasks();
    draw();
    assert_eq!(calls(&host, "list").len(), 1);
    host.advance(seconds(8));
    draw();
    assert_eq!(calls(&host, "list").len(), 2);

    for page in &pages[1..] {
        page.change(|c| c.app.visible = false);
    }
    host.advance(seconds(8));
    assert_eq!(calls(&host, "list").len(), 3);
    pages[0].change(|c| c.app.visible = false);
    host.advance(seconds(600));
    assert_eq!(calls(&host, "list").len(), 3);
    // Seen again: what is there is too old.
    pages[0].change(|c| c.app.visible = true);
    host.run_tasks();
    assert_eq!(calls(&host, "list").len(), 4);
    drop(pages);
    host.advance(seconds(600));
    assert_eq!(calls(&host, "list").len(), 4);
    assert_eq!(host.pending_tasks(), 0);
}

#[test]
fn an_answer_of_a_newer_daemon_part_is_read_too() {
    let (host, answers) = new_host(&[studio()]);
    let mut new = meeting("a", "相談", HOUR);
    new["colour"] = json!("blue");
    answers.set(
        "m1",
        "list",
        Ok(json!({ "meetings": [new], "activeMeetingId": null, "more": 1 })),
    );
    assert_eq!(title(&page(&host, &[]).render()), "相談");
}
