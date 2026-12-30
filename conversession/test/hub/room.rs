// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! One meeting: how it stands, its log and minutes, and what the person does in it.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::hub::HubPlugin;
use gasho_plugin::testing::FakeHost;
use gasho_plugin::tree::{
    Align, Button, EventValue, FieldKind, FieldValue, Form, Part, Press, SubmitOn, TimeFormat, Tone, UiEvent, WitTree,
    action,
};
use gasho_plugin::view::ScreenAction;
use gasho_plugin_conversession::ConversessionHub;
use serde_json::{Value, json};

use crate::common::*;

const LINK: [(&str, &str); 2] = [("machine", "m1"), ("meeting", "a")];

fn millis(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// The page of the meeting "a", of which `get` tells this.
fn room(meeting: Value) -> (FakeHost, Answers, Page) {
    let (host, answers) = new_host(&[studio()]);
    answers.meetings("m1", &[going_on(crate::common::meeting("a", "相談", MINUTE), false)]);
    answers.set("m1", "get", Ok(meeting));
    let page = page(&host, &LINK);
    page.render();
    host.run_tasks();
    (host, answers, page)
}

/// Closes the page: what was read for it is not of the next host of the test.
fn close(host: &FakeHost, page: Page) {
    drop(page);
    host.run_tasks();
}

fn shown(other: Value) -> WitTree {
    let (host, _, page) = room(told(other));
    let tree = page.render();
    close(&host, page);
    tree
}

fn params(host: &FakeHost, method: &str) -> Vec<Value> {
    let calls = calls(host, method).into_iter();
    calls.map(|c| serde_json::from_str(&c.params).unwrap()).collect()
}

fn callouts(tree: &WitTree) -> Vec<(Tone, &str, Vec<&str>)> {
    let label = |id: &u32| match &tree.nodes[*id as usize].part {
        Part::Button(b) => &*b.label,
        other => panic!("{other:?}"),
    };
    let all = parts(tree).into_iter();
    all.filter_map(|p| match p {
        Part::Callout(c) => Some((
            c.tone,
            c.body.as_deref().unwrap(),
            c.actions.iter().map(label).collect(),
        )),
        _ => None,
    })
    .collect()
}

/// The buttons of the head: a label, or a tooltip.
fn head(tree: &WitTree) -> Vec<&Button> {
    let actions = tree.header.iter().flat_map(|h| &h.actions);
    let button = |id: &u32| match &tree.nodes[*id as usize].part {
        Part::Button(b) => b,
        other => panic!("{other:?}"),
    };
    actions.map(button).collect()
}

fn labels<'t>(buttons: &[&'t Button]) -> Vec<&'t str> {
    let name = |b: &&'t Button| match &*b.label {
        "" => b.tooltip.as_deref().unwrap(),
        label => label,
    };
    buttons.iter().map(name).collect()
}

fn badges(tree: &WitTree) -> Vec<&str> {
    let all = parts(tree).into_iter();
    all.filter_map(|p| match p {
        Part::Badge(b) => Some(&*b.label),
        _ => None,
    })
    .collect()
}

/// The entries of the log that are shown, by their keys.
fn entries(tree: &WitTree) -> Vec<i64> {
    let keys = below(tree, tree.nodes.len() as u32 - 1).into_iter();
    keys.filter_map(|i| {
        let key = tree.nodes[i as usize].key.as_deref()?;
        key.strip_prefix("entry-")?.parse().ok()
    })
    .collect()
}

fn node<'t>(tree: &'t WitTree, key: &str) -> &'t Part {
    let found = tree.nodes.iter().find(|n| n.key.as_deref() == Some(key));
    &found.unwrap_or_else(|| panic!("no {key}")).part
}

fn say(tree: &WitTree) -> Option<&Form> {
    parts(tree).into_iter().find_map(|p| match p {
        Part::Form(f) => Some(f),
        _ => None,
    })
}

fn draft_key(tree: &WitTree) -> &str {
    let is_field = |p: &Part| matches!(p, Part::Field(_));
    let field = tree.nodes.iter().find(|n| is_field(&n.part)).expect("the field");
    field.key.as_deref().unwrap()
}

fn writing(there_is: bool) -> UiEvent {
    UiEvent {
        value: EventValue::Flag(there_is),
        ..action("writing m1/a")
    }
}

fn sent_text(text: &str) -> UiEvent {
    UiEvent {
        value: EventValue::Form(vec![("text".into(), FieldValue::Text(text.into()))]),
        ..action("send m1/a")
    }
}

// ---- how it stands ----

/// The page of a meeting on this topic.
fn on(topic: &str) -> WitTree {
    let (host, answers) = new_host(&[studio()]);
    answers.meetings("m1", &[going_on(meeting("a", topic, MINUTE), false)]);
    answers.set("m1", "get", Ok(told(json!({ "topic": topic }))));
    let page = page(&host, &LINK);
    let tree = page.render();
    close(&host, page);
    tree
}

