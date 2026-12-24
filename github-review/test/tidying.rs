// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What goes by itself, with no screen open: the worktree whose merge or send-back is done, and the session that posted
//! its review.

use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::DaemonPlugin;
use gasho_plugin::daemon::worktrees::{Changes, RemoveOptions, RemoveUnusedCall, RemoveUnusedError, Removed};
use gasho_plugin::testing::Started;
use gasho_plugin::view::Session;
use gasho_plugin_github_review::daemon::GithubReview;
use serde_json::{Value, json};

use crate::sending::{Desk, marked};
use crate::{ASKED, SHA, write};

const MINUTE: Duration = Duration::from_secs(60);
const COMMENT: &str = "https://github.com/o/r/pull/5#c";

/// A desk where the part runs, and `asked` ("merge" or "sendBack") was asked with "終わったら片付ける" at ASKED.
fn asked(name: &str, kind: &str) -> (Desk, Started<Result<(), PluginError>>) {
    let desk = Desk::new(name);
    let entry = json!({ "repo": "o/r", "number": 5, "kind": kind, "sha": SHA, "at": ASKED });
    write(&desk.host, "cleanups.json", &json!({ "cleanups": [entry] }));
    desk.host.on_hub_call(|_| Ok("null".into()));
    desk.host.on_remove_unused_worktree(|_| Ok(removed()));
    let runs = desk.host.start(GithubReview::run());
    (desk, runs)
}

fn removed() -> Removed {
    Removed {
        sessions: Vec::new(),
        warning: None,
    }
}

/// A desk where the session s1 was sent the review of #5 at ASKED, after the comment `before`.
fn reviewing(name: &str) -> (Desk, Started<Result<(), PluginError>>) {
    let desk = Desk::new(name);
    let entry = json!({ "sessionId": "s1", "repo": "o/r", "number": 5, "at": ASKED, "before": "https://github.com/o/r/pull/5#old" });
    write(&desk.host, "session-removals.json", &json!({ "sessions": [entry] }));
    desk.host.sessions(&[rested(&desk)]);
    desk.host.on_hub_call(|_| Ok("null".into()));
    desk.host.on_remove_session(|_| Ok(()));
    let runs = desk.host.start(GithubReview::run());
    (desk, runs)
}

/// The session s1, in which nothing was done for a while.
fn rested(desk: &Desk) -> Session {
    Session {
        last_activity_at: Some(ASKED - 10 * 60_000),
        ..desk.session("s1")
    }
}

/// How often GitHub was read for what is waited for.
fn looked(desk: &Desk) -> usize {
    let calls = desk.host.github_calls();
    calls.iter().filter(|c| c.args[3].contains("l0: ")).count()
}

/// What the screens were told.
fn told(desk: &Desk) -> Vec<Value> {
    let calls = desk.host.hub_calls();
    assert!(calls.iter().all(|c| c.method == "tidied"));
    calls.iter().map(|c| serde_json::from_str(&c.params).unwrap()).collect()
}

fn asked_to_remove(desk: &Desk) -> Vec<RemoveUnusedCall> {
    desk.host.removed_unused_worktrees()
}

#[test]
fn a_worktree_goes_once_its_merge_is_done_though_no_screen_is_open() {
    let (desk, _runs) = asked("merged", "merge");
    desk.host.advance(MINUTE);
    assert_eq!(asked_to_remove(&desk), []);
    desk.says(json!({ "state": "MERGED" }));
    desk.host.advance(MINUTE);
    let options = RemoveOptions {
        branch: None,
        force: false,
        // The head of a merged pull request counts as pushed.
        pushed: vec![SHA.into()],
    };
    let calls = asked_to_remove(&desk);
    assert_eq!(calls.len(), 1);
    assert_eq!((&calls[0].path, &calls[0].options), (&desk.worktree(), &options));
    // What the Agent said at the end can be read for a while.
    assert_eq!(calls[0].unused_for, MINUTE * 10);
    let text = "#5 のマージが終わったので、review-r-5を片付けました。";
    assert_eq!(told(&desk), [json!({ "text": text, "ok": true })]);
    assert_eq!(desk.kept("cleanups.json", "cleanups"), [json!(null); 0]);

    // Nothing is waited for any more: GitHub is left alone.
    let read = desk.host.github_calls().len();
    desk.host.advance(MINUTE * 10);
    assert_eq!(desk.host.github_calls().len(), read);
}

