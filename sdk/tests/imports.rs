// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The sessions, the worktrees, the shared values and the hub part, as the daemon part has them (WIT sessions,
// worktrees, shared and hub), on the fake host: what the plugin asked, and what it was answered. And what the fake host
// keeps of the commands and the gh.
#![cfg(feature = "daemon")]

use std::cell::RefCell;
use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::sessions::{
    InputOptions, InputResult, LaunchError, LaunchOptions, Resumed, RunningTool, SessionActivity,
};
use gasho_plugin::daemon::worktrees::{Changes, RemoveError, RemoveOptions, Removed};
use gasho_plugin::daemon::{DaemonPlugin, github, host, hub, process, sessions, shared, worktrees};
use gasho_plugin::testing::{FakeHost, block_on};
use gasho_plugin::time;
use gasho_plugin::view::{NoViews, Session, Worktree};
use serde_json::json;

fn session(id: &str) -> Session {
    Session {
        id: id.into(),
        machine: "machine-1".into(),
        agent: "claude".into(),
        cwd: format!("/w/{id}"),
        status: "busy".into(),
        ..Default::default()
    }
}

#[test]
fn sessions_are_read() {
    let host = FakeHost::new();
    assert!(sessions::all().is_empty());
    assert_eq!(sessions::activity("s1"), SessionActivity::default());

    let working = SessionActivity {
        turn_started_at: Some(1_000),
        tool: Some(RunningTool {
            name: "Bash".into(),
            summary: Some("ls".into()),
            started_at: 2_000,
        }),
    };
    host.sessions(&[session("s1"), session("s2")])
        .session_activity("s1", working.clone());
    assert_eq!(sessions::all(), [session("s1"), session("s2")]);
    assert_eq!(sessions::get("s2"), Some(session("s2")));
    assert_eq!(sessions::get("s3"), None);
    assert_eq!(sessions::activity("s1"), working);
    assert_eq!(sessions::activity("s2"), SessionActivity::default());
}

#[test]
fn a_message_is_sent_to_a_session() {
    let host = FakeHost::new();
    host.on_send_input(|call| {
        if call.id == "gone" {
            return Err(PluginError::user("セッションがありません。"));
        }
        Ok(InputResult {
            queued: true,
            warning: None,
            unapplied: vec!["effort".into()],
        })
    });
    let options = InputOptions {
        model: Some("opus".into()),
        ultracode: Some(false),
        ..Default::default()
    };
    let sent = block_on(sessions::send_input("s1", "続けて", options.clone())).unwrap();
    assert!(sent.queued);
    assert_eq!(sent.unapplied, ["effort"]);
    assert_eq!(
        block_on(sessions::send_input("gone", "a", InputOptions::default())),
        Err(PluginError::user("セッションがありません。"))
    );
    let inputs = host.inputs();
    assert_eq!(inputs.len(), 2);
    assert_eq!((inputs[0].id.as_str(), inputs[0].text.as_str()), ("s1", "続けて"));
    assert_eq!(inputs[0].options, options);
}

#[test]
fn a_session_is_launched_resumed_woken_and_removed() {
    let host = FakeHost::new();
    host.on_launch(|o| {
        if o.trust {
            Ok("new".into())
        } else {
            Err(LaunchError::NeedsTrust(vec![o.cwd.clone()]))
        }
    })
    .on_resume(|id| {
        Ok(Resumed {
            id: format!("{id}-2"),
            warning: None,
        })
    })
    .on_wake(|_| Ok(()))
    .on_remove_session(|_| Err(PluginError::user("消せません。")));

    let mut options = LaunchOptions {
        name: Some("調べもの".into()),
        profile: Some("chat".into()),
        ..LaunchOptions::new("/w/a")
    };
    assert_eq!(
        block_on(sessions::launch(options.clone())),
        Err(LaunchError::NeedsTrust(vec!["/w/a".into()]))
    );
    options.trust = true;
    assert_eq!(block_on(sessions::launch(options.clone())), Ok("new".into()));
    assert_eq!(host.launches().len(), 2);
    assert_eq!(host.launches()[1], options);

    assert_eq!(block_on(sessions::resume("s1")).unwrap().id, "s1-2");
    assert_eq!(block_on(sessions::wake("s2")), Ok(()));
    assert_eq!(block_on(sessions::remove("s3")), Err(PluginError::user("消せません。")));
    assert_eq!(host.resumes(), ["s1"]);
    assert_eq!(host.wakes(), ["s2"]);
    assert_eq!(host.removed_sessions(), ["s3"]);
}

#[test]
fn what_a_test_does_not_answer_fails_as_without_the_permission() {
    let _host = FakeHost::new();
    let e = block_on(sessions::send_input("s1", "a", InputOptions::default())).unwrap_err();
    assert!(e.message().ends_with("session.input"), "{e:?}");
    let Err(LaunchError::Failed(e)) = block_on(sessions::launch(LaunchOptions::new("/w"))) else {
        panic!("launched");
    };
    assert!(e.ends_with("session.launch"), "{e}");
    let Err(RemoveError::Failed(e)) = block_on(worktrees::remove("/w", RemoveOptions::default())) else {
        panic!("removed");
    };
    assert!(e.ends_with("worktree.remove"), "{e}");
}