/// A topic as it is written with headings and lists.
const LONG_TOPIC: &str =
    "## 何を先に作るか\n\n### 背景\n\n- 人が足りない\n- 期限が近い\n\n### 決めたいこと\n\n1. 順番\n2. 担当";

#[test]
fn the_head_has_the_first_line_of_a_topic_of_many_lines() {
    for (topic, head) in [
        (LONG_TOPIC, "何を先に作るか"),
        ("\n \n# 何を先に作るか\n背景", "何を先に作るか"),
        ("何を先に作るか\r\n\r\n# 背景", "何を先に作るか"),
        ("#\n何を先に作るか", "何を先に作るか"),
    ] {
        assert_eq!(title(&on(topic)), head, "{topic:?}");
    }
}

#[test]
fn the_head_keeps_the_number_a_topic_of_many_lines_begins_with() {
    for topic in ["#12 をどう直すか\n\n## 背景", "## #12 をどう直すか\n\n背景"] {
        assert_eq!(title(&on(topic)), "#12 をどう直すか", "{topic:?}");
    }
}

#[test]
fn the_head_has_a_topic_of_one_line_as_it_is() {
    for topic in ["何を先に作るか", "#12 をどう直すか"] {
        assert_eq!(title(&on(topic)), topic);
    }
}

#[test]
fn the_card_of_the_topic_has_all_its_lines() {
    let tree = on(LONG_TOPIC);
    let Part::Card(card) = node(&tree, "topic") else {
        panic!("the topic is in no card")
    };
    let text = |id: &u32| match &tree.nodes[*id as usize].part {
        Part::Text(t) => &*t.text,
        other => panic!("{other:?}"),
    };
    let shown: Vec<_> = card.children.iter().map(text).collect();
    assert_eq!(shown, ["議題", LONG_TOPIC]);
}

#[test]
fn how_a_meeting_stands_is_said_with_what_can_be_done() {
    let going = ["一時停止", "まとめに入る", "会議を削除"];
    let not_running = |status: &str| json!({ "status": status, "runningSince": null });
    let failed = json!({ "status": "minutes", "runningSince": null, "minutesError": "時間切れ" });
    let cases = [
        (json!({ "status": "opening" }), "最初の一巡", &going[..], true),
        (json!({}), "序盤・残り", &going, true),
        (json!({ "phase": "late" }), "終盤・残り", &going, true),
        (
            json!({ "phase": "mid", "paused": true, "manualPaused": true, "runningSince": null }),
            "中盤・残り 14:00",
            &["再開", "まとめに入る", "会議を削除"],
            true,
        ),
        (not_running("closing"), "ラスト1周", &["一時停止", "会議を削除"], true),
        (not_running("minutes"), "議事録を作成中…", &["会議を削除"], false),
        (failed, "議事録の作成に失敗", &["会議を削除"], false),
        (not_running("finished"), "終了", &["会議を削除"], false),
    ];
    for (other, state, buttons, can_speak) in cases {
        let tree = shown(other);
        assert_eq!(title(&tree), "相談");
        let texts = texts(&tree);
        assert!(texts.contains(&state), "{state}: {texts:?}");
        assert!(texts.contains(&"発言 3 / 80") && texts.contains(&"studio"));
        assert_eq!(labels(&head(&tree)), buttons, "{state}");
        assert_eq!(say(&tree).is_some(), can_speak, "{state}");
    }
}

#[test]
fn the_app_counts_down_the_time_that_is_left() {
    let time = |tree: &WitTree| {
        parts(tree).into_iter().find_map(|p| match p {
            Part::Time(time) => Some((time.at, time.format)),
            _ => None,
        })
    };
    // A minute was used before the four since it goes on.
    let ends = NOW + 10 * MINUTE as u64;
    assert_eq!(time(&shown(json!({}))), Some((ends, TimeFormat::Remaining)));
    assert_eq!(time(&shown(json!({ "runningSince": null }))), None);
}

#[test]
fn why_it_stands_still_is_said() {
    let hand = |source: &str| json!({ "source": source, "updatedAt": NOW });
    let cases = [
        (
            json!({ "paused": true, "manualPaused": true }),
            "一時停止ボタンで停止しています。「再開」を押すか、発言を送ると再開します。",
            vec!["再開"],
        ),
        (
            json!({ "paused": true, "systemPausedReason": "restarted" }),
            "studio が再起動したため一時停止しています。「再開」を押すか、発言を送ると再開します。",
            vec!["再開"],
        ),
        (
            json!({ "paused": true, "handRaised": hand("button") }),
            "挙手中で停止しています。発言を送るか、もう一度「挙手」を押すと再開します。",
            vec!["再開"],
        ),
        (
            json!({ "paused": true, "handRaised": hand("typing") }),
            "入力による自動挙手で停止しています。発言を送るか、入力欄を空にすると再開します。",
            vec!["再開"],
        ),
        (
            json!({ "manualPaused": true, "speakingParticipantIds": ["p1"] }),
            "一時停止を予約しました（生成中の発言が終わると会議とタイマーが止まります…）",
            vec![],
        ),
        (
            json!({ "handRaised": hand("typing"), "speakingParticipantIds": ["p1"] }),
            "挙手中（生成中の発言が終わると会議とタイマーが止まります…）",
            vec![],
        ),
    ];
    for (other, why, buttons) in cases {
        assert_eq!(callouts(&shown(other)), [(Tone::Neutral, why, buttons)]);
    }
    assert_eq!(callouts(&shown(json!({}))), []);
}

