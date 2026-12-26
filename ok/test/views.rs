// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What OK shows: the prompts below the latest reply's card, and the history in the settings.

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use gasho_plugin::daemon::DaemonPlugin;
use gasho_plugin::daemon::process::Output;
use gasho_plugin::daemon::sessions::Message;
use gasho_plugin::testing::{FakeHost, FakeView};
use gasho_plugin::tree::{EventValue, Part, Press, UiEvent, WitTree};
use gasho_plugin::view::{ScreenAction, Session, ViewContext};
use gasho_plugin::{ExecError, PluginError};
use gasho_plugin_ok::Ok as Plugin;
use serde_json::{Value, json};

type Shown = FakeView<<Plugin as DaemonPlugin>::View>;

const SECOND: Duration = Duration::from_secs(1);
const PREDICTING: &str = "次の指示を予測しています…";

fn session(id: &str, status: &str, at: u64) -> Session {
    Session {
        id: id.into(),
        machine: "m1".into(),
        agent: "claude".into(),
        cwd: "/work/app".into(),
        managed: true,
        status: status.into(),
        last_activity_at: Some(at),
        ..Default::default()
    }
}

fn said(id: &str, role: &str, text: &str) -> Message {
    Message {
        id: Some(id.into()),
        role: role.into(),
        text: text.into(),
        at: None,
    }
}

/// The conversation of every session: a request, and the reply `reply`.
fn replied(host: &FakeHost, reply: &'static str) {
    host.on_messages(move |_| {
        Ok(vec![
            said("u1", "user", "直して"),
            said(reply, "assistant", "直しました。"),
        ])
    });
}

/// What Claude Code suggests.
fn suggests(host: &FakeHost, prompts: &'static [&'static str]) {
    host.on_run(move |_| {
        Ok(Output {
            stdout: json!({ "result": json!(prompts).to_string() }).to_string(),
            stderr: String::new(),
        })
    });
}

/// The working server m1, with the session s1 that replied "r1" and waits.
fn host() -> FakeHost {
    let host = FakeHost::new();
    fs::create_dir_all(host.data_dir()).unwrap();
    host.machine("m1", "mac").sessions(&[session("s1", "idle", 1000)]);
    replied(&host, "r1");
    suggests(&host, &["はい、進めて", "テストも足して"]);
    host
}

/// The sessions are these now.
fn now(host: &FakeHost, sessions: &[Session]) {
    host.sessions(sessions);
    Plugin::changed("sessions".into(), None);
    host.run_tasks();
}

fn open_with(host: &FakeHost, session: Session) -> Shown {
    let view = host.view(ViewContext {
        slot: "reply-card-end".into(),
        id: "suggestions".into(),
        session: Some(session),
        ..Default::default()
    });
    host.run_tasks();
    view
}

/// The place below the latest reply of s1, as one more screen shows it.
fn open(host: &FakeHost) -> Shown {
    open_with(host, session("s1", "idle", 1000))
}

fn is_empty(view: &Shown) -> bool {
    view.render().nodes.is_empty()
}

fn says(tree: &WitTree) -> Vec<String> {
    let texts = tree.nodes.iter().filter_map(|n| match &n.part {
        Part::Text(t) => Some(t.text.clone()),
        Part::Progress(p) => p.label.clone(),
        _ => None,
    });
    texts.collect()
}

struct Button {
    label: String,
    /// What it is called when it has an icon only, else what it shows when pointed at.
    tooltip: String,
    action: String,
    disabled: bool,
    /// Its key, and for how many milliseconds it is held.
    key: Option<(String, u32)>,
}

fn buttons(view: &Shown) -> Vec<Button> {
    let nodes = view.render().nodes.into_iter();
    let buttons = nodes.filter_map(|n| match n.part {
        Part::Button(b) => Some(Button {
            label: b.label,
            tooltip: b.tooltip.unwrap_or_default(),
            action: match b.press {
                Press::Action(action) => action,
                other => panic!("{other:?}"),
            },
            disabled: b.disabled,
            key: b.shortcut.map(|s| (s.key, s.hold_ms)),
        }),
        _ => None,
    });
    buttons.collect()
}

