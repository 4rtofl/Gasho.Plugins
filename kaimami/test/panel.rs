// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The panel 「覗く」: what it shows for what the person does in it, and what of the peeks stops with it.

mod common;

use std::fs;

use common::*;
use gasho_plugin::PluginError;
use gasho_plugin::daemon::DaemonPlugin;
use gasho_plugin::testing::{FakeHost, FakeView, Started};
use gasho_plugin::tree::{EventValue, Field, FieldKind, Form, Part, SubmitOn, UiEvent, WitTree, action};
use gasho_plugin::view::{Session, ViewContext};
use gasho_plugin_kaimami::{Kaimami, Panel};
use serde_json::{Value, json};

/// 2026-11-18 12:00:00 in Japan.
const NOW: u64 = 1_794_970_800_000;
const DAY: u64 = 24 * 60 * 60 * 1000;

// ---- a panel on a fake gasho-daemon ----

/// The host, with the part running on it.
struct Running {
    host: FakeHost,
    run: Started<Result<(), PluginError>>,
}

fn running() -> Running {
    let host = new_host();
    host.now(NOW).machine("m1", "mac");
    let run = host.start(Kaimami::run());
    Running { host, run }
}

/// The person started to write in the field, or emptied it.
fn edited(view: &FakeView<Panel>, something: bool) {
    let action_of = field(&view.render()).on_edit.expect("the field tells");
    let event = UiEvent {
        value: EventValue::Flag(something),
        ..action(action_of)
    };
    view.handle(event).unwrap();
}

fn form(tree: &WitTree) -> Form {
    let form = tree.nodes.iter().find_map(|n| match &n.part {
        Part::Form(f) => Some(f.clone()),
        _ => None,
    });
    form.expect("a form")
}

fn field(tree: &WitTree) -> Field {
    let field = tree.nodes.iter().find_map(|n| match &n.part {
        Part::Field(f) => Some(f.clone()),
        _ => None,
    });
    field.expect("a field")
}

fn can_peek(view: &FakeView<Panel>) -> bool {
    !form(&view.render()).submits[0].disabled
}

/// Whether each copy asked so far was let go of before its answer.
fn stopped(host: &FakeHost) -> Vec<bool> {
    host.copies().iter().map(|c| c.is_stopped()).collect()
}

fn keep(id: &str, peeks: &[(&str, &str, u64)]) {
    fs::create_dir_all(data("answers")).unwrap();
    let peeks: Vec<_> = peeks
        .iter()
        .map(|(question, answer, at)| json!({ "question": question, "answer": answer, "at": at }))
        .collect();
    fs::write(
        data(&format!("answers/{id}.json")),
        json!({ "peeks": peeks }).to_string(),
    )
    .unwrap();
}

// ---- the button in the session's header ----

#[test]
fn the_button_is_shown_for_the_sessions_of_the_agents_that_can_be_peeked_at() {
    let manifest: Value = serde_json::from_str(include_str!("../gasho-plugin.json")).unwrap();
    let button = &manifest["wasm"]["contributes"]["sessionPanel"][0];
    assert_eq!(
        button,
        &json!({
            "id": "peek",
            "label": "覗く",
            "icon": "eye",
            "title": "このセッションのいまの様子を、会話に何も残さずに聞く",
            "order": 460,
            "agents": ["claude", "codex", "antigravity"]
        })
    );
    let Running { host, .. } = running();
    for agent in button["agents"].as_array().unwrap() {
        let of = Session {
            agent: agent.as_str().unwrap().into(),
            ..session("s1")
        };
        assert!(can_peek(&open(&host, of)));
    }
}

/// All of it is the component: dist/ has what gasho-plugin.json names, and nothing else.
#[test]
fn no_part_of_it_is_javascript() {
    let manifest: Value = serde_json::from_str(include_str!("../gasho-plugin.json")).unwrap();
    for part in ["web", "daemon", "methods"] {
        assert_eq!(manifest[part], Value::Null, "{part}");
    }
    assert_eq!(manifest["wasm"]["daemon"], "daemon.wasm");
}

// ---- asking ----