#[test]
fn an_ai_that_left_says_why_and_can_be_brought_back() {
    let mut gone = participant("p2", "Codex", 1, 1);
    gone["status"] = "departed".into();
    gone["departedReason"] = "3回続けて失敗しました".into();
    let few = json!({
        "participants": [participant("p1", "Opus", 0, 2), gone], "paused": true, "systemPausedReason": "too_few_ais",
    });
    let (host, answers, page) = room(told(few.clone()));
    let tree = page.render();
    assert_eq!(badges(&tree)[..2], ["◆ Opus 2", "● Codex 1"]);
    assert!(texts(&tree).contains(&"（3回続けて失敗しました）"));
    let why = "参加できる AI が 1 体以下になったため一時停止しています。AI を戻すか、まとめに入ってください。";
    let buttons = vec!["Codex を戻す", "まとめに入る"];
    assert_eq!(callouts(&tree), [(Tone::Warning, why, buttons)]);

    answers.set("m1", "rejoin", Ok(told(json!({}))));
    press(&page, "戻す");
    assert_eq!(params(&host, "rejoin"), [json!({ "id": "a", "participantId": "p2" })]);
    assert_eq!(callouts(&page.render()), []);
    close(&host, page);

    // Over: nobody comes back.
    let mut over = few;
    over["status"] = "finished".into();
    let tree = shown(over);
    assert!(!has_button(&tree, "戻す") && callouts(&tree).is_empty());
}

/// The lines of who looks for what: a question put to the code is long, and goes on in the next lines.
fn searching(tree: &WitTree) -> Vec<&str> {
    let rows = parts(tree).into_iter().filter_map(|p| match p {
        Part::Row(r) if r.icon.as_ref().is_some_and(|i| i.name == "search") => Some(r),
        _ => None,
    });
    rows.inspect(|r| assert!(r.wrap, "{}", r.title))
        .map(|r| &*r.title)
        .collect()
}

#[test]
fn who_searches_the_web_and_what_for_is_said() {
    let mut searches = participant("p1", "Opus", 0, 2);
    searches["researching"] = json!({ "query": "Rust 採用事例", "startedAt": NOW });
    let tree = shown(json!({ "participants": [searches] }));
    assert_eq!(searching(&tree), ["Opus が調べています：Rust 採用事例"]);
}

#[test]
fn it_says_of_which_repository_the_meeting_is_and_who_looks_into_the_code() {
    let mut looks = participant("p1", "Opus", 0, 2);
    looks["researching"] = json!({ "query": "決済の再試行", "inCode": true, "startedAt": NOW });
    let of_one = shown(json!({ "repository": "/work/shop", "participants": [looks] }));
    let of_none = shown(json!({}));
    let repository = |tree: &WitTree| {
        parts(tree).into_iter().find_map(|p| match p {
            Part::Badge(b) if b.icon.as_deref() == Some("folder-git-2") => Some((b.label.clone(), b.tooltip.clone())),
            _ => None,
        })
    };
    assert_eq!(repository(&of_one), Some(("shop".into(), Some("/work/shop".into()))));
    assert_eq!(searching(&of_one), ["Opus がコードを調べています：決済の再試行"]);
    assert_eq!(repository(&of_none), None);
}

#[test]
fn a_meeting_stays_while_its_working_server_is_offline_and_nothing_can_be_done() {
    let (host, _, page) = room(told(json!({})));
    let mut off = studio();
    off.online = false;
    host.working_servers(&[off]);
    ConversessionHub::changed("machines".into(), None);
    let tree = page.render();
    let why = "studio はオフラインです。つながると最新の状態を読み込みます。";
    assert_eq!(callouts(&tree), [(Tone::Danger, why, vec![])]);
    assert_eq!(entries(&tree), [1]);
    assert!(head(&tree).iter().all(|b| b.disabled));
    assert!(say(&tree).unwrap().submits[0].disabled && field(&tree, "text").disabled);
    let read = calls(&host, "get").len();
    host.advance(Duration::from_secs(60));
    assert_eq!(calls(&host, "get").len(), read);

    host.working_servers(&[studio()]);
    ConversessionHub::changed("machines".into(), None);
    page.render();
    host.run_tasks();
    assert_eq!(calls(&host, "get").len(), read + 1);
    assert_eq!(callouts(&page.render()), []);
}

#[test]
fn one_that_cannot_be_read_says_why_and_is_read_again_when_told_to() {
    let (host, answers) = new_host(&[studio()]);
    answers.meetings("m1", &[meeting("a", "相談", HOUR)]);
    answers.set("m1", "get", Err(PluginError::user("会議を読めませんでした。")));
    let page = page(&host, &LINK);
    page.render();
    assert!(texts(&page.render()).contains(&"会議を読めませんでした。"));
    answers.set("m1", "get", Ok(told(json!({}))));
    press(&page, "読み込み直す");
    host.run_tasks();
    assert_eq!(entries(&page.render()), [1]);
}

