// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The working servers of the hub part and the app part (WIT daemons), on the fake host: what it is given, the calls of
// the daemon part's methods it answers, and the user error a call gets where no working server answers, as the host
// does when the working server is not connected.
#![cfg(any(feature = "hub", feature = "app"))]

use gasho_plugin::PluginError;
use gasho_plugin::daemons::{self, DaemonCall, WorkingServer};
use gasho_plugin::testing::{FakeHost, block_on};
use gasho_plugin::view::{MachineInfo, Session, Worktree};

fn server(id: &str, online: bool, version: Option<&str>) -> WorkingServer {
    WorkingServer {
        machine: MachineInfo {
            id: id.into(),
            name: format!("{id}'s name"),
        },
        online,
        plugin_version: version.map(Into::into),
        ..Default::default()
    }
}

#[test]
fn all_sessions_and_worktrees_are_what_the_host_is_given() {
    let host = FakeHost::new();
    assert!(daemons::all().is_empty());
    assert!(daemons::sessions().is_empty());
    assert!(daemons::worktrees().is_empty());

    let servers = [server("m1", true, Some("1.2.0")), server("m2", false, None)];
    let session = Session {
        id: "s1".into(),
        machine: "m1".into(),
        cwd: "/w".into(),
        ..Default::default()
    };
    let worktree = Worktree {
        machine: "m2".into(),
        path: "/w2".into(),
        ..Default::default()
    };
    host.working_servers(&servers)
        .sessions(std::slice::from_ref(&session))
        .worktrees(std::slice::from_ref(&worktree));
    assert_eq!(daemons::all(), servers);
    assert_eq!(daemons::sessions(), [session]);
    assert_eq!(daemons::worktrees(), [worktree]);
}

#[test]
fn call_is_answered_by_on_daemon_call_and_kept() {
    let host = FakeHost::new();
    host.on_daemon_call(|call| Ok(format!(r#"{{"from":"{}"}}"#, call.machine)));
    let out = block_on(daemons::call("m1", "meaning", r#"{"word":"冪等"}"#));
    assert_eq!(out, Ok(r#"{"from":"m1"}"#.to_owned()));
    host.on_daemon_call(|_| Err(PluginError::internal("broken")));
    assert_eq!(
        block_on(daemons::call("m2", "other", "{}")),
        Err(PluginError::internal("broken"))
    );
    assert_eq!(
        host.daemon_calls(),
        [
            DaemonCall {
                machine: "m1".into(),
                method: "meaning".into(),
                params: r#"{"word":"冪等"}"#.into(),
                options: Default::default(),
            },
            DaemonCall {
                machine: "m2".into(),
                method: "other".into(),
                params: "{}".into(),
                options: Default::default(),
            },
        ]
    );
}

#[test]
fn a_call_no_working_server_answers_is_a_user_error() {
    let host = FakeHost::new();
    let out = block_on(daemons::call("m1", "meaning", "{}"));
    assert!(matches!(out, Err(PluginError::User(_))), "{out:?}");
    assert_eq!(host.daemon_calls().len(), 1);
}
