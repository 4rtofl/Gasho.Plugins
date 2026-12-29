// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The tile "GitHub" of the home screen on a fake host: which repositories it has, in which order, and when it counts.

mod drawn;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use drawn::{button, goes_to, says, texts, tone_of};
use gasho_plugin::PluginError;
use gasho_plugin::daemons::{DaemonCall, WorkingServer};
use gasho_plugin::hub::HubPlugin;
use gasho_plugin::testing::{FakeHost, FakeView};
use gasho_plugin::tree::{Part, TextStyle, Tone, WitTree};
use gasho_plugin::view::{GithubRepo, MachineInfo, Session, SessionRepo, ViewContext};
use gasho_plugin_git::Git;
use serde_json::{Value, json};

const MINUTE: Duration = Duration::from_secs(60);

fn github(path: &str) -> GithubRepo {
    let (owner, name) = path.split_once('/').unwrap();
    GithubRepo {
        owner: owner.into(),
        name: name.into(),
    }
}

/// A session started from Gasho, which did something at `at`.
fn session(id: &str, repo: &str, status: &str, at: u64) -> Session {
    Session {
        id: id.into(),
        machine: "m1".into(),
        cwd: "/work".into(),
        managed: true,
        status: status.into(),
        github: Some(github(repo)),
        last_activity_at: Some(at),
        ..Session::default()
    }
}

fn server(id: &str, online: bool, enabled: bool) -> WorkingServer {
    WorkingServer {
        machine: MachineInfo {
            id: id.into(),
            name: id.into(),
        },
        online,
        plugin_version: enabled.then(|| "1.3.0".into()),
        ..WorkingServer::default()
    }
}

fn host() -> FakeHost {
    let host = FakeHost::new();
    host.working_servers(&[server("m1", true, true)]);
    counts(&host, 3, 1);
    host
}

/// So many issues and pull requests are open from now on.
fn counts(host: &FakeHost, issues: usize, pulls: usize) {
    host.on_daemon_call(move |c| {
        let n = if asked(c)["kind"] == "issues" { issues } else { pulls };
        Ok(answer(n, json!({ "truncated": false })))
    });
}

fn answer(n: usize, more: Value) -> String {
    let mut answer = more;
    answer["items"] = vec![json!({}); n].into();
    answer.to_string()
}

fn asked(call: &DaemonCall) -> Value {
    serde_json::from_str(&call.params).unwrap()
}

fn tile(host: &FakeHost) -> FakeView<<Git as HubPlugin>::View> {
    let view = host.view(ViewContext {
        slot: "home-tile".into(),
        id: "repos".into(),
        ..ViewContext::default()
    });
    host.run_tasks();
    view
}

/// The repositories, in order.
fn repos(tree: &WitTree) -> Vec<&str> {
    let all = drawn::nodes(tree).into_iter();
    all.filter_map(|n| match &n.part {
        Part::Text(t) if t.style == TextStyle::Strong => Some(t.text.as_str()),
        _ => None,
    })
    .collect()
}

fn badges(tree: &WitTree) -> [&str; 2] {
    ["Issues", "Pull requests"].map(|b| button(tree, b).unwrap().badge.as_deref().unwrap())
}

#[test]
fn has_each_repository_once_those_that_wait_first_then_those_that_work_then_the_latest() {
    let host = host();
    host.sessions(&[
        session("s1", "o/idle-new", "idle", 90),
        session("s2", "o/idle-old", "idle", 10),
        session("s3", "o/busy", "busy", 20),
        session("s4", "O/Idle-New", "waiting", 5),
        session("s5", "o/waits", "waiting", 50),
        session("s6", "o/unknown", "unknown", 99),
        // Not started from Gasho, and on a working server that is not connected.
        Session {
            managed: false,
            ..session("s7", "o/other", "waiting", 99)
        },
        Session {
            machine: "m2".into(),
            ..session("s8", "o/away", "waiting", 99)
        },
    ]);
    host.working_servers(&[server("m1", true, true), server("m2", false, true)]);
    let view = tile(&host);
    let tree = view.render();
    assert_eq!(
        repos(&tree),
        ["o/waits", "O/Idle-New", "o/busy", "o/idle-old", "o/unknown"]
    );
}

#[test]
fn a_count_opens_the_list_beside_the_session_it_was_read_through() {
    let host = host();
    let repo = |path: &str, on: &str| SessionRepo {
        path: path.into(),
        dir: format!("/work/{path}"),
        github: Some(github(on)),
        branch: None,
    };
    host.sessions(&[Session {
        repos: vec![repo("app", "o/app"), repo("lib", "o/lib")],
        github: None,
        ..session("s1", "o/app", "idle", 1)
    }]);
    let view = tile(&host);
    let tree = view.render();
    assert_eq!((repos(&tree), badges(&tree)), (vec!["o/app", "o/lib"], ["3", "1"]));
    assert_eq!(
        goes_to(&button(&tree, "Pull requests").unwrap().press),
        ("m1/s1/pulls".into(), vec![("repo", "app")])
    );
    assert_eq!(
        goes_to(&button(&tree, "Issues").unwrap().press),
        ("m1/s1/issues".into(), vec![("repo", "app")])
    );
    let calls = host.daemon_calls();
    assert_eq!(
        (calls.len(), calls[0].machine.as_str(), calls[0].method.as_str()),
        (4, "m1", "list")
    );
    assert!(
        calls
            .iter()
            .any(|c| asked(c) == json!({ "kind": "issues", "session": "s1", "repo": "lib" }))
    );
}