// ---- the log ----

#[test]
fn the_log_has_what_was_said_in_its_order_and_who_speaks_now() {
    let mut first = ai(1, "p1", "速度が魅力です。");
    first["monologue"] = "保守が心配だな。".into();
    first["sources"] = json!(["https://example.com/a"]);
    let mut last = ai(4, "p2", "移行コストが高いです。");
    last["stage"] = "closing".into();
    let said = json!([
        first,
        { "seq": 2, "at": NOW, "kind": "human", "text": "運用体制も考えてください。" },
        { "seq": 3, "at": NOW, "kind": "system", "text": "Opus が会議に戻りました。" },
        last,
    ]);
    let tree = shown(json!({ "entries": said, "lastSeq": 4, "speakingParticipantIds": ["p1"] }));
    let texts = texts(&tree);
    let from = texts.iter().position(|t| *t == "議題").unwrap();
    let log = [
        "議題",
        "相談",
        "速度が魅力です。",
        "独り言　保守が心配だな。",
        "あなた",
        "運用体制も考えてください。",
        "Opus が会議に戻りました。",
        "移行コストが高いです。",
        "入力中…",
    ];
    assert_eq!(texts[from..], log);
    assert_eq!(badges(&tree)[2..], ["◆ Opus", "● Codex", "まとめ", "◆ Opus"]);
    let opens = |p: &&Part| matches!(p, Part::Link(l) if l.label == "https://example.com/a");
    assert_eq!(parts(&tree).iter().filter(|p| opens(p)).count(), 1);

    let side = |key: &str| match node(&tree, key) {
        Part::Stack(s) => s.align,
        other => panic!("{other:?}"),
    };
    let sides = ["entry-1", "entry-3", "entry-4", "typing-p1"].map(side);
    assert_eq!(sides, [Align::Start, Align::Center, Align::End, Align::Start]);
    assert!(matches!(node(&tree, "entry-2"), Part::Card(c) if c.tone == Tone::Accent));
    assert!(matches!(node(&tree, "log m1/a 0"), Part::Scroll(s) if s.follow_end && s.max_height.is_none()));
    assert!(tree.fill);
}

#[test]
fn a_long_log_shows_the_newest_and_the_others_when_told_to() {
    let said: Vec<_> = (1..=500).map(|n| ai(n, "p1", "発言")).collect();
    let (host, answers, page) = room(told(json!({ "entries": said, "lastSeq": 500 })));
    let shown = |page: &Page| entries(&page.render());
    assert_eq!(shown(&page), (401..=500).collect::<Vec<_>>());

    // One that comes takes no other away.
    answers.set(
        "m1",
        "get",
        Ok(told(json!({ "entries": [ai(501, "p2", "次")], "lastSeq": 501 }))),
    );
    host.advance(millis(1_500));
    assert_eq!(shown(&page), (401..=501).collect::<Vec<_>>());
    for from in [301, 201, 101, 1] {
        press(&page, "前を表示");
        assert_eq!(shown(&page), (from..=501).collect::<Vec<_>>());
    }
    assert!(!has_button(&page.render(), "前を表示"));
}

#[test]
fn a_log_that_is_too_much_for_a_screen_says_so() {
    let long = "あ".repeat(4_000);
    let said: Vec<_> = (1..=1_000).map(|n| ai(n, "p1", &long)).collect();
    let (_host, _, page) = room(told(json!({ "entries": said, "lastSeq": 1_000 })));
    for _ in 0..3 {
        if has_button(&page.render(), "前を表示") {
            press(&page, "前を表示");
        }
    }
    // `render` panics past a limit of the host.
    let tree = page.render();
    assert_eq!(entries(&tree).last(), Some(&1_000));
    assert!(texts(&tree).contains(&"これより前の発言は、量が多いため、ここには出せません。"));
}

#[test]
fn only_what_came_since_is_read() {
    let (host, answers, page) = room(told(json!({})));
    answers.set(
        "m1",
        "get",
        Ok(told(json!({ "entries": [ai(2, "p2", "つぎに")], "lastSeq": 2 }))),
    );
    host.advance(millis(1_500));
    assert_eq!(entries(&page.render()), [1, 2]);
    answers.set("m1", "get", Ok(told(json!({ "entries": [], "lastSeq": 2 }))));
    host.advance(millis(1_500));
    assert_eq!(entries(&page.render()), [1, 2]);
    let after = |n: i64| json!({ "id": "a", "afterSeq": n });
    assert_eq!(params(&host, "get"), [after(0), after(1), after(2)]);
}

#[test]
fn a_finished_meeting_is_read_as_seldom_as_the_list_and_one_nobody_sees_not_at_all() {
    let (host, _, page) = room(told(json!({ "status": "finished", "runningSince": null })));
    host.advance(millis(7_900));
    assert_eq!(calls(&host, "get").len(), 1);
    host.advance(millis(200));
    assert_eq!(calls(&host, "get").len(), 2);
    page.change(|c| c.app.visible = false);
    host.advance(Duration::from_secs(60));
    assert_eq!(calls(&host, "get").len(), 2);
}