#[test]
fn a_worktree_goes_once_changes_were_requested_after_the_ask() {
    let (desk, _runs) = asked("sent-back", "sendBack");
    let requested = |at: &str| json!({ "changes": { "nodes": [{ "viewerDidAuthor": true, "submittedAt": at }] } });
    // An earlier review's.
    desk.says(requested("2026-11-17T10:00:00Z"));
    desk.host.advance(MINUTE);
    assert_eq!(asked_to_remove(&desk), []);
    desk.says(requested("2026-11-18T10:00:30Z"));
    desk.host.advance(MINUTE);
    assert_eq!(asked_to_remove(&desk).len(), 1);
    assert_eq!(
        told(&desk)[0]["text"],
        "#5 の差し戻しが終わったので、review-r-5を片付けました。"
    );
}

#[test]
fn the_end_of_a_turn_is_looked_at_at_once() {
    let (desk, _runs) = asked("turn", "merge");
    desk.says(json!({ "state": "MERGED" }));
    let ends = GithubReview::session_stopped(desk.session("s1"));
    assert_eq!(desk.host.run_until(ends), None);
    desk.host.advance(Duration::from_secs(1));
    assert_eq!(asked_to_remove(&desk).len(), 1);
}

#[test]
fn a_worktree_with_what_would_be_lost_stays_and_its_row_says_why() {
    let (desk, _runs) = asked("changes", "merge");
    desk.says(json!({ "state": "MERGED" }));
    desk.host.on_remove_unused_worktree(|_| {
        Err(RemoveUnusedError::HasChanges(Changes {
            uncommitted: 2,
            unpushed: 1,
        }))
    });
    desk.host.advance(MINUTE * 5);
    // Not tried again.
    assert_eq!(asked_to_remove(&desk).len(), 1);
    let why = "未コミットの変更（2 件）と push していない commit（1 個）があるので、自動では片付けませんでした。";
    assert_eq!(
        told(&desk),
        [json!({ "text": format!("#5 の review-r-5：{why}"), "ok": false })]
    );
    assert_eq!(desk.kept("cleanups.json", "cleanups")[0]["problem"], why);
}

#[test]
fn a_worktree_a_session_uses_waits_and_its_row_says_for_what() {
    let (desk, _runs) = asked("used", "merge");
    desk.says(json!({ "state": "MERGED" }));
    let why = "セッション「直す」が作業中です。";
    desk.host
        .on_remove_unused_worktree(move |_| Err(RemoveUnusedError::InUse(why.into())));
    desk.host.advance(MINUTE);
    let cleanup = || {
        let list = desk
            .host
            .run_until(crate::ask("list", json!({ "query": "is:merged" })))
            .unwrap();
        list["repos"][0]["kept"][0]["place"]["cleanup"].clone()
    };
    assert_eq!((&cleanup()["waiting"], &cleanup()["done"]), (&json!(why), &json!(true)));
    assert_eq!(told(&desk), [json!(null); 0]);
    desk.host.on_remove_unused_worktree(|_| Ok(removed()));
    desk.host.advance(MINUTE);
    assert_eq!(told(&desk).len(), 1);
}

#[test]
fn github_that_cannot_be_read_only_puts_it_off() {
    let (desk, _runs) = asked("unread", "merge");
    *desk.pr.borrow_mut() = None;
    desk.host.advance(MINUTE * 2);
    assert_eq!(asked_to_remove(&desk), []);
    desk.says(json!({ "state": "MERGED" }));
    desk.host.advance(MINUTE);
    assert_eq!(asked_to_remove(&desk).len(), 1);
}