#[test]
fn it_has_the_words_of_the_panel_before() {
    let Running { host, .. } = running();
    let view = open(&host, session("s1"));
    let tree = view.render();
    let head = tree.header.as_ref().unwrap();
    assert_eq!(head.title, "覗く");
    assert_eq!(head.subtitle.as_deref(), Some("mac · 123-markdown-perf"));
    let field = field(&tree);
    assert_eq!(
        field.placeholder.as_deref(),
        Some("質問（任意。空なら、いまの様子だけを聞く。⌘ + Enter で覗く）")
    );
    assert_eq!((field.kind, field.max_length), (FieldKind::Multiline, Some(1000)));
    let form = form(&tree);
    assert_eq!(form.submits.len(), 1);
    assert_eq!(form.submits[0].label, "覗く");
    assert_eq!(form.submits[0].icon.as_deref(), Some("eye"));
    assert_eq!(form.submit_on, SubmitOn::ModEnter);
    assert_eq!(words(&tree, root(&tree)), ["会話には何も残さず、セッションも止めない"]);

    // A session without a name goes by its folder.
    view.change(|c| c.session.as_mut().unwrap().name = None);
    let head = view.render().header.unwrap();
    assert_eq!(head.subtitle.as_deref(), Some("mac · /work/app"));
}

#[test]
fn a_peek_without_a_question_shows_the_answer_with_its_time() {
    let Running { host, .. } = running();
    host.on_ask_copy(|_| {
        Ok(Box::pin(async {
            gasho_plugin::time::sleep(secs(5)).await;
            Ok("いま: render_blocks のキャッシュ化を実装中".into())
        }))
    });
    let view = open(&host, session("s1"));
    host.advance(secs(5));
    ask(&host, &view, "");
    assert_eq!(cards(&view), [["いまの様子", PEEKING]]);
    assert_eq!(asked(&host), [""]);

    let drawn = host.invalidated().len();
    host.advance(secs(5));
    assert!(host.invalidated().len() > drawn, "it asks to be drawn again");
    assert_eq!(
        cards(&view),
        [[
            "いまの様子",
            "12:00:05 に覗いた",
            "いま: render_blocks のキャッシュ化を実装中"
        ]]
    );
}

#[test]
fn a_question_is_sent_trimmed_the_field_is_emptied_and_the_newest_answer_is_the_first() {
    let Running { host, .. } = running();
    let view = open(&host, session("s1"));
    ask(&host, &view, "  なぜ sleep？ 0 ");
    assert_eq!(asked(&host), ["なぜ sleep？ 0"]);
    let tree = view.render();
    assert!(form(&tree).reset, "the app empties the field once it is sent");
    assert_eq!(field(&tree).value, "");
    host.advance(secs(60));
    ask(&host, &view, "");
    assert_eq!(
        cards(&view),
        [
            ["いまの様子", "12:01:00 に覗いた", "s1: "],
            ["質問: なぜ sleep？ 0", "12:00:00 に覗いた", "s1: なぜ sleep？ 0"],
        ]
    );
}

#[test]
fn peeks_are_shared_by_the_model_of_the_session_but_for_claude_code() {
    let Running { host, .. } = running();
    let of = |agent: &str, model: &str| {
        let s = Session {
            agent: agent.into(),
            model: Some(model.into()),
            ..session(agent)
        };
        let view = open(&host, s);
        ask(&host, &view, "a 10");
        view
    };
    // Claude Code's is a name, and no id of a model.
    let _claude = [of("claude", "Opus 5.5"), of("claude", "Sonnet 5.6")];
    assert_eq!(asked(&host).len(), 1);
    let _codex = [
        of("codex", "gpt-6.2"),
        of("codex", "gpt-6.2"),
        of("codex", "gpt-6.2-mini"),
    ];
    assert_eq!(asked(&host).len(), 3);
}

#[test]
fn the_same_question_is_not_asked_again_while_it_has_no_answer() {
    let Running { host, .. } = running();
    host.on_ask_copy(|_| Ok(Box::pin(std::future::pending())));
    let view = open(&host, session("s1"));
    assert!(can_peek(&view));
    ask(&host, &view, "");
    assert!(!can_peek(&view), "nothing is written, and that is being asked");
    edited(&view, true);
    assert!(can_peek(&view));
    ask(&host, &view, "なぜ");
    assert!(!can_peek(&view), "the field is empty again");
    ask(&host, &view, "なぜ");
    assert_eq!(cards(&view).len(), 2);
    assert_eq!(asked(&host), ["", "なぜ"]);
}