#[test]
fn a_meeting_opened_by_a_link_or_just_started_is_reading_until_it_is_there() {
    let missing = "この会議は見つかりません。削除されたか、working server がオフラインです。";
    let is_reading = |page: &Page| {
        let tree = page.render();
        let texts = texts(&tree);
        texts.contains(&"読み込み中…") && !texts.contains(&missing)
    };
    let (host, answers) = new_host(&[studio()]);
    answers.meetings("m1", &[meeting("b", "前の相談", HOUR)]);
    answers.set("m1", "start", Ok(told(json!({}))));
    let new = page(&host, &[("new", "1")]);
    answers.meetings("m1", &[meeting("a", "相談", 0), meeting("b", "前の相談", HOUR)]);
    new.handle(sent(&new, "相談", "15", "80")).unwrap();
    new.change(|c| c.params = params_of(&LINK));
    // The list, then the meeting: what is asked for is answered when the tasks run.
    for _ in 0..2 {
        assert!(is_reading(&new));
        host.run_tasks();
    }
    assert_eq!(entries(&new.render()), [1]);
    close(&host, new);

    let (host, answers) = new_host(&[laptop()]);
    answers.meetings("m2", &[meeting("a", "相談", 0)]);
    let opened: Page = host.view(context("page", &[("machine", "m2"), ("meeting", "a")]));
    for _ in 0..2 {
        assert!(is_reading(&opened));
        host.run_tasks();
    }
    assert_eq!(entries(&opened.render()), [1]);
}

// ---- what the person says ----

#[test]
fn writing_raises_the_hand_and_emptying_the_field_lowers_it() {
    let (host, answers, page) = room(told(json!({})));
    let raised = told(json!({ "paused": true, "handRaised": { "source": "typing", "updatedAt": NOW } }));
    answers.set("m1", "handRaise", Ok(raised));
    assert!(say(&page.render()).unwrap().submits[0].disabled);
    page.handle(writing(true)).unwrap();
    let up = json!({ "id": "a", "raised": true, "source": "typing" });
    assert_eq!(params(&host, "handRaise"), std::slice::from_ref(&up));
    let tree = page.render();
    assert_eq!(button(&tree, "挙手").pressed, Some(true));
    assert!(!say(&tree).unwrap().submits[0].disabled);

    // Told again and again, however long it is written: the daemon part lowers one it hears nothing of for 30 seconds.
    host.advance(Duration::from_secs(80));
    assert_eq!(params(&host, "handRaise"), vec![up; 9]);

    answers.set("m1", "handRaise", Ok(told(json!({}))));
    page.handle(writing(false)).unwrap();
    let down = json!({ "id": "a", "raised": false, "source": "typing" });
    assert_eq!(params(&host, "handRaise").last(), Some(&down));
    let tree = page.render();
    assert_eq!(button(&tree, "挙手").pressed, Some(false));
    assert!(say(&tree).unwrap().submits[0].disabled);
    host.advance(Duration::from_secs(80));
    assert_eq!(calls(&host, "handRaise").len(), 10);
}

#[test]
fn a_page_that_is_gone_holds_no_hand_up() {
    let (host, answers, page) = room(told(json!({})));
    answers.set("m1", "handRaise", Ok(told(json!({}))));
    page.handle(writing(true)).unwrap();
    // Another meeting is opened.
    page.change(|c| c.params = params_of(&[("new", "1")]));
    page.render();
    host.advance(Duration::from_secs(60));
    assert_eq!(calls(&host, "handRaise").len(), 1);

    page.change(|c| c.params = params_of(&LINK));
    page.render();
    page.handle(writing(true)).unwrap();
    drop(page);
    host.advance(Duration::from_secs(60));
    assert_eq!(calls(&host, "handRaise").len(), 2);
    assert_eq!(host.pending_tasks(), 0);
}

#[test]
fn a_page_behind_another_tab_keeps_its_hand_up() {
    let (host, answers, page) = room(told(json!({})));
    answers.set("m1", "handRaise", Ok(told(json!({}))));
    page.handle(writing(true)).unwrap();
    page.change(|c| c.app.visible = false);
    host.advance(Duration::from_secs(30));
    assert_eq!(calls(&host, "handRaise").len(), 4);
}