fn prompts(view: &Shown) -> Vec<String> {
    let of_prompts = buttons(view).into_iter().filter(|b| b.key.is_some());
    of_prompts.map(|b| b.label).collect()
}

/// The press of the button that has `text` in its label, or is called it.
fn press(view: &Shown, text: &str) -> UiEvent {
    let found = buttons(view)
        .into_iter()
        .find(|b| b.label.contains(text) || (b.label.is_empty() && b.tooltip == text));
    let found = found.unwrap_or_else(|| panic!("no button {text}"));
    assert!(!found.disabled, "{text} cannot be pressed");
    UiEvent {
        action: found.action,
        key: None,
        value: EventValue::None,
    }
}

fn click(host: &FakeHost, view: &Shown, text: &str) {
    view.handle(press(view, text)).unwrap();
    host.run_tasks();
}

/// The texts sent from the screen of `view`, each to s1 of m1.
fn sent(view: &Shown) -> Vec<String> {
    let actions = view.screen_actions().into_iter().map(|a| match a {
        ScreenAction::SendInput {
            machine,
            session_id,
            text,
        } => {
            assert_eq!((machine.as_str(), session_id.as_str()), ("m1", "s1"));
            text
        }
        other => panic!("{other:?}"),
    });
    actions.collect()
}

// 完了の条件 1
#[test]
fn it_shows_only_below_a_reply_of_a_claude_code_session_started_from_gasho_that_waits() {
    let host = host();
    let of = |change: &dyn Fn(&mut Session)| {
        let mut s = session("s1", "idle", 1000);
        change(&mut s);
        host.sessions(&[s.clone()]);
        open_with(&host, s)
    };
    assert!(is_empty(&of(&|s| s.status = "busy".into())));
    assert!(is_empty(&of(&|s| s.status = "waiting".into())));
    assert!(is_empty(&of(&|s| s.managed = false)));
    assert!(is_empty(&of(&|s| s.agent = "codex".into())));
    assert!(host.runs().is_empty() && host.messages_read().is_empty());
    let view = of(&|_| ());
    assert_eq!(prompts(&view).len(), 2);

    // While Claude works on, and once it waits again.
    now(&host, &[session("s1", "busy", 1500)]);
    assert!(is_empty(&view));
    replied(&host, "r2");
    now(&host, &[session("s1", "idle", 2000)]);
    assert_eq!(prompts(&view).len(), 2);
    assert_eq!(host.runs().len(), 2);
}

// 完了の条件 2
#[test]
fn it_says_that_it_predicts_and_then_shows_the_prompts_with_their_numbers() {
    let host = host();
    host.answers_after(5 * SECOND);
    let view = open(&host);
    assert_eq!(says(&view.render()), [PREDICTING]);
    host.advance(10 * SECOND);
    assert_eq!(says(&view.render()), [] as [&str; 0]);
    assert_eq!(prompts(&view), ["1　はい、進めて", "2　テストも足して"]);
    assert!(host.invalidated().contains(&view.instance().to_owned()));
}

#[test]
fn why_it_could_not_predict_shows_with_another_try() {
    let host = host();
    host.on_run(|_| Err(ExecError::exited(1, "", "使えません")));
    let view = open(&host);
    assert_eq!(says(&view.render()), ["次の指示を予測できませんでした（使えません）。"]);
    suggests(&host, &["はい、進めて"]);
    host.answers_after(SECOND);
    click(&host, &view, "もう一度");
    assert_eq!(says(&view.render()), [PREDICTING]);
    host.advance(2 * SECOND);
    assert_eq!(prompts(&view), ["1　はい、進めて"]);
    assert_eq!(host.runs().len(), 2);
}

#[test]
fn a_conversation_that_cannot_be_read_says_why() {
    let host = host();
    host.on_messages(|_| Err(PluginError::user("セッションの会話を読めませんでした：x")));
    assert_eq!(says(&open(&host).render()), ["セッションの会話を読めませんでした：x"]);
}

