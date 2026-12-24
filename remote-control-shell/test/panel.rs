// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The shell panel of a session: what it shows, and what it asks of the screen when "終了" is pressed and when the shell
// ended. The terminal itself (keys, screen, reconnecting) is Gasho's.

use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::testing::{FakeHost, FakeView};
use gasho_plugin::tree::{Part, Press, action};
use gasho_plugin::view::{GithubRepo, ScreenAction, Session, ViewContext};
use gasho_plugin_remote_control_shell::Panel;
use serde_json::{Value, json};

fn session(agent: &str, github: bool) -> Session {
    Session {
        id: "s1".into(),
        machine: "m1".into(),
        agent: agent.into(),
        cwd: "/work/app".into(),
        github: github.then(|| GithubRepo {
            owner: "acme".into(),
            name: "app".into(),
        }),
        ..Session::default()
    }
}

fn panel(host: &FakeHost, session: Session) -> FakeView<Panel> {
    host.machine("m1", "mac");
    host.view(ViewContext {
        slot: "session-panel".into(),
        id: "shell".into(),
        session: Some(session),
        ..ViewContext::default()
    })
}

fn manifest() -> Value {
    serde_json::from_str(include_str!("../gasho-plugin.json")).unwrap()
}

#[test]
fn every_session_has_the_button_where_it_was_whatever_its_agent_and_its_repository() {
    // No `when` and no `agents`: every session has it.
    assert_eq!(
        manifest()["wasm"]["contributes"],
        json!({ "sessionPanel": [{
            "id": "shell",
            "label": "シェル",
            "icon": "square-terminal",
            "title": "このセッションのフォルダーのターミナルを開く（出力は会話に入らない）",
            "order": 450,
        }] })
    );
}

#[test]
fn it_shows_the_sessions_terminal_as_high_as_the_panel_under_the_working_server_and_the_folder() {
    for (agent, github) in [("claude", true), ("codex", false)] {
        let host = FakeHost::new();
        let tree = panel(&host, session(agent, github)).render();
        let head = tree.header.as_ref().unwrap();
        assert_eq!(
            (head.title.as_str(), head.subtitle.as_deref()),
            ("シェル", Some("mac · /work/app"))
        );
        assert!(tree.fill);
        let Part::Terminal(terminal) = &tree.nodes.last().unwrap().part else {
            panic!("the terminal is all there is below the head");
        };
        assert_eq!(
            (terminal.session.machine.as_str(), terminal.session.session_id.as_str()),
            ("m1", "s1")
        );
    }
}

/// What the button of the head sends when it is pressed, and the terminal when its shell ended.
fn sends(view: &FakeView<Panel>) -> (String, String) {
    let tree = view.render();
    let [button] = tree.header.as_ref().unwrap().actions[..] else {
        panic!("one button is in the head");
    };
    let Part::Button(button) = &tree.nodes[button as usize].part else {
        panic!("it is a button");
    };
    assert_eq!((button.label.as_str(), button.confirm.is_none()), ("終了", true));
    let Press::Action(end) = &button.press else {
        panic!("it sends an action");
    };
    let Part::Terminal(terminal) = &tree.nodes.last().unwrap().part else {
        panic!("the terminal is there");
    };
    (end.clone(), terminal.on_exit.clone().unwrap())
}

#[test]
fn it_ends_the_shell_as_soon_as_the_button_is_pressed_without_asking() {
    let host = FakeHost::new();
    let view = panel(&host, session("claude", true));
    view.handle(action(sends(&view).0)).unwrap();
    // It closes once the shell ended, not before.
    let end = ScreenAction::EndTerminal {
        machine: "m1".into(),
        session_id: "s1".into(),
    };
    assert_eq!(view.screen_actions(), [end]);
}

#[test]
fn it_says_why_the_shell_could_not_be_ended_and_stays_open() {
    let host = FakeHost::new();
    host.without_permission("terminal");
    let view = panel(&host, session("claude", true));
    let refused = view.handle(action(sends(&view).0));
    assert!(
        matches!(&refused, Err(PluginError::User(why)) if why.contains("terminal")),
        "{refused:?}"
    );
    assert_eq!(view.screen_actions(), []);
}

#[test]
fn it_closes_once_the_shell_ended_on_every_screen_that_shows_it() {
    let host = FakeHost::new();
    // The app tells each of them, and of a connection that was lost none.
    let views = [
        panel(&host, session("claude", true)),
        panel(&host, session("claude", true)),
    ];
    for view in &views {
        view.handle(action(sends(view).1)).unwrap();
        assert_eq!(view.screen_actions(), [ScreenAction::ClosePanel]);
    }
}

#[test]
fn a_second_press_within_3_seconds_asks_for_nothing_more() {
    let host = FakeHost::new();
    let view = panel(&host, session("claude", true));
    let end = |id: &str| ScreenAction::EndTerminal {
        machine: "m1".into(),
        session_id: id.into(),
    };
    let press = |view: &FakeView<Panel>| view.handle(action(sends(view).0)).unwrap();
    press(&view);
    host.advance(Duration::from_millis(2_999));
    press(&view);
    assert_eq!(view.screen_actions(), [end("s1")]);
    // Another shell is ended at once, and one that did not end (the connection was lost) when it is pressed again later.
    view.change(|c| c.session.as_mut().unwrap().id = "s2".into());
    press(&view);
    host.advance(Duration::from_secs(3));
    press(&view);
    assert_eq!(view.screen_actions(), [end("s1"), end("s2"), end("s2")]);
}

#[test]
fn what_comes_of_the_tree_of_another_session_is_of_that_one() {
    let host = FakeHost::new();
    let view = panel(&host, session("claude", true));
    let (end, ended) = sends(&view);
    view.change(|c| c.session.as_mut().unwrap().id = "s2".into());
    // Pressed before the new tree showed: the shell that it was beside ends, and the panel is not that one's any more.
    view.handle(action(end)).unwrap();
    view.handle(action(ended)).unwrap();
    let end = ScreenAction::EndTerminal {
        machine: "m1".into(),
        session_id: "s1".into(),
    };
    assert_eq!(view.screen_actions(), [end]);
}

#[test]
fn it_needs_the_terminal_alone_and_has_no_javascript() {
    let m = manifest();
    assert_eq!(m["permissions"], json!(["terminal"]));
    assert_eq!(m["wasm"]["permissions"], Value::Null);
    assert_eq!((&m["web"], &m["daemon"]), (&Value::Null, &Value::Null));
}