/// A page that was loaded again, or whose tab a phone threw away: Gasho keeps it for some minutes, only not seen.
#[test]
fn a_page_nobody_sees_lets_go_of_its_hand_once_the_meeting_goes_on_elsewhere() {
    let up = json!({ "id": "a", "raised": true, "source": "typing" });
    let down = json!({ "id": "a", "raised": false, "source": "typing" });
    for is_seen_until_later in [true, false] {
        let (host, answers, old) = room(told(json!({})));
        answers.set("m1", "handRaise", Ok(told(json!({}))));
        answers.set("m1", "send", Ok(told(json!({}))));
        old.handle(writing(true)).unwrap();
        if !is_seen_until_later {
            old.change(|c| c.app.visible = false);
        }
        let new = page(&host, &LINK);
        if is_seen_until_later {
            // Gasho finds out some seconds later.
            old.change(|c| c.app.visible = false);
        }
        host.run_tasks();
        assert_eq!(params(&host, "handRaise"), [up.clone(), down.clone()]);
        new.handle(sent_text("続けましょう")).unwrap();
        host.advance(Duration::from_secs(60));
        assert_eq!(calls(&host, "handRaise").len(), 2);

        // It was only behind the other one, and what was being written there still is.
        old.change(|c| c.app.visible = true);
        host.run_tasks();
        assert_eq!(params(&host, "handRaise").last(), Some(&up));
        host.advance(Duration::from_secs(20));
        assert_eq!(calls(&host, "handRaise").len(), 5);
        close(&host, old);
        close(&host, new);
    }
}

#[test]
fn what_was_sent_from_a_page_loaded_again_is_not_held_up_by_the_one_before_it() {
    let (host, answers, old) = room(told(json!({})));
    answers.set("m1", "handRaise", Ok(told(json!({}))));
    answers.set("m1", "send", Ok(told(json!({}))));
    old.handle(writing(true)).unwrap();
    let new = page(&host, &LINK);
    host.advance(Duration::from_secs(8));
    new.handle(sent_text("続けましょう")).unwrap();
    // Gasho has not found out yet that nobody sees the old one.
    host.advance(Duration::from_secs(9));
    assert_eq!(calls(&host, "handRaise").len(), 1);
    // One that still shows, in a window beside it, holds its hand up again after that.
    host.advance(Duration::from_secs(15));
    assert_eq!(calls(&host, "handRaise").len(), 2);
    close(&host, old);
}

#[test]
fn a_hand_raised_after_the_other_page_was_used_stays_until_that_is_used_again() {
    let (host, answers, first) = room(told(json!({})));
    let second = page(&host, &LINK);
    answers.set("m1", "handRaise", Ok(told(json!({}))));
    answers.set("m1", "resume", Ok(told(json!({ "manualPaused": false }))));
    first.handle(writing(true)).unwrap();
    first.change(|c| c.app.visible = false);
    host.advance(Duration::from_secs(20));
    assert_eq!(calls(&host, "handRaise").len(), 3);
    second.handle(action("resume m1/a")).unwrap();
    host.run_tasks();
    let told = calls(&host, "handRaise").len();
    host.advance(Duration::from_secs(60));
    assert_eq!(calls(&host, "handRaise").len(), told);
}

#[test]
fn going_on_writing_after_the_meeting_was_resumed_raises_the_hand_again() {
    let (host, answers, page) = room(told(json!({ "paused": true, "manualPaused": true })));
    answers.set(
        "m1",
        "handRaise",
        Ok(told(json!({ "paused": true, "manualPaused": true }))),
    );
    answers.set("m1", "resume", Ok(told(json!({}))));
    page.handle(writing(true)).unwrap();
    press(&page, "再開");
    host.advance(Duration::from_secs(20));
    assert_eq!(calls(&host, "handRaise").len(), 1);
    let more = UiEvent {
        value: EventValue::Text("書きかけの続き".into()),
        ..action("written")
    };
    page.handle(more).unwrap();
    assert_eq!(calls(&host, "handRaise").len(), 2);
}

#[test]
fn the_button_raises_the_hand_and_lowers_it() {
    let (host, answers, page) = room(told(json!({})));
    let raised = told(json!({ "paused": true, "handRaised": { "source": "button", "updatedAt": NOW } }));
    answers.set("m1", "handRaise", Ok(raised.clone()));
    answers.set("m1", "get", Ok(raised));
    press(&page, "挙手");
    host.advance(Duration::from_secs(10));
    answers.set("m1", "handRaise", Ok(told(json!({}))));
    press(&page, "挙手");
    host.advance(Duration::from_secs(60));
    let told = params(&host, "handRaise");
    assert!(told.iter().all(|p| p["source"] == "button"));
    let raised: Vec<_> = told.iter().map(|p| p["raised"].as_bool().unwrap()).collect();
    assert_eq!(raised, [true, true, false]);
}

#[test]
fn what_is_sent_shows_in_the_log_and_leaves_the_field() {
    let (host, answers, page) = room(told(json!({})));
    let form = say(&page.render()).unwrap().clone();
    assert!(form.reset && form.submit_on == SubmitOn::Enter);
    let tree = page.render();
    let box_ = field(&tree, "text");
    assert!(box_.kind == FieldKind::Multiline && box_.max_length == Some(4_000) && box_.keep_draft);

    answers.set("m1", "handRaise", Ok(told(json!({}))));
    page.handle(writing(true)).unwrap();
    let mine = json!({ "seq": 2, "at": NOW, "kind": "human", "text": "補足します" });
    let with_mine = told(json!({ "entries": [ai(1, "p1", "はじめに"), mine], "lastSeq": 2 }));
    answers.set("m1", "send", Ok(with_mine));
    answers.set("m1", "get", Ok(told(json!({ "entries": [], "lastSeq": 2 }))));
    page.handle(sent_text("  補足します\n")).unwrap();
    assert_eq!(params(&host, "send"), [json!({ "id": "a", "text": "補足します" })]);
    let tree = page.render();
    assert!(texts(&tree).contains(&"補足します"));
    assert!(say(&tree).unwrap().submits[0].disabled);
    // Sending lowered the hand: it is not raised again behind it.
    host.advance(Duration::from_secs(60));
    assert_eq!(calls(&host, "handRaise").len(), 1);
}