#[test]
fn says_what_is_not_a_plain_number() {
    let host = host();
    host.sessions(&[session("s1", "o/app", "idle", 1)]);
    host.on_daemon_call(|c| {
        Ok(match asked(c)["kind"].as_str() {
            Some("issues") => answer(0, json!({ "truncated": false, "disabled": true })),
            _ => answer(50, json!({ "truncated": true })),
        })
    });
    let view = tile(&host);
    assert_eq!(badges(&view.render()), ["無効", "50+"]);
}

#[test]
fn says_why_a_list_could_not_be_read_and_does_not_ask_again_by_itself() {
    let host = host();
    host.sessions(&[session("s1", "o/app", "idle", 1)]);
    host.on_daemon_call(|_| Err(PluginError::user("gh にログインしていません。")));
    let view = tile(&host);
    let tree = view.render();
    assert_eq!(badges(&tree), ["-", "-"]);
    assert_eq!(tone_of(&tree, "gh にログインしていません。"), Some(Tone::Danger));
    host.advance(11 * MINUTE);
    assert_eq!(host.daemon_calls().len(), 2);
}

#[test]
fn asks_nothing_of_a_working_server_whose_plugin_is_off() {
    let host = host();
    host.working_servers(&[server("m1", true, false)]);
    host.sessions(&[session("s1", "o/app", "idle", 1)]);
    let view = tile(&host);
    assert_eq!((badges(&view.render()), host.daemon_calls().len()), (["-", "-"], 0));
}

#[test]
fn says_so_when_no_session_is_in_a_repository_on_github() {
    let host = host();
    host.sessions(&[Session {
        github: None,
        ..session("s1", "o/app", "idle", 1)
    }]);
    let view = tile(&host);
    let tree = view.render();
    let none = "Gasho から起動したセッションのうち、GitHub のリポジトリで作業しているものはありません。";
    assert!(says(&tree, none), "{:?}", texts(&tree));
}

#[test]
fn counts_again_after_5_minutes_only_while_it_is_seen() {
    let host = host();
    host.sessions(&[session("s1", "o/app", "idle", 1)]);
    let view = tile(&host);
    let other = tile(&host);
    // Read once for both.
    assert_eq!(host.daemon_calls().len(), 2);
    counts(&host, 4, 1);
    host.advance(4 * MINUTE);
    assert_eq!(host.daemon_calls().len(), 2);
    host.advance(2 * MINUTE);
    assert_eq!((host.daemon_calls().len(), badges(&view.render())), (4, ["4", "1"]));

    for v in [&view, &other] {
        v.change(|c| c.app.visible = false);
    }
    host.advance(30 * MINUTE);
    assert_eq!(host.daemon_calls().len(), 4);
    // Seen again, it reads at once what is too old by then.
    view.change(|c| c.app.visible = true);
    host.run_tasks();
    assert_eq!(host.daemon_calls().len(), 6);
    drop((view, other));
    host.advance(30 * MINUTE);
    assert_eq!(host.daemon_calls().len(), 6);
}

#[test]
fn is_drawn_again_when_the_repositories_change_and_not_for_every_change_of_a_session() {
    let host = host();
    host.sessions(&[session("s1", "o/app", "idle", 1)]);
    let view = tile(&host);
    view.render();
    let before = host.invalidated().len();
    host.sessions(&[session("s1", "o/app", "busy", 2)]);
    Git::changed("sessions".into(), None);
    assert_eq!(host.invalidated().len(), before);

    host.sessions(&[session("s1", "o/app", "busy", 2), session("s2", "o/lib", "waiting", 3)]);
    Git::changed("sessions".into(), None);
    assert_eq!(host.invalidated()[before..], [view.instance().to_owned()]);
    view.render();
    host.run_tasks();
    let tree = view.render();
    assert_eq!((repos(&tree), badges(&tree)), (vec!["o/lib", "o/app"], ["3", "1"]));
}

#[test]
fn is_where_it_was_on_the_home_screen() {
    let manifest: Value = serde_json::from_str(include_str!("../gasho-plugin.json")).unwrap();
    assert_eq!(
        manifest["wasm"]["contributes"]["homeTile"],
        json!([{ "id": "repos", "label": "GitHub", "icon": "folder-git-2", "size": "small", "after": "operations" }])
    );
}

/// The calls that wait are not left behind: what a tile asked for ends with the part.
#[test]
fn stops_with_the_part() {
    let host = host();
    host.sessions(&[session("s1", "o/app", "idle", 1)]);
    let calls: Rc<RefCell<usize>> = Rc::default();
    let counted = calls.clone();
    host.on_daemon_call(move |_| {
        *counted.borrow_mut() += 1;
        Ok(answer(1, json!({ "truncated": false })))
    });
    let _view = tile(&host);
    host.stop();
    host.advance(30 * MINUTE);
    assert_eq!((*calls.borrow(), host.pending_tasks()), (2, 0));
}