#[test]
fn a_peek_says_that_it_waits_for_its_turn_until_it_comes() {
    let Running { host, .. } = running();
    let view = open(&host, session("s1"));
    for question in ["a 10", "b 20", "c 5"] {
        ask(&host, &view, question);
    }
    assert_eq!(
        cards(&view),
        [["質問: c 5", WAITING], ["質問: b 20", PEEKING], ["質問: a 10", PEEKING]]
    );
    let drawn = host.invalidated().len();
    host.advance(secs(10));
    assert!(host.invalidated().len() > drawn);
    assert_eq!(cards(&view)[0], ["質問: c 5", PEEKING]);
    host.advance(secs(5));
    assert_eq!(cards(&view)[0], ["質問: c 5", "12:00:10 に覗いた", "s1: c 5"]);
}

#[test]
fn an_answer_that_takes_longer_than_a_press_may_is_shown() {
    let Running { host, .. } = running();
    host.settings(json!({ "timeoutSeconds": 110 }));
    let view = open(&host, session("s1"));
    for question in ["a 105", "b 105", "c 105"] {
        ask(&host, &view, question);
    }
    host.advance(secs(104));
    assert_eq!(cards(&view)[2], ["質問: a 105", PEEKING]);
    host.advance(secs(1));
    assert_eq!(cards(&view)[2], ["質問: a 105", "12:00:00 に覗いた", "s1: a 105"]);
    // The one that waited for its turn too.
    host.advance(secs(105));
    assert_eq!(cards(&view)[0], ["質問: c 105", "12:01:45 に覗いた", "s1: c 105"]);
}

#[test]
fn a_peek_that_failed_says_why() {
    let Running { host, .. } = running();
    host.settings(json!({ "timeoutSeconds": 90 }));
    host.on_ask_copy(|call| match question_of(&call.prompt) {
        "never" => Ok(Box::pin(std::future::pending())),
        "refused" => Err(PluginError::user("このセッションは見つかりません。")),
        _ => Err(PluginError::internal("no such file: /home/someone/.codex")),
    });
    let view = open(&host, session("s1"));
    for question in ["never", "refused", "broken"] {
        ask(&host, &view, question);
    }
    host.advance(secs(90));
    assert_eq!(
        cards(&view),
        [
            ["質問: broken", FAILED],
            ["質問: refused", "このセッションは見つかりません。"],
            ["質問: never", "90 秒のうちに答えが返らなかったので、止めました。"],
        ]
    );
    let logged = host.logs();
    assert!(logged.iter().any(|(_, l)| l.contains("no such file")), "{logged:?}");
}

#[test]
fn a_session_that_cannot_be_peeked_at_says_why_and_the_button_cannot_be_pressed() {
    let Running { host, .. } = running();
    let said = |view: &FakeView<Panel>| {
        let tree = view.render();
        words(&tree, root(&tree))[0].clone()
    };
    let why = "このセッションのアカウントは、Claude Code にログインしていません。";
    host.on_can_ask_copy(move |_| Err(why.into()));
    let view = open(&host, session("s1"));
    assert_eq!(said(&view), why);
    assert!(!can_peek(&view));
    // Pressed before that was known: the card says so.
    ask(&host, &view, "");
    assert_eq!(cards(&view), [["いまの様子", why]]);

    host.on_can_ask_copy(|_| Ok(()));
    assert!(can_peek(&view));
    ask(&host, &view, "");
    assert_eq!(cards(&view)[0][2], "s1: ");

    // What the button in the header is not shown for, opened with a link.
    let qwen = Session {
        agent: "qwen".into(),
        ..session("s1")
    };
    for (session, why) in [
        (qwen, "このエージェントのセッションは覗けません。"),
        (session("../s1"), "セッションの ID が正しくありません。"),
    ] {
        let view = open(&host, session);
        assert_eq!(said(&view), why);
        assert!(!can_peek(&view));
    }
    let view: FakeView<Panel> = host.view(ViewContext::default());
    assert_eq!(said(&view), "セッションが見つかりません。");
    assert_eq!(host.copies().len(), 1);
}