#[test]
fn nothing_shows_when_there_is_nothing_to_suggest_or_no_reply_yet() {
    let host = host();
    suggests(&host, &[]);
    let view = open(&host);
    assert!(is_empty(&view), "{:?}", says(&view.render()));
    host.on_messages(|_| Ok(vec![said("u1", "user", "直して")]));
    now(&host, &[session("s1", "idle", 2000)]);
    assert!(is_empty(&view));
}

// 完了の条件 3
#[test]
fn a_prompt_pressed_goes_as_the_person_s_own_message_once_and_the_prompts_go() {
    let host = host();
    let (one, two) = (open(&host), open(&host));
    let on_the_other = press(&two, "はい、進めて");
    click(&host, &one, "テストも足して");
    assert_eq!(sent(&one), ["テストも足して"]);
    assert!(is_empty(&one) && is_empty(&two));
    // Pressed on the other screen before it was drawn again.
    two.handle(on_the_other).unwrap();
    assert_eq!(sent(&two), [] as [&str; 0]);
}

#[test]
fn the_prompts_come_back_when_the_message_did_not_reach_the_session() {
    let host = host();
    let view = open(&host);
    click(&host, &view, "テストも足して");
    host.advance(29 * SECOND);
    assert!(is_empty(&view));
    host.advance(2 * SECOND);
    assert_eq!(prompts(&view).len(), 2);

    // It reached it: they do not, though Claude answers in no time.
    click(&host, &view, "テストも足して");
    now(&host, &[session("s1", "busy", 1500)]);
    now(&host, &[session("s1", "idle", 1600)]);
    host.advance(60 * SECOND);
    assert!(is_empty(&view));
}

#[test]
fn the_prompts_stay_away_while_the_message_still_waits_for_the_session() {
    let host = host();
    let view = open(&host);
    click(&host, &view, "テストも足して");
    // It wakes the session, or is in the queue of one that works on.
    let queued = |n: u32| Session {
        pending_inputs: n,
        ..session("s1", "idle", 1000)
    };
    now(&host, &[queued(1)]);
    host.advance(100 * SECOND);
    assert!(is_empty(&view));
    // It went to the session, which has yet to begin.
    now(&host, &[queued(0)]);
    host.advance(25 * SECOND);
    assert!(is_empty(&view));
    host.advance(6 * SECOND);
    assert_eq!(prompts(&view).len(), 2);
}

#[test]
fn without_the_permission_to_send_it_says_why_and_the_prompts_stay() {
    let host = host();
    host.without_permission("session.input");
    let view = open(&host);
    assert!(view.handle(press(&view, "はい、進めて")).is_err());
    assert_eq!(prompts(&view).len(), 2);
}

#[test]
fn a_prompt_of_the_reply_before_is_not_sent() {
    let host = host();
    let view = open(&host);
    let before = press(&view, "はい、進めて");
    replied(&host, "r2");
    now(&host, &[session("s1", "idle", 2000)]);
    let refused = view.handle(before.clone()).unwrap_err();
    assert_eq!(refused.message(), "次の返答が届いたので、送りませんでした。");
    now(&host, &[session("s1", "busy", 2500)]);
    assert!(view.handle(before).is_err());
    assert_eq!(sent(&view), [] as [&str; 0]);
}

// 完了の条件 4
#[test]
fn each_prompt_has_the_key_of_its_number_held_for_the_time_of_the_setting() {
    let host = host();
    let held = |settings: Value| {
        host.settings(settings);
        let all = buttons(&open(&host)).into_iter().filter(|b| b.key.is_some());
        all.map(|b| (b.key.unwrap(), b.tooltip)).collect::<Vec<_>>()
    };
    assert_eq!(
        held(json!({})),
        [
            (
                ("1".to_owned(), 2500),
                "「はい、進めて」を送る（1 のキーを 2.5 秒押し続けても送る）".to_owned()
            ),
            (
                ("2".to_owned(), 2500),
                "「テストも足して」を送る（2 のキーを 2.5 秒押し続けても送る）".to_owned()
            ),
        ]
    );
    let first = |seconds: Value| held(json!({ "holdSeconds": seconds })).remove(0);
    assert!(first(json!(1)).1.contains("1 秒押し続けても送る"));
    for (seconds, ms) in [
        (json!(1.5), 1500),
        (json!(0), 500),
        (json!(60), 10_000),
        (json!("3"), 2500),
    ] {
        assert_eq!(first(seconds).0.1, ms);
    }
}

