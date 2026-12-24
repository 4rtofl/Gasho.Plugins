// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The hub part of Session List Rewind (hub.wasm), on the SDK's fake host: the sidebar's session list
// ("session-categories") it gives from the sessions of several working servers, in the order the web part of plugin
// API 1 gives, and how it asks the apps to read it again (ui-host.refresh) when the sessions, the worktrees or the
// working servers change.

use gasho_plugin::daemons::WorkingServer;
use gasho_plugin::hub::HubPlugin;
use gasho_plugin::testing::FakeHost;
use gasho_plugin::tree::to_json;
use gasho_plugin::view::{GithubRepo, MachineInfo, Session, Worktree};
use gasho_plugin_session_list_rewind::SessionListRewind;
use serde_json::{Value, json};

fn server(id: &str) -> WorkingServer {
    WorkingServer {
        machine: MachineInfo {
            id: id.into(),
            name: id.into(),
        },
        online: true,
        ..Default::default()
    }
}

fn session(machine: &str, id: &str, cwd: &str) -> Session {
    Session {
        id: id.into(),
        machine: machine.into(),
        agent: "claude".into(),
        cwd: cwd.into(),
        managed: true,
        status: "idle".into(),
        ..Default::default()
    }
}

fn worktree(machine: &str, path: &str, repo: &str, branch: &str, sessions: &[&str]) -> Worktree {
    Worktree {
        machine: machine.into(),
        path: path.into(),
        branch: Some(branch.into()),
        repo: Some(repo.into()),
        github: Some(GithubRepo {
            owner: "4rtofl".into(),
            name: repo.rsplit('/').next().unwrap().into(),
        }),
        sessions: sessions.iter().map(|s| (*s).to_owned()).collect(),
    }
}

/// Two working servers: Gasho on both (two worktrees on mac), GashoPlugins on mac. The host gives the sessions the one
/// used last first: u1 (ubuntu's Gasho), m1 (mac's GashoPlugins), m2 and m3 (mac's Gasho, in two worktrees).
fn host() -> FakeHost {
    let host = FakeHost::new();
    host.plugin("session-list-rewind", "1.1.0");
    host.working_servers(&[server("mac"), server("ubuntu")]);
    host.sessions(&[
        session("ubuntu", "u1", "/repos/Gasho"),
        session("mac", "m1", "/repos/GashoPlugins"),
        session("mac", "m2", "/tmp/wt/feat"),
        session("mac", "m3", "/repos/Gasho"),
    ]);
    host.worktrees(&[
        worktree("mac", "/repos/Gasho", "/repos/Gasho", "main", &["m3"]),
        worktree("mac", "/tmp/wt/feat", "/repos/Gasho", "feat/x", &["m2"]),
        worktree("mac", "/repos/GashoPlugins", "/repos/GashoPlugins", "main", &["m1"]),
        worktree("ubuntu", "/repos/Gasho", "/repos/Gasho", "main", &["u1"]),
    ]);
    host
}

fn session_item(machine: &str, id: &str) -> Value {
    json!({ "part": { "tag": "session-item", "val": { "machine": machine, "sessionId": id } } })
}

/// A tree, as it was in revision 1 (plugin API 2.0 and 2.1), in revision 2: these parts are the same in both.
fn tree(nodes: Value) -> Value {
    json!({ "nodes": nodes, "fill": false })
}

/// A category of the sidebar: a group, which holds the session items before it.
fn group(id: &str, title: &str, children: &[u32]) -> Value {
    json!({ "part": { "tag": "group", "val": { "id": id, "title": title, "collapsed": false, "children": children } } })
}

#[test]
fn the_session_categories_of_several_working_servers_are_groups_of_their_session_items_in_the_order_web_js_gives() {
    // With two working servers, a heading tells its server's name after it, as web.js's dimmer text does.
    let _host = host();
    let list = SessionListRewind::contributions("session-categories".into(), None, None);
    assert_eq!(
        to_json(&list),
        tree(json!([
            session_item("ubuntu", "u1"),
            group("ubuntu\u{1f}/repos/Gasho", "Gasho · ubuntu", &[0]),
            session_item("mac", "m1"),
            group("mac\u{1f}/repos/GashoPlugins", "GashoPlugins · mac", &[2]),
            session_item("mac", "m2"),
            session_item("mac", "m3"),
            group("mac\u{1f}/repos/Gasho", "Gasho · mac", &[4, 5]),
            { "part": { "tag": "rows", "val": [1, 3, 6] } },
        ]))
    );
}