#[test]
fn a_question_is_at_most_as_long_as_the_field_takes() {
    let Running { host, .. } = running();
    let view = open(&host, session("s1"));
    ask(&host, &view, &"あ".repeat(1001));
    assert_eq!(cards(&view)[0][1], "質問は 1000 字までです。");
    ask(&host, &view, &"あ".repeat(1000));
    assert_eq!(host.copies().len(), 1);
}

// ---- stopping ----

#[test]
fn a_peek_is_stopped_with_its_x_and_its_card_goes() {
    let Running { host, .. } = running();
    let view = open(&host, session("s1"));
    ask(&host, &view, "a 60");
    ask(&host, &view, "b 60");
    stop(&host, &view, 1);
    assert_eq!(stopped(&host), [true, false]);
    assert_eq!(cards(&view), [["質問: b 60", PEEKING]]);
    host.advance(secs(60));
    assert_eq!(cards(&view), [["質問: b 60", "12:00:00 に覗いた", "s1: b 60"]]);
    // One that waits for its turn asks nothing.
    for question in ["c 60", "d 60", "e 60"] {
        ask(&host, &view, question);
    }
    stop(&host, &view, 0);
    host.advance(secs(200));
    assert_eq!(asked(&host), ["a 60", "b 60", "c 60", "d 60"]);
}

#[test]
fn two_panels_with_the_same_question_ask_once_and_both_get_the_answer() {
    let Running { host, .. } = running();
    let views = [(); 2].map(|()| open(&host, session("s1")));
    for view in &views {
        ask(&host, view, "a 10");
    }
    assert_eq!(asked(&host), ["a 10"]);
    host.advance(secs(10));
    let shown = ["質問: a 10", "12:00:00 に覗いた", "s1: a 10"];
    assert_eq!(views.each_ref().map(cards), [[shown], [shown]]);

    // The one that stops leaves it to the other.
    for view in &views {
        ask(&host, view, "b 10");
    }
    stop(&host, &views[0], 0);
    assert_eq!(stopped(&host), [false, false]);
    host.advance(secs(10));
    assert_eq!(cards(&views[0]).len(), 1);
    assert_eq!(cards(&views[1])[0], ["質問: b 10", "12:00:10 に覗いた", "s1: b 10"]);
}

#[test]
fn closing_the_panel_stops_the_peeks_that_no_other_panel_waits_for() {
    let Running { host, .. } = running();
    let [closed, open] = [(); 2].map(|()| open(&host, session("s1")));
    ask(&host, &closed, "a 60");
    for view in [&closed, &open] {
        ask(&host, view, "b 60");
    }
    drop(closed);
    host.run_tasks();
    assert_eq!(stopped(&host), [true, false]);
    host.advance(secs(60));
    assert_eq!(cards(&open), [["質問: b 60", "12:00:00 に覗いた", "s1: b 60"]]);
}

#[test]
fn stopping_the_part_ends_what_the_panels_started() {
    let Running { host, run } = running();
    let view = open(&host, session("s1"));
    for question in ["a 60", "b 60", "c 60"] {
        ask(&host, &view, question);
    }
    host.run_until(Kaimami::stop());
    host.run_tasks();
    assert_eq!(stopped(&host), [true, true]);
    assert_eq!(run.take(), Some(Ok(())));
    assert_eq!(host.pending_tasks(), 0);
}

// ---- the answers kept ----

#[test]
fn the_answers_kept_show_when_it_opens_the_newest_first_with_the_date_of_those_not_of_today() {
    let Running { host, .. } = running();
    keep(
        "s1",
        &[
            ("", "去年の答え", 1_767_193_198_000), // 2025-12-31 23:59:58 in Japan
            ("", "昨日の答え", NOW - DAY),
            ("なぜ sleep？", "今日の答え", NOW - 60_000),
        ],
    );
    let view = open(&host, session("s1"));
    assert_eq!(
        cards(&view),
        [
            ["質問: なぜ sleep？", "11:59:00 に覗いた", "今日の答え"],
            ["いまの様子", "11/17 12:00:00 に覗いた", "昨日の答え"],
            ["いまの様子", "2025/12/31 23:59:58 に覗いた", "去年の答え"],
        ]
    );
    // By the clock of the person: in New York, it is the evening of the 17th.
    view.change(|c| c.app.utc_offset = -300);
    let times: Vec<_> = cards(&view).into_iter().map(|c| c[1].clone()).collect();
    assert_eq!(
        times,
        [
            "21:59:00 に覗いた",
            "11/16 22:00:00 に覗いた",
            "2025/12/31 09:59:58 に覗いた"
        ]
    );
}