#[test]
fn the_time_to_hold_changes_with_the_setting_while_it_shows() {
    let host = host();
    let view = open(&host);
    assert_eq!(buttons(&view)[0].key, Some(("1".into(), 2500)));
    let drawn = host.invalidated().len();
    host.settings(json!({ "holdSeconds": 4 }));
    Plugin::changed("settings".into(), None);
    host.run_tasks();
    assert!(host.invalidated()[drawn..].contains(&view.instance().to_owned()));
    assert_eq!(buttons(&view)[0].key, Some(("1".into(), 4000)));
    assert_eq!(host.runs().len(), 1, "nothing is predicted anew");
}

#[test]
fn nine_prompts_have_the_keys_up_to_9() {
    let host = host();
    host.settings(json!({ "count": 9 }));
    suggests(&host, &["a", "b", "c", "d", "e", "f", "g", "h", "i"]);
    let view = open(&host);
    let keys = buttons(&view).into_iter().filter_map(|b| b.key).map(|(key, _)| key);
    assert_eq!(keys.collect::<Vec<_>>().join(""), "123456789");
}

// 完了の条件 5
#[test]
fn put_away_on_one_screen_they_stay_away_on_all_until_the_next_reply() {
    let host = host();
    let (one, two) = (open(&host), open(&host));
    click(&host, &one, "候補を閉じる");
    assert!(is_empty(&one) && is_empty(&two));
    assert!(host.invalidated().contains(&two.instance().to_owned()));
    // The time of the last activity goes on without a reply (a command such as /context): nothing shows, nor is said.
    host.answers_after(SECOND);
    now(&host, &[session("s1", "busy", 1500)]);
    now(&host, &[session("s1", "idle", 1600)]);
    assert!(is_empty(&one));
    host.advance(5 * SECOND);
    assert!(is_empty(&one) && is_empty(&open(&host)));
    assert_eq!(host.runs().len(), 1);
    // Drawn anew, as the card of each reply is.
    drop((one, two));
    assert!(is_empty(&open(&host)));

    replied(&host, "r2");
    now(&host, &[session("s1", "idle", 2000)]);
    let next = open(&host);
    host.advance(SECOND);
    assert_eq!(says(&next.render()), [PREDICTING]);
    host.advance(SECOND);
    assert_eq!(prompts(&next).len(), 2);
}

// 完了の条件 6
#[test]
fn screens_that_show_the_same_reply_share_one_prediction() {
    let host = host();
    host.answers_after(5 * SECOND);
    let one = open(&host);
    host.advance(7 * SECOND);
    let two = open(&host);
    assert_eq!(says(&two.render()), [PREDICTING]);
    host.advance(5 * SECOND);
    assert_eq!((prompts(&one), prompts(&one).len()), (prompts(&two), 2));
    drop((one, two));
    assert_eq!(prompts(&open(&host)).len(), 2);
    assert_eq!((host.runs().len(), host.messages_read().len()), (1, 1));
}

// 完了の条件 7
#[test]
fn a_new_reply_takes_away_the_prompts_of_the_one_before_and_has_its_own() {
    let host = host();
    let view = open(&host);
    replied(&host, "r2");
    suggests(&host, &["push して"]);
    host.answers_after(SECOND);
    now(&host, &[session("s1", "idle", 2000)]);
    // Until the conversation is read, it is not known whether there is a new one: they stay, and cannot be sent.
    assert!(buttons(&view).iter().filter(|b| b.key.is_some()).all(|b| b.disabled));
    assert_eq!(prompts(&view).len(), 2);
    host.advance(SECOND);
    assert_eq!(
        (says(&view.render()), prompts(&view).len()),
        (vec![PREDICTING.into()], 0)
    );
    host.advance(SECOND);
    assert_eq!(prompts(&view), ["1　push して"]);
}