#[test]
fn what_could_not_be_sent_says_why_and_stays() {
    let (host, answers, page) = room(told(json!({})));
    answers.set("m1", "handRaise", Ok(told(json!({}))));
    page.handle(writing(true)).unwrap();
    let why = PluginError::user("議事録の作成が始まったため、発言できません。");
    answers.set("m1", "send", Err(why.clone()));
    // The app keeps the text of a form whose `handle` failed.
    assert_eq!(page.handle(sent_text("補足します")), Err(why));
    let tree = page.render();
    assert!(!say(&tree).unwrap().submits[0].disabled && !say(&tree).unwrap().busy);
    host.advance(Duration::from_secs(10));
    assert_eq!(calls(&host, "handRaise").len(), 2);
    assert!(page.handle(sent_text("  ")).is_err());
    assert_eq!(calls(&host, "send").len(), 1);
}

#[test]
fn what_is_written_while_something_is_sent_can_be_sent_too() {
    let (host, _, page) = room(told(json!({})));
    let page = Rc::new(page);
    let writes_on = page.clone();
    host.on_daemon_call(move |call| {
        if call.method == "send" {
            writes_on.handle(writing(true)).unwrap();
        }
        Ok(told(json!({})).to_string())
    });
    page.handle(writing(true)).unwrap();
    let log = |tree: &WitTree| {
        let keys = tree.nodes.iter().filter_map(|n| n.key.clone());
        keys.filter(|k| k.starts_with("log ")).collect::<Vec<_>>()
    };
    let before = log(&page.render());
    page.handle(sent_text("補足します")).unwrap();
    let tree = page.render();
    assert!(!say(&tree).unwrap().submits[0].disabled);
    // The log is another one, which opens at its end.
    assert!(before.len() == 1 && log(&tree).len() == 1 && log(&tree) != before);
}

#[test]
fn each_meeting_has_its_own_draft() {
    let (host, answers) = new_host(&[studio()]);
    answers.meetings("m1", &[meeting("a", "相談", HOUR), meeting("b", "別の相談", 2 * HOUR)]);
    let page = page(&host, &LINK);
    page.render();
    let first = draft_key(&page.render()).to_owned();
    // There is a draft of it on the device: it can be sent as it is, and raises no hand by itself.
    page.change(|c| c.drafts = vec![first.clone()]);
    assert!(!say(&page.render()).unwrap().submits[0].disabled);
    page.change(|c| c.params = params_of(&[("machine", "m1"), ("meeting", "b")]));
    page.render();
    host.run_tasks();
    let tree = page.render();
    assert_ne!(draft_key(&tree), first);
    assert!(say(&tree).unwrap().submits[0].disabled);
    assert!(calls(&host, "handRaise").is_empty());
}

// ---- what is done to the meeting ----

#[test]
fn it_is_paused_and_goes_on() {
    let (host, answers, page) = room(told(json!({})));
    let paused = told(json!({ "paused": true, "manualPaused": true }));
    answers.set("m1", "pause", Ok(paused.clone()));
    answers.set("m1", "get", Ok(paused));
    answers.set("m1", "resume", Ok(told(json!({}))));
    press(&page, "一時停止");
    press(&page, "再開");
    assert!(has_button(&page.render(), "一時停止"));
    assert_eq!(params(&host, "pause"), [json!({ "id": "a" })]);
    assert_eq!(params(&host, "resume"), [json!({ "id": "a" })]);
}

#[test]
fn one_thing_is_done_at_a_time() {
    let (host, _, page) = room(told(json!({})));
    let (page, meanwhile) = (Rc::new(page), Rc::new(RefCell::new(None)));
    let (seen, kept) = (page.clone(), meanwhile.clone());
    // While `pause` is not answered yet.
    host.on_daemon_call(move |call| {
        if call.method == "pause" {
            kept.replace(Some((seen.render(), seen.handle(sent_text("いま")))));
        }
        Ok(told(json!({})).to_string())
    });
    press(&page, "一時停止");
    let (tree, sent) = meanwhile.take().unwrap();
    assert!(head(&tree).iter().all(|b| b.disabled) && button(&tree, "一時停止").busy);
    assert!(sent.is_err() && calls(&host, "send").is_empty());
    assert!(head(&page.render()).iter().all(|b| !b.disabled));
}