#[test]
fn a_heading_tells_its_folder_only_when_another_on_its_working_server_has_its_name_and_its_server_only_when_there_are_two()
 {
    let host = FakeHost::new();
    host.working_servers(&[server("mac")]);
    host.sessions(&[
        session("mac", "a", "/home/me/work/Gasho"),
        session("mac", "b", "/home/me/fork/Gasho"),
        session("mac", "c", "/repos/GashoPlugins"),
    ]);
    host.worktrees(&[
        worktree("mac", "/home/me/work/Gasho", "/home/me/work/Gasho", "main", &["a"]),
        worktree("mac", "/home/me/fork/Gasho", "/home/me/fork/Gasho", "main", &["b"]),
        worktree("mac", "/repos/GashoPlugins", "/repos/GashoPlugins", "main", &["c"]),
    ]);
    let titles = || {
        let list = to_json(&SessionListRewind::contributions(
            "session-categories".into(),
            None,
            None,
        ));
        list["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|n| n["part"]["tag"] == "group")
            .map(|n| n["part"]["val"]["title"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(titles(), ["Gasho · …/work", "Gasho · …/fork", "GashoPlugins"]);
    // The folder goes before the server's name, as in web.js: on a phone, only the start shows.
    host.working_servers(&[server("mac"), server("ubuntu")]);
    assert_eq!(
        titles(),
        ["Gasho · …/work · mac", "Gasho · …/fork · mac", "GashoPlugins · mac"]
    );
}

#[test]
fn it_gives_nothing_to_the_sidebars_other_lists() {
    let _host = host();
    for place in ["sidebar-badges", "worktree-groupings"] {
        assert_eq!(SessionListRewind::contributions(place.into(), None, None).nodes, []);
    }
}

#[test]
fn with_no_session_it_gives_an_empty_list() {
    let host = FakeHost::new();
    host.working_servers(&[server("mac")]);
    assert_eq!(
        to_json(&SessionListRewind::contributions(
            "session-categories".into(),
            None,
            None
        )),
        tree(json!([{ "part": { "tag": "rows", "val": [] } }]))
    );
}

#[test]
fn when_the_sessions_the_worktrees_or_the_working_servers_change_it_asks_the_apps_to_read_the_list_again() {
    let host = host();
    SessionListRewind::changed("sessions".into(), None);
    assert_eq!(host.refreshes(), 1);
    // A session started on mac: the list read again has it.
    host.sessions(&[
        session("mac", "m4", "/repos/GashoPlugins"),
        session("ubuntu", "u1", "/repos/Gasho"),
        session("mac", "m1", "/repos/GashoPlugins"),
    ]);
    host.worktrees(&[
        worktree(
            "mac",
            "/repos/GashoPlugins",
            "/repos/GashoPlugins",
            "main",
            &["m1", "m4"],
        ),
        worktree("ubuntu", "/repos/Gasho", "/repos/Gasho", "main", &["u1"]),
    ]);
    SessionListRewind::changed("sessions".into(), None);
    assert_eq!(host.refreshes(), 2);
    assert_eq!(
        to_json(&SessionListRewind::contributions(
            "session-categories".into(),
            None,
            None
        )),
        tree(json!([
            session_item("mac", "m4"),
            session_item("mac", "m1"),
            group("mac\u{1f}/repos/GashoPlugins", "GashoPlugins · mac", &[0, 1]),
            session_item("ubuntu", "u1"),
            group("ubuntu\u{1f}/repos/Gasho", "Gasho · ubuntu", &[3]),
            { "part": { "tag": "rows", "val": [2, 4] } },
        ]))
    );
    SessionListRewind::changed("worktrees".into(), None);
    SessionListRewind::changed("machines".into(), None);
    assert_eq!(host.refreshes(), 4);
    // What the list is not made of asks for nothing.
    SessionListRewind::changed("settings".into(), None);
    SessionListRewind::changed("shared".into(), Some("x".into()));
    assert_eq!(host.refreshes(), 4);
}
