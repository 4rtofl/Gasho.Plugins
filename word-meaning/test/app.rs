// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The view of the selection's popup (answer-selection "meaning"), drawn by the app part (app.wasm, which Gasho.GPUI
// runs), on the SDK's fake host: the same view as the daemon part's (src/view.rs), whose lookup asks the daemon part of
// the working server of the reply's session for the meaning (daemons.call of its method meaning) in place of Claude
// Code. Pressed, it shows at once that it looks the meaning up, with no round trip; once the daemon part answers, it is
// drawn again with the meaning, or with why there is none.

use gasho_plugin::PluginError;
use gasho_plugin::daemons::DaemonCall;
use gasho_plugin::testing::{FakeHost, block_on};
use gasho_plugin::tree::{action, to_json};
use gasho_plugin::view::{ScreenAction, Session, View, ViewContext, render};
use gasho_plugin_word_meaning::view::Meaning;
use serde_json::{Value, json};

mod trees;
use trees::{answered, before_pressed, failed, looking_up};

const INSTANCE: &str = "view-1";

fn selection(word: &str) -> ViewContext {
    ViewContext {
        slot: "answer-selection".into(),
        id: "meaning".into(),
        session: Some(Session {
            id: "session-1".into(),
            machine: "machine-2".into(),
            ..Default::default()
        }),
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

fn meaning(text: &str) -> Result<String, PluginError> {
    Ok(json!({ "meaning": text }).to_string())
}

fn params(call: &DaemonCall) -> Value {
    serde_json::from_str(&call.params).unwrap()
}

#[test]
fn pressed_it_shows_the_lookup_at_once_then_the_meaning_the_daemon_part_gives() {
    let host = FakeHost::new();
    let text = "同じ操作を何度繰り返しても、結果が最初の 1 回と同じになる性質のこと。";
    host.on_daemon_call(move |_| meaning(text));
    let view = Meaning::new(INSTANCE.into(), selection("冪等").into());

    // Before it is pressed: nothing is asked of the daemon part.
    assert_eq!(tree(&view), before_pressed());
    assert!(host.daemon_calls().is_empty());

    // Pressed: handle returns at once, and render shows that it looks the meaning up, before the daemon part answers.
    handle(&view, &host, "ask").unwrap();
    assert_eq!(tree(&view), looking_up());
    assert_eq!(host.invalidated(), [INSTANCE]);
    assert!(host.daemon_calls().is_empty());
    assert_eq!(host.pending_tasks(), 1);

    // The daemon part of the working server of the reply's session is asked, with the word and the text around it, as
    // the method meaning takes them; its answer is drawn.
    host.run_tasks();
    let calls = host.daemon_calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        (calls[0].machine.as_str(), calls[0].method.as_str()),
        ("machine-2", "meaning")
    );
    assert_eq!(
        params(&calls[0]),
        json!({ "word": "冪等", "before": "この処理は", "after": "なので、二度呼んでも同じです。" })
    );
    assert_eq!(host.invalidated(), [INSTANCE, INSTANCE]);
    assert_eq!(tree(&view), answered("冪等", text));

    // Copy: the meaning, and a toast that says so.
    handle(&view, &host, "copy").unwrap();
    assert_eq!(
        host.screen_actions(),
        [
            ScreenAction::CopyText(text.into()),
            ScreenAction::Toast("意味をコピーしました".into())
        ]
    );

    // Retry: the daemon part is asked again.
    host.on_daemon_call(|_| meaning("別の答え。"));
    handle(&view, &host, "retry").unwrap();
    assert_eq!(tree(&view), looking_up());
    host.run_tasks();
    assert_eq!(host.daemon_calls().len(), 2);
    assert_eq!(tree(&view), answered("冪等", "別の答え。"));
}

#[test]
fn a_call_that_fails_draws_why_and_retry_asks_again() {
    let host = FakeHost::new();
    let view = Meaning::new(INSTANCE.into(), selection("冪等").into());

    // A user error (the working server is not connected, Claude Code failed there): as it says.
    host.on_daemon_call(|_| Err(PluginError::user("意味を、時間内に調べられませんでした。")));
    handle(&view, &host, "ask").unwrap();
    host.run_tasks();
    assert_eq!(tree(&view), failed("意味を、時間内に調べられませんでした。"));

    // An internal error, or an answer that is not the method's: what failed is not for the person.
    host.on_daemon_call(|_| Err(PluginError::internal("trap")));
    handle(&view, &host, "retry").unwrap();
    host.run_tasks();
    assert_eq!(tree(&view), failed("意味を調べられませんでした。"));
    host.on_daemon_call(|_| Ok(r#"{"answer":"x"}"#.into()));
    handle(&view, &host, "retry").unwrap();
    host.run_tasks();
    assert_eq!(tree(&view), failed("意味を調べられませんでした。"));

    host.on_daemon_call(|_| meaning("同じ結果になること。"));
    handle(&view, &host, "retry").unwrap();
    assert_eq!(tree(&view), looking_up());
    host.run_tasks();
    assert_eq!(host.daemon_calls().len(), 4);
    assert_eq!(tree(&view), answered("冪等", "同じ結果になること。"));
}

#[test]
fn with_no_working_server_answering_it_draws_why() {
    // The fake host answers no call (a working server not connected): the host's user error is drawn.
    let host = FakeHost::new();
    let view = Meaning::new(INSTANCE.into(), selection("冪等").into());
    handle(&view, &host, "ask").unwrap();
    host.run_tasks();
    let shown = tree(&view);
    assert_eq!(shown["nodes"][0]["part"]["val"]["tone"], "danger");
    assert_ne!(shown, failed("意味を調べられませんでした。"));
}

#[test]
fn a_selection_of_no_session_is_not_looked_up() {
    // No session: no working server to ask.
    let host = FakeHost::new();
    host.on_daemon_call(|_| meaning("意味。"));
    let view = Meaning::new(
        INSTANCE.into(),
        ViewContext {
            session: None,
            ..selection("冪等")
        }
        .into(),
    );
    handle(&view, &host, "ask").unwrap();
    host.run_tasks();
    assert!(host.daemon_calls().is_empty());
    assert_eq!(
        tree(&view),
        failed("どのマシンの回答かが分からないため、意味を調べられませんでした。")
    );
}

#[test]
fn pressing_again_while_it_looks_up_does_not_ask_twice() {
    let host = FakeHost::new();
    host.on_daemon_call(|_| meaning("意味。"));
    let view = Meaning::new(INSTANCE.into(), selection("冪等").into());
    handle(&view, &host, "ask").unwrap();
    handle(&view, &host, "retry").unwrap();
    host.run_tasks();
    assert_eq!(host.daemon_calls().len(), 1);
}
