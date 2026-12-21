// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The view of the selection's popup (answer-selection "meaning"), drawn by the daemon part, on the SDK's fake host:
// the trees of its render before the button is pressed, while the meaning is looked up, once it is there and when it
// is not, and how retry looks it up again. Its handle starts the lookup and returns (gasho-daemon waits 60 s for a
// handle, and 5 s for a render): the lookup asks for render again (ui-host.invalidate) when it is done.

use gasho_plugin::daemon::process::Output;
use gasho_plugin::testing::{FakeHost, block_on};
use gasho_plugin::tree::{action, to_json};
use gasho_plugin::view::{ScreenAction, View, ViewContext, render};
use gasho_plugin::{ExecError, PluginError};
use gasho_plugin_word_meaning::view::Meaning;
use serde_json::{Value, json};

const INSTANCE: &str = "view-1";

fn answer(result: &str) -> Result<Output, ExecError> {
    Ok(Output {
        stdout: json!({ "type": "result", "is_error": false, "result": result }).to_string(),
        stderr: String::new(),
    })
}

fn selection(word: &str) -> ViewContext {
    ViewContext {
        slot: "answer-selection".into(),
        id: "meaning".into(),
        selected_text: Some(word.into()),
        reply_text: Some(format!("この処理は{word}なので、二度呼んでも同じです。")),
        text_before: Some("この処理は".into()),
        text_after: Some("なので、二度呼んでも同じです。".into()),
        ..Default::default()
    }
}

fn tree(view: &Meaning) -> Value {
    to_json(&render(view))
}

fn handle(view: &Meaning, host: &FakeHost, a: &str) -> Result<(), PluginError> {
    block_on(view.handle(action(a), host.screen()))
}

fn button(label: &str, action: &str, icon: &str) -> Value {
    json!({ "part": { "tag": "button", "val": { "label": label, "action": action, "style": "ghost", "icon": icon, "disabled": false } } })
}

fn before_pressed() -> Value {
    json!({ "nodes": [button("意味を調べる", "ask", "book-open")] })
}

fn looking_up() -> Value {
    json!({ "nodes": [{ "part": { "tag": "progress", "val": { "label": "意味を調べています…" } } }] })
}

fn answered(word: &str, meaning: &str) -> Value {
    json!({ "nodes": [
        { "part": { "tag": "text", "val": { "text": word, "style": "small", "tone": "neutral", "selectable": false } } },
        { "part": { "tag": "text", "val": { "text": meaning, "style": "normal", "tone": "neutral", "selectable": true } } },
        button("もう一度調べる", "retry", "refresh-cw"),
        button("コピー", "copy", "copy"),
        { "part": { "tag": "stack", "val": { "direction": "row", "gap": "small", "align": "start", "spread": false, "children": [2, 3] } } },
        { "part": { "tag": "stack", "val": { "direction": "column", "gap": "small", "align": "start", "spread": false, "children": [0, 1, 4] } } },
    ] })
}

fn failed(message: &str) -> Value {
    json!({ "nodes": [
        { "part": { "tag": "text", "val": { "text": message, "style": "normal", "tone": "danger", "selectable": false } } },
        button("もう一度調べる", "retry", "refresh-cw"),
        { "part": { "tag": "stack", "val": { "direction": "column", "gap": "small", "align": "start", "spread": false, "children": [0, 1] } } },
    ] })
}

#[test]
fn render_gives_the_button_then_the_lookup_then_the_meaning_and_retry_looks_it_up_again() {
    let host = FakeHost::new();
    host.settings(json!({ "contextChars": 1000 }))
        .on_run(|_| answer("同じ操作を何度繰り返しても、結果が最初の 1 回と同じになる性質のこと。"));
    let view = Meaning::new(INSTANCE.into(), selection("冪等"));

    // Before it is pressed: nothing is asked of Claude Code.
    assert_eq!(tree(&view), before_pressed());
    assert!(host.runs().is_empty());

    // Pressed: handle starts the lookup and returns at once, and render shows that it goes on.
    handle(&view, &host, "ask").unwrap();
    assert_eq!(tree(&view), looking_up());
    assert_eq!(host.invalidated(), [INSTANCE]);
    assert_eq!(host.pending_tasks(), 1);

    // Done: drawn again, with the meaning.
    host.run_tasks();
    assert_eq!(host.runs().len(), 1);
    assert_eq!(host.invalidated(), [INSTANCE, INSTANCE]);
    let meaning = "同じ操作を何度繰り返しても、結果が最初の 1 回と同じになる性質のこと。";
    assert_eq!(tree(&view), answered("冪等", meaning));
    // The word in the text around it, where it was selected.
    let args = &host.runs()[0].args;
    assert!(
        args.iter()
            .any(|a| a.contains("この処理は<selected>冪等</selected>なので、二度呼んでも同じです。"))
    );

    // Copy: the meaning, and a toast that says so.
    handle(&view, &host, "copy").unwrap();
    assert_eq!(
        host.screen_actions(),
        [
            ScreenAction::CopyText(meaning.into()),
            ScreenAction::Toast("意味をコピーしました".into())
        ]
    );

    // Retry: Claude Code is asked again, not what was kept.
    host.on_run(|_| answer("別の答え。"));
    handle(&view, &host, "retry").unwrap();
    assert_eq!(tree(&view), looking_up());
    host.run_tasks();
    assert_eq!(host.runs().len(), 2);
    assert_eq!(tree(&view), answered("冪等", "別の答え。"));
}

#[test]
fn render_gives_why_it_failed_and_retry_looks_it_up_again() {
    let host = FakeHost::new();
    host.on_run(|_| Err(ExecError::killed("claude")));
    let view = Meaning::new(INSTANCE.into(), selection("冪等"));
    handle(&view, &host, "ask").unwrap();
    host.run_tasks();
    assert_eq!(tree(&view), failed("意味を、時間内に調べられませんでした。"));

    host.on_run(|_| answer("同じ結果になること。"));
    handle(&view, &host, "retry").unwrap();
    assert_eq!(tree(&view), looking_up());
    host.run_tasks();
    assert_eq!(host.runs().len(), 2);
    assert_eq!(tree(&view), answered("冪等", "同じ結果になること。"));
}

#[test]
fn pressing_again_while_it_looks_up_does_not_ask_twice() {
    let host = FakeHost::new();
    host.on_run(|_| answer("意味。"));
    let view = Meaning::new(INSTANCE.into(), selection("冪等"));
    handle(&view, &host, "ask").unwrap();
    handle(&view, &host, "retry").unwrap();
    host.run_tasks();
    assert_eq!(host.runs().len(), 1);
}

#[test]
fn a_selection_that_is_not_a_word_is_not_looked_up() {
    let host = FakeHost::new();
    let view = Meaning::new(INSTANCE.into(), selection("一行目\n二行目"));
    assert_eq!(
        tree(&view),
        json!({ "nodes": [{ "part": { "tag": "text", "val": { "text": "40 字までの、改行の無い語を選ぶと、意味を調べられます。", "style": "muted", "tone": "neutral", "selectable": false } } }] }),
    );
    handle(&view, &host, "ask").unwrap();
    host.run_tasks();
    assert!(host.runs().is_empty());
}