#[test]
fn the_prompts_are_ready_again_when_the_time_went_on_without_a_new_reply() {
    let host = host();
    let view = open(&host);
    now(&host, &[session("s1", "idle", 2000)]);
    assert!(buttons(&view).iter().all(|b| !b.disabled));
    assert_eq!((prompts(&view).len(), host.runs().len()), (2, 1));
}

#[test]
fn another_session_has_its_own_prompts() {
    let host = host();
    let view = open(&host);
    let to_s1 = press(&view, "はい、進めて");
    host.on_messages(|_| Ok(vec![said("other", "assistant", "調べました。")]));
    suggests(&host, &["続けて"]);
    now(&host, &[session("s1", "idle", 1000), session("s2", "idle", 1000)]);
    view.change(|c| c.session = Some(session("s2", "idle", 1000)));
    host.run_tasks();
    assert_eq!(prompts(&view), ["1　続けて"]);
    // Pressed before it was drawn for the other session: it goes to the one it was shown for.
    view.handle(to_s1).unwrap();
    assert_eq!(sent(&view), ["はい、進めて"]);
    assert_eq!(prompts(&view), ["1　続けて"]);
}

fn history(host: &FakeHost) -> PathBuf {
    PathBuf::from(host.data_dir()).join("history.json")
}

// 完了の条件 8
#[test]
fn what_was_sent_after_the_prompts_is_kept_as_an_example() {
    let host = host();
    let view = open(&host);
    click(&host, &view, "テストも足して");
    host.on_messages(|_| {
        Ok(vec![
            said("r1", "assistant", "直しました。"),
            said("u2", "user", "テストも足して"),
            said("r2", "assistant", "足しました。"),
        ])
    });
    now(&host, &[session("s1", "idle", 2000)]);
    let kept: Value = serde_json::from_slice(&fs::read(history(&host)).unwrap()).unwrap();
    assert_eq!(
        kept["examples"],
        json!([{
            "cwd": "/work/app", "at": 1000, "reply": "直しました。",
            "prompts": ["はい、進めて", "テストも足して"], "sent": "テストも足して", "picked": 2,
        }])
    );
    assert_eq!(kept["pending"]["s1"]["at"], 2000);
}

fn settings(host: &FakeHost) -> Shown {
    let view = host.view(ViewContext {
        slot: "settings".into(),
        id: "settings".into(),
        ..Default::default()
    });
    host.run_tasks();
    view
}

fn keep_examples(host: &FakeHost, n: usize) {
    let example = json!({ "cwd": "/w", "at": 1, "reply": "r", "prompts": ["a"], "sent": "a", "picked": 1 });
    let kept = json!({ "examples": vec![example; n], "pending": {} });
    fs::write(history(host), kept.to_string()).unwrap();
}

// 完了の条件 9
#[test]
fn the_settings_count_the_history_and_remove_it_once_the_person_says_so() {
    let host = host();
    keep_examples(&host, 42);
    let view = settings(&host);
    assert!(says(&view.render()).iter().any(|t| t == "42 件（1,000 件まで）"));
    let remove = view.render().nodes.into_iter().find_map(|n| match n.part {
        Part::Button(b) => Some(b),
        _ => None,
    });
    let remove = remove.unwrap();
    assert_eq!(remove.label, "記録を消す");
    let confirm = remove.confirm.unwrap();
    assert_eq!(
        (confirm.text.as_str(), confirm.button.as_deref()),
        ("42 件の記録を消します。", Some("消す"))
    );
    click(&host, &view, "記録を消す");
    assert!(!history(&host).exists());
    assert!(
        says(&view.render())
            .iter()
            .any(|t| t == "記録はありません（1,000 件まで）")
    );
    assert!(buttons(&view)[0].disabled);
}

#[test]
fn a_history_that_cannot_be_removed_stays_counted_and_the_person_is_told() {
    let host = host();
    keep_examples(&host, 3);
    let view = settings(&host);
    let remove = press(&view, "記録を消す");
    // A folder in its place cannot be removed as a file.
    fs::remove_file(history(&host)).unwrap();
    fs::create_dir(history(&host)).unwrap();
    assert!(view.handle(remove).is_err());
    assert!(says(&view.render()).iter().any(|t| t == "3 件（1,000 件まで）"));
}