#[test]
fn a_session_goes_once_its_review_is_posted_and_the_worktree_stays() {
    let (desk, _runs) = reviewing("posted");
    let posted = |url: &str| {
        json!({ "recent": { "nodes": [{
        "viewerDidAuthor": true, "createdAt": "2026-11-18T10:00:30Z", "url": url,
        "body": format!("<!-- gasho-review verdict=changes sha={SHA} -->"),
    }] } })
    };
    // The comment there was before, then the new one, while the session goes on with something.
    desk.says(posted("https://github.com/o/r/pull/5#old"));
    desk.host.advance(MINUTE);
    desk.says(posted(COMMENT));
    for over in [("busy", 0, 0), ("idle", 1, 0), ("idle", 0, 1)] {
        desk.host.sessions(&[Session {
            status: over.0.into(),
            pending_inputs: over.1,
            background: over.2,
            ..rested(&desk)
        }]);
        desk.host.advance(MINUTE);
        assert_eq!(desk.host.removed_sessions(), [""; 0], "{over:?}");
    }
    desk.host.sessions(&[rested(&desk)]);
    desk.host.advance(MINUTE);
    assert_eq!(desk.host.removed_sessions(), ["s1"]);
    assert_eq!(asked_to_remove(&desk), []);
    assert_eq!(
        told(&desk)[0]["text"],
        "#5 のレビューの結果を投稿したので、セッションを削除しました。"
    );
    assert_eq!(desk.kept("session-removals.json", "sessions"), [json!(null); 0]);
}

#[test]
fn a_session_stays_to_be_read_for_ten_minutes_after_what_was_done_last_in_it() {
    let (desk, _runs) = reviewing("read");
    posted(&desk);
    let last = |at: Option<u64>| {
        desk.host.sessions(&[Session {
            last_activity_at: at,
            ..desk.session("s1")
        }]);
    };
    last(Some(ASKED));
    assert_eq!(
        desk.host.run_until(GithubReview::session_stopped(desk.session("s1"))),
        None
    );
    desk.host.advance(MINUTE * 9);
    assert_eq!(desk.host.removed_sessions(), [""; 0]);
    // The person asks something in it: from then on.
    last(Some(ASKED + 9 * 60_000));
    desk.host.advance(MINUTE * 9);
    assert_eq!(desk.host.removed_sessions(), [""; 0]);
    // When something was done in it last is not known.
    last(None);
    desk.host.advance(MINUTE * 20);
    assert_eq!(desk.host.removed_sessions(), [""; 0]);
    last(Some(ASKED + 9 * 60_000));
    desk.host.advance(MINUTE * 10);
    assert_eq!(desk.host.removed_sessions(), ["s1"]);
}

#[test]
fn what_is_waited_for_longer_than_an_hour_is_looked_at_every_ten_minutes_and_at_the_end_of_a_turn() {
    let (desk, _runs) = asked("long", "merge");
    desk.host.advance(MINUTE * 60);
    let first = looked(&desk);
    assert!((59..=60).contains(&first), "{first}");
    desk.host.advance(MINUTE * 60);
    let then = looked(&desk) - first;
    assert!((5..=7).contains(&then), "{then}");
    desk.says(json!({ "state": "MERGED" }));
    let ends = GithubReview::session_stopped(desk.session("s1"));
    assert_eq!(desk.host.run_until(ends), None);
    desk.host.advance(Duration::from_secs(1));
    assert_eq!(asked_to_remove(&desk).len(), 1);
}

/// The comment of the review, posted before it was sent by the clock of the tests' [`marked`]: it was sent two hours ago.
fn posted(desk: &Desk) {
    let entry = json!({ "sessionId": "s1", "repo": "o/r", "number": 5, "at": ASKED - 2 * 60 * 60_000 });
    write(&desk.host, "session-removals.json", &json!({ "sessions": [entry] }));
    desk.says(json!({ "recent": marked("changes", SHA, COMMENT) }));
}

#[test]
fn a_session_that_cannot_be_removed_stays() {
    let (desk, _runs) = reviewing("cannot");
    posted(&desk);
    desk.host
        .on_remove_session(|_| Err(PluginError::user("終われません。")));
    desk.host.advance(MINUTE * 3);
    assert_eq!(desk.host.removed_sessions().len(), 1);
    let text = "#5 のレビューのセッションを削除できませんでした：終われません。";
    assert_eq!(told(&desk), [json!({ "text": text, "ok": false })]);
}

#[test]
fn a_session_that_is_gone_is_forgotten() {
    let (desk, _runs) = reviewing("gone");
    posted(&desk);
    desk.host.sessions(&[]);
    desk.host.advance(MINUTE);
    assert_eq!((desk.host.removed_sessions().len(), told(&desk).len()), (0, 0));
    assert_eq!(desk.kept("session-removals.json", "sessions"), [json!(null); 0]);
}