#[test]
fn wrapping_up_and_deleting_ask_first_and_deleting_goes_back_to_the_list() {
    let (host, answers) = new_host(&[studio()]);
    answers.meetings("m1", &[meeting("a", "相談", 0), meeting("b", "前の相談", HOUR)]);
    answers.set("m1", "wrapUp", Ok(told(json!({ "status": "closing" }))));
    answers.set("m1", "remove", Ok(json!({ "id": "a" })));
    // Opened without choosing: the newest.
    let page = page(&host, &[]);
    page.render();
    let tree = page.render();
    let asks = |label: &str| {
        let confirm = button(&tree, label).confirm.clone().unwrap();
        (confirm.text, confirm.button.unwrap())
    };
    let wrap_up = ("議論を終えてまとめに進みますか？", "まとめに進む");
    assert_eq!(asks("まとめに入る"), (wrap_up.0.into(), wrap_up.1.into()));
    assert_eq!(asks("会議を削除"), ("会議を削除しますか？".into(), "削除する".into()));

    press(&page, "まとめに入る");
    assert_eq!(params(&host, "wrapUp"), [json!({ "id": "a" })]);
    assert!(texts(&page.render()).contains(&"ラスト1周"));

    answers.meetings("m1", &[meeting("b", "前の相談", HOUR)]);
    press(&page, "会議を削除");
    assert_eq!(params(&host, "remove"), [json!({ "id": "a" })]);
    let opened = page.screen_actions();
    assert!(
        matches!(&opened[..], [ScreenAction::OpenPage { page, params }] if page == "conversession" && params.is_empty())
    );
    host.run_tasks();
    let tree = page.render();
    assert_eq!(listed(&tree), [("今日", vec!["前の相談"])]);
    assert_eq!(title(&tree), "前の相談");
}

#[test]
fn what_was_pressed_for_a_meeting_does_nothing_to_the_one_that_shows_by_then() {
    let (host, answers) = new_host(&[studio()]);
    answers.meetings("m1", &[meeting("a", "相談", 0), meeting("b", "別の相談", HOUR)]);
    for method in ["remove", "wrapUp", "pause", "send"] {
        answers.set("m1", method, Ok(told(json!({}))));
    }
    let page = page(&host, &[("machine", "m1"), ("meeting", "b")]);
    let of_b = page.render();
    page.change(|c| c.params = params_of(&LINK));
    page.render();
    host.run_tasks();
    let name = |label: &str| match &button(&of_b, label).press {
        Press::Action(name) => action(name),
        _ => panic!("{label} is no action"),
    };
    let send = UiEvent {
        value: sent_text("補足します").value,
        ..action(&say(&of_b).unwrap().submits[0].action)
    };
    let events = [name("まとめに入る"), name("一時停止"), send, name("会議を削除")];
    for event in events {
        page.handle(event).unwrap();
    }
    for method in ["remove", "wrapUp", "pause", "send"] {
        assert_eq!(params(&host, method)[0]["id"], "b", "{method}");
    }
    // The other one stays open, and what was still written there raises no hand.
    assert!(page.screen_actions().is_empty());
    let form = say(&of_b).unwrap();
    let field = field(&of_b, "text");
    assert!(form.reset);
    let writes = UiEvent {
        value: EventValue::Flag(true),
        ..action(field.on_edit.as_deref().unwrap())
    };
    page.handle(writes).unwrap();
    assert!(calls(&host, "handRaise").is_empty());
    assert_eq!(title(&page.render()), "相談");
}

#[test]
fn a_meeting_that_could_not_be_deleted_stays() {
    let (_host, answers, page) = room(told(json!({})));
    answers.set("m1", "remove", Err(PluginError::user("会議を消せませんでした。")));
    assert!(page.handle(action("remove m1/a")).is_err());
    assert!(page.screen_actions().is_empty());
    assert_eq!(entries(&page.render()), [1]);
}

#[test]
fn the_minutes_can_be_copied_or_made_again() {
    let done = |other: Value| {
        let mut all = json!({ "status": "minutes", "runningSince": null });
        all.as_object_mut().unwrap().extend(other.as_object().unwrap().clone());
        all
    };
    let written = "## 合意点\n- PoC を実施する";
    let tree = shown(done(json!({ "status": "finished", "minutes": written })));
    assert_eq!(button(&tree, "Markdown をコピー").press, Press::Copy(written.into()));
    assert!(
        parts(&tree)
            .iter()
            .any(|p| matches!(p, Part::Markdown(m) if m.text == written))
    );

    let tree = shown(done(json!({ "generatingMinutes": true })));
    assert!(texts(&tree).contains(&"議事録を作成しています…"));
    assert!(!has_button(&tree, "Markdown をコピー"));

    let (host, answers, page) = room(told(done(json!({ "minutesError": "タイムアウトしました" }))));
    assert!(texts(&page.render()).contains(&"議事録を作成できませんでした：タイムアウトしました"));
    answers.set(
        "m1",
        "retryMinutes",
        Ok(told(done(json!({ "generatingMinutes": true })))),
    );
    press(&page, "もう一度作る");
    assert_eq!(params(&host, "retryMinutes"), [json!({ "id": "a" })]);
    assert!(texts(&page.render()).contains(&"議事録を作成しています…"));
}