#[test]
fn opened_again_it_shows_the_answers_of_before_under_the_new_ones() {
    let Running { host, .. } = running();
    let view = open(&host, session("s1"));
    ask(&host, &view, "前");
    drop(view);
    host.advance(secs(5));
    let view = open(&host, session("s1"));
    assert_eq!(cards(&view), [["質問: 前", "12:00:00 に覗いた", "s1: 前"]]);
    ask(&host, &view, "次は？");
    assert_eq!(
        cards(&view),
        [
            ["質問: 次は？", "12:00:05 に覗いた", "s1: 次は？"],
            ["質問: 前", "12:00:00 に覗いた", "s1: 前"],
        ]
    );
}

#[test]
fn a_peek_made_before_the_answers_were_read_stays_over_them() {
    let Running { host, .. } = running();
    keep("s1", &[("前", "前の答え", NOW - 1000)]);
    let view: FakeView<Panel> = host.view(panel_of(session("s1")));
    assert_eq!(cards(&view), Vec::<Vec<String>>::new());
    ask(&host, &view, "a 5");
    let first: Vec<_> = cards(&view).into_iter().map(|c| c[0].clone()).collect();
    assert_eq!(first, ["質問: a 5", "質問: 前"]);
}

#[test]
fn the_answers_from_before_clear_are_the_session_s() {
    let Running { host, .. } = running();
    keep("s1", &[("一", "s1 の答え", NOW - 3000)]);
    keep("s2", &[("二", "s2 の答え", NOW - 2000)]);
    keep("s3", &[("三", "s3 の答え", NOW - 1000)]);
    let s3 = Session {
        previous_ids: vec!["s1".into(), "s2".into(), "../s4".into()],
        ..session("s3")
    };
    let view = open(&host, s3);
    let answers: Vec<_> = cards(&view).into_iter().map(|c| c[2].clone()).collect();
    assert_eq!(answers, ["s3 の答え", "s2 の答え", "s1 の答え"]);
}

#[test]
fn it_goes_on_when_clear_gives_the_session_a_new_id_and_starts_again_for_another_session() {
    let Running { host, .. } = running();
    keep("s9", &[("", "s9 の答え", NOW)]);
    let view = open(&host, session("s1"));
    ask(&host, &view, "a 10");
    let cleared = Session {
        previous_ids: vec!["s1".into()],
        ..session("s2")
    };
    view.change(|c| c.session = Some(cleared));
    host.advance(secs(10));
    assert_eq!(cards(&view), [["質問: a 10", "12:00:00 に覗いた", "s1: a 10"]]);

    ask(&host, &view, "b 10");
    view.change(|c| c.session = Some(session("s9")));
    host.run_tasks();
    assert_eq!(stopped(&host), [false, true]);
    assert_eq!(cards(&view), [["いまの様子", "12:00:00 に覗いた", "s9 の答え"]]);
}

#[test]
fn it_says_when_the_answers_kept_cannot_be_read_and_peeks_all_the_same() {
    let Running { host, .. } = running();
    // A folder in place of the file.
    fs::create_dir_all(data("answers/s1.json")).unwrap();
    let view = open(&host, session("s1"));
    let why = "前に覗いた答えを読めませんでした（処理に失敗しました。詳しくは、working server の gasho-daemon のログを見てください。）";
    let said = |view: &FakeView<Panel>| {
        let tree = view.render();
        words(&tree, root(&tree)).contains(&why.to_owned())
    };
    assert!(said(&view));
    assert!(can_peek(&view));
    ask(&host, &view, "a");
    assert!(said(&view));
    assert_eq!(cards(&view), [["質問: a", "12:00:00 に覗いた", "s1: a"]]);
}