#[test]
fn worktrees_are_read_and_removed() {
    let host = FakeHost::new();
    assert!(worktrees::all().is_empty());
    let worktree = Worktree {
        machine: "machine-1".into(),
        path: "/w/a".into(),
        branch: Some("feat/a".into()),
        ..Default::default()
    };
    host.worktrees(std::slice::from_ref(&worktree));
    assert_eq!(worktrees::all(), [worktree]);

    // Changes are left: not removed until it is forced.
    host.on_remove_worktree(|call| {
        if call.options.force {
            Ok(Removed {
                sessions: vec!["s1".into()],
                warning: None,
            })
        } else {
            Err(RemoveError::HasChanges(Changes {
                uncommitted: 2,
                unpushed: 1,
            }))
        }
    });
    let options = RemoveOptions {
        branch: Some("feat/a".into()),
        pushed: vec!["abc".into()],
        ..Default::default()
    };
    let Err(RemoveError::HasChanges(left)) = block_on(worktrees::remove("/w/a", options.clone())) else {
        panic!("removed with changes");
    };
    assert_eq!((left.uncommitted, left.unpushed), (2, 1));
    let forced = RemoveOptions { force: true, ..options };
    let removed = block_on(worktrees::remove("/w/a", forced.clone())).unwrap();
    assert_eq!(removed.sessions, ["s1"]);
    let calls = host.removed_worktrees();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].path, "/w/a");
    assert_eq!(calls[1].options, forced);
}

thread_local! {
    static CHANGED: RefCell<Vec<(String, Option<String>)>> = const { RefCell::new(Vec::new()) };
}

struct Watching;

impl DaemonPlugin for Watching {
    type View = NoViews;

    fn changed(what: String, key: Option<String>) {
        CHANGED.with(|c| c.borrow_mut().push((what, key)));
    }
}

#[test]
fn shared_values_are_read_written_and_changed_from_outside() {
    let host = FakeHost::new();
    assert_eq!(block_on(shared::get("order")), Ok(None));
    host.shared_value("order", json!(["a"]));
    assert_eq!(block_on(shared::get("order")), Ok(Some(json!(["a"]))));

    block_on(shared::set("order", &json!(["b", "a"]))).unwrap();
    assert_eq!(block_on(shared::get("order")), Ok(Some(json!(["b", "a"]))));
    assert_eq!(host.shared_sets(), [("order".to_owned(), json!(["b", "a"]))]);

    // Another part writes it: the plugin hears of it, and reads the new value.
    host.change_shared::<Watching>("order", json!([]));
    assert_eq!(
        CHANGED.with(|c| c.borrow().clone()),
        [("shared".to_owned(), Some("order".to_owned()))]
    );
    assert_eq!(block_on(shared::get("order")), Ok(Some(json!([]))));
}

#[test]
fn a_shared_value_that_is_refused_is_not_kept() {
    let host = FakeHost::new();
    // As the Gasho server does: 64 KB a key.
    let large = json!("a".repeat(64 * 1024));
    assert!(matches!(block_on(shared::set("k", &large)), Err(PluginError::User(_))));
    assert_eq!(block_on(shared::get("k")), Ok(None));
    host.on_shared_set(|_| Err(PluginError::user("つながっていません。")));
    assert_eq!(
        block_on(shared::set("k", &json!(1))),
        Err(PluginError::user("つながっていません。"))
    );
    assert_eq!(block_on(shared::get("k")), Ok(None));
}

#[test]
fn the_hub_part_is_called() {
    let host = FakeHost::new();
    let none = block_on(hub::call("sum", "{}")).unwrap_err();
    assert!(matches!(none, PluginError::User(_)), "{none:?}");
    host.on_hub_call(|call| match call.method.as_str() {
        "sum" => Ok(r#"{"n":3}"#.into()),
        _ => Err(PluginError::internal("broken")),
    });
    assert_eq!(
        block_on(hub::call("sum", r#"{"of":[1,2]}"#)),
        Ok(r#"{"n":3}"#.to_owned())
    );
    assert_eq!(
        block_on(hub::call("other", "null")),
        Err(PluginError::internal("broken"))
    );
    let calls = host.hub_calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(
        (calls[1].method.as_str(), calls[1].params.as_str()),
        ("sum", r#"{"of":[1,2]}"#)
    );
}

#[test]
fn the_records_of_commands_and_gh_keep_every_option() {
    let host = FakeHost::new();
    let options = process::RunOptions {
        timeout_ms: Some(5_000),
        max_output: Some(1_024),
        ..Default::default()
    };
    let _ = block_on(process::run("git", ["status"], options.clone()));
    assert_eq!(host.runs()[0].options, options);

    let _ = block_on(github::read(
        ["pr", "list"],
        github::ReadOptions {
            max_age_seconds: Some(0),
            repo: Some("o/r".into()),
            timeout_ms: Some(60_000),
            max_output: Some(2_048),
        },
    ));
    let _ = block_on(github::write(["pr", "merge", "1"], github::WriteOptions::repo("o/r")));
    let calls = host.github_calls();
    assert_eq!(calls[0].max_age_seconds, Some(0));
    assert_eq!(calls[0].timeout_ms, Some(60_000));
    assert_eq!(calls[0].max_output, Some(2_048));
    assert!(calls[1].write);
    assert_eq!(calls[1].max_age_seconds, None);
    assert_eq!(calls[1].timeout_ms, None);
}

#[test]
fn an_answer_may_move_the_clock() {
    let host = FakeHost::new();
    host.now(1_000);
    let clock = host.clone();
    host.on_run(move |_| {
        clock.advance(Duration::from_millis(250));
        Ok(process::Output {
            stdout: String::new(),
            stderr: String::new(),
        })
    });
    let _ = block_on(process::run("git", ["status"], process::RunOptions::default()));
    assert_eq!(time::now(), 1_250);
    assert_eq!(host::id(), "plugin");
}
