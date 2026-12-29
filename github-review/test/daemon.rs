// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The daemon part against what the one in TypeScript (up to 1.42.4) answered, and what it gave git and gh: samples/,
//! and worktrees.rs for making and removing worktrees with the real git. And what neither shows: when a clone is read with
//! git again, the notification of a review, files that cannot be read, and calls at once.

mod real_git;
mod worktrees;

use std::cell::Cell;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::daemon::github::{self, Attachment};
use gasho_plugin::daemon::{Call, DaemonPlugin, Notification};
use gasho_plugin::samples::Samples;
use gasho_plugin::testing::{FakeHost, GithubCall, block_on};
use gasho_plugin::view::{NoViews, Session};
use gasho_plugin::{ExecError, PluginError};
use gasho_plugin_github_review::daemon::GithubReview;
use real_git::Temp;
use serde_json::{Value, json};

/// The part as gasho-daemon runs it, `run` beside the calls: a sample's start.
struct Started;

impl DaemonPlugin for Started {
    type View = NoViews;

    fn init() -> Result<(), PluginError> {
        gasho_plugin::spawn(async {
            let _ = GithubReview::run().await;
        });
        GithubReview::init()
    }

    async fn call(method: String, params: String, call: Call) -> Result<String, PluginError> {
        GithubReview::call(method, params, call).await
    }
}

#[test]
fn it_answers_and_runs_what_the_typescript_did() {
    Samples::read(concat!(env!("CARGO_MANIFEST_DIR"), "/test/samples")).check::<Started>();
}

const SHA: &str = "0123456789abcdef0123456789abcdef01234567";
/// 2026-11-18T10:00:00Z
const ASKED: u64 = 1_794_996_000_000;
const MINUTE: u64 = 60_000;

async fn ask(method: &str, params: Value) -> Result<Value, PluginError> {
    let answer = GithubReview::call(method.into(), params.to_string(), Call::default()).await;
    answer.map(|a| serde_json::from_str(&a).unwrap())
}

/// A pull request of o/r as GitHub answers it.
fn pull(number: u32, over: Value) -> Value {
    let mut pr = json!({
        "number": number, "title": "直す", "url": format!("https://github.com/o/r/pull/{number}"), "state": "OPEN",
        "headRefName": format!("feat/{number}"), "headRefOid": SHA, "repository": { "nameWithOwner": "o/r" },
    });
    pr.as_object_mut().unwrap().extend(over.as_object().unwrap().clone());
    pr
}

fn answer(data: Value) -> Result<github::Output, ExecError> {
    Ok(github::Output {
        stdout: json!({ "data": data }).to_string(),
        stderr: String::new(),
    })
}

fn in_data_dir(host: &FakeHost, file: &str) -> PathBuf {
    let dir = PathBuf::from(host.data_dir());
    fs::create_dir_all(&dir).unwrap();
    dir.join(file)
}

fn write(host: &FakeHost, file: &str, value: &Value) {
    fs::write(in_data_dir(host, file), value.to_string()).unwrap();
}

fn read(host: &FakeHost, file: &str) -> Value {
    serde_json::from_slice(&fs::read(in_data_dir(host, file)).unwrap()).unwrap()
}

// ---- a clone is read with git again when it changed ----

/// The worktrees the page has in the clone, by the numbers of their pull requests, and how many times git ran.
fn listed(host: &FakeHost) -> (Vec<(u64, bool)>, usize) {
    let before = host.runs().len();
    let page = host.run_until(ask("list", json!({ "query": "is:merged" }))).unwrap();
    let kept = page["repos"][0]["kept"].as_array().cloned().unwrap_or_default();
    let mut found: Vec<(u64, bool)> = kept
        .iter()
        .map(|p| (p["number"].as_u64().unwrap(), p["place"]["worktree"]["missing"] == true))
        .collect();
    found.sort_unstable();
    (found, host.runs().len() - before)
}

/// GitHub, which has any pull request asked for by number, merged.
fn all_merged(call: &GithubCall) -> Result<github::Output, ExecError> {
    let query = &call.args[3];
    let numbers = query
        .split("(number: ")
        .skip(1)
        .filter_map(|q| q.split_once(')')?.0.parse().ok());
    let prs = numbers.map(|n| (format!("p{n}"), pull(n, json!({ "state": "MERGED" }))));
    answer(json!({ "l0": Value::Object(prs.collect()) }))
}

#[test]
fn a_clone_is_read_with_git_again_only_when_it_changed() {
    let temp = Temp::new("again");
    temp.repository("app", "https://github.com/o/r.git");
    let worktree = |name: &str| temp.git("app", &["worktree", "add", "-q", "--detach", &temp.path(name)]);
    worktree("review-r-1");
    let host = FakeHost::new();
    temp.serve(&host, |_, _, _| {});
    host.folders(&[&temp.path("app")]).on_github(all_merged);
    // The first list asks git of the folders too.
    let (first, runs) = listed(&host);
    assert_eq!(first, [(1, false)]);
    assert!(runs > 1);

    let unchanged = || {
        let same = listed(&host);
        assert_eq!(same.1, 0, "git ran for {same:?}");
        same.0
    };
    assert_eq!(unchanged(), [(1, false)]);
    // What changes nothing of the worktrees is no reason either.
    temp.git("app", &["commit", "-q", "--allow-empty", "-m", "second"]);
    assert_eq!(unchanged(), [(1, false)]);

    // One added.
    worktree("review-r-2");
    assert_eq!(listed(&host), (vec![(1, false), (2, false)], 1));
    assert_eq!(unchanged().len(), 2);
    // One removed.
    temp.git("app", &["worktree", "remove", &temp.path("review-r-1")]);
    assert_eq!(listed(&host), (vec![(2, false)], 1));
    assert_eq!(unchanged().len(), 1);
    // A folder removed by hand, of which git writes nothing, and made again.
    fs::rename(temp.path("review-r-2"), temp.path("away")).unwrap();
    assert_eq!(listed(&host), (vec![(2, true)], 1));
    assert_eq!(unchanged(), [(2, true)]);
    fs::rename(temp.path("away"), temp.path("review-r-2")).unwrap();
    assert_eq!(listed(&host), (vec![(2, false)], 1));
    // The branch of the primary checkout, and that of a worktree.
    for dir in ["app", "review-r-2"] {
        temp.git(dir, &["checkout", "-q", "-b", &format!("other-{dir}")]);
        assert_eq!(listed(&host).1, 1, "{dir}");
        assert_eq!(unchanged(), [(2, false)]);
    }
}

#[test]
fn a_clone_whose_git_folder_is_elsewhere_is_read_with_git_each_time() {
    let temp = Temp::new("elsewhere");
    temp.repository("app", "https://github.com/o/r.git");
    temp.git("app", &["init", "-q", "--separate-git-dir", &temp.path("app.git")]);
    let host = FakeHost::new();
    temp.serve(&host, |_, _, _| {});
    host.folders(&[&temp.path("app")]).on_github(all_merged);
    listed(&host);
    assert_eq!(listed(&host).1, 1);
    assert_eq!(listed(&host).1, 1);
}

// ---- a worktree is removed only with what the person saw ----

#[test]
fn a_folder_with_more_files_than_can_be_read_is_not_removed() {
    let temp = Temp::new("many");
    temp.repository("sub", "https://github.com/o/sub.git");
    temp.repository("app", "https://github.com/o/r.git");
    temp.git("app", &["submodule", "--quiet", "add", &temp.path("sub"), "sub"]);
    temp.git("app", &["commit", "-q", "-m", "sub"]);
    temp.git("app", &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    temp.git("app", &["worktree", "add", "-q", "--detach", &temp.path("review-r-1")]);
    let host = FakeHost::new();
    temp.serve(&host, |_, _, _| {});
    host.folders(&[&temp.path("app")]).on_github(|call| {
        let names = call.args[3].contains("r0: ");
        let pr = json!({ "repository": { "pullRequest": pull(1, json!({ "headRefOid": null })) } });
        answer(if names { json!({}) } else { pr })
    });
    // Those of a submodule that is not checked out, which git does not tell.
    let stray = PathBuf::from(temp.path("review-r-1/sub/in"));
    fs::create_dir(&stray).unwrap();
    for i in 0..9_999 {
        fs::write(stray.join(i.to_string()), "").unwrap();
    }
    let remove = |params: Value| host.run_until(ask("remove", params));
    let listed = remove(json!({ "repo": "o/r", "number": 1 })).unwrap();
    assert_eq!(
        (&listed["removed"], &listed["files"]),
        (&json!(false), &json!(["sub/"]))
    );
    fs::write(stray.join("one more"), "").unwrap();
    let why = remove(json!({ "repo": "o/r", "number": 1, "agreed": listed["token"] })).unwrap_err();
    let folder = stray.display();
    assert_eq!(
        why,
        PluginError::user(format!(
            "{folder} に 10000 個以上のファイルがあって、すべてを確かめられないので、片付けません。"
        ))
    );
    assert!(stray.is_dir());
}

// ---- the notification of a review ----

fn session(id: &str) -> Session {
    Session {
        id: id.into(),
        machine: "machine-1".into(),
        agent: "claude".into(),
        managed: true,
        status: "idle".into(),
        cwd: "/w/review-r-5".into(),
        ..Session::default()
    }
}

fn stopped(id: &str) -> Option<Notification> {
    block_on(GithubReview::session_stopped(session(id)))
}

fn told(title: &str) -> Option<Notification> {
    Some(Notification {
        title: title.into(),
        body: Some("o/r「直す」".into()),
    })
}

/// A host where the session s1 was sent the review of #5 at [`ASKED`], and s2 that of #6.
fn reviewing() -> FakeHost {
    let host = FakeHost::new();
    host.now(ASKED + 60 * MINUTE);
    let sent =
        |id: &str, number: u32| json!({ "sessionId": id, "repo": "o/r", "number": number, "at": ASKED, "later": 1 });
    write(
        &host,
        "review-sessions.json",
        &json!({ "sessions": [sent("s1", 5), sent("s2", 6)] }),
    );
    host
}

/// GitHub has #5 with a comment of mine that holds a mark.
fn marked(host: &FakeHost, verdict: &str, sha: &str, at: Value) {
    let body = format!("よいです。\n<!-- gasho-review verdict={verdict} sha={sha} -->");
    let comment =
        json!({ "viewerDidAuthor": true, "body": body, "url": "https://github.com/o/r/pull/5#c", "createdAt": at });
    let pr = pull(5, json!({ "recent": { "nodes": [comment] } }));
    host.on_github(move |_| answer(json!({ "repository": { "pullRequest": pr } })));
}

fn waiting(host: &FakeHost) -> Vec<Value> {
    let sessions = read(host, "review-sessions.json")["sessions"].clone();
    sessions
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["sessionId"].clone())
        .collect()
}

#[test]
fn the_end_of_a_review_is_told_once() {
    let host = reviewing();
    marked(&host, "mergeable", SHA, json!("2026-11-18T10:30:00Z"));
    assert_eq!(stopped("s1"), told("#5 のレビューが終わりました（マージできます）"));
    let call = &host.github_calls()[0];
    assert_eq!((call.write, call.repo.as_deref()), (false, Some("o/r")));
    assert_eq!((call.timeout_ms, call.max_age_seconds), (Some(4_000), Some(0)));
    // What the other session has stays, a field of a later version too.
    assert_eq!(
        read(&host, "review-sessions.json"),
        json!({ "sessions": [{ "sessionId": "s2", "repo": "o/r", "number": 6, "at": ASKED, "later": 1 }] })
    );
    // GitHub is asked for no session that waits for no review.
    assert_eq!((stopped("s1"), stopped("other")), (None, None));
    assert_eq!(host.github_calls().len(), 1);

    let host = reviewing();
    // A little before it was asked for: the clocks may differ.
    marked(&host, "changes", &SHA[..7], json!("2026-11-18T09:59:30Z"));
    assert_eq!(
        stopped("s1"),
        told("#5 のレビューが終わりました（直すところがあります）")
    );
}

#[test]
fn two_ends_of_a_turn_at_once_tell_it_once() {
    let host = reviewing();
    marked(&host, "mergeable", SHA, json!("2026-11-18T10:30:00Z"));
    host.answers_after(Duration::from_secs(1));
    let both = [0, 1].map(|_| host.start(GithubReview::session_stopped(session("s1"))));
    host.advance(Duration::from_secs(1));
    let told: Vec<bool> = both.iter().map(|s| s.take().unwrap().is_some()).collect();
    assert_eq!(told, [true, false]);
}

#[test]
fn a_review_not_posted_yet_leaves_gasho_its_notification() {
    let other = "f".repeat(40);
    for (sha, at) in [
        // Another head, an earlier review's comment, and one whose time is not known.
        (other.as_str(), json!("2026-11-18T10:30:00Z")),
        (SHA, json!("2026-11-18T09:58:59Z")),
        (SHA, json!(null)),
        (SHA, json!("soon")),
    ] {
        let host = reviewing();
        marked(&host, "mergeable", sha, at);
        assert_eq!(stopped("s1"), None);
        assert_eq!(waiting(&host), ["s1", "s2"]);
    }
    let host = reviewing();
    host.on_github(|_| answer(json!({ "repository": { "pullRequest": pull(5, json!({})) } })));
    assert_eq!(stopped("s1"), None);
    host.on_github(|_| answer(json!({ "repository": null })));
    assert_eq!(stopped("s1"), None);
    // GitHub did not answer in time, or not at all: the next end of a turn asks again.
    for e in [
        ExecError::killed("gh"),
        ExecError::not_found("gh"),
        ExecError::exited(1, "", "HTTP 502"),
    ] {
        host.on_github(move |_| Err(e.clone()));
        assert_eq!(stopped("s1"), None);
    }
    host.on_github(|_| {
        let stdout = "no JSON".into();
        Ok(github::Output {
            stdout,
            stderr: String::new(),
        })
    });
    assert_eq!(stopped("s1"), None);
    assert_eq!(waiting(&host), ["s1", "s2"]);
    marked(&host, "mergeable", SHA, json!("2026-11-18T10:30:00Z"));
    assert!(stopped("s1").is_some());
}

#[test]
fn a_review_of_a_week_ago_is_not_waited_for() {
    const WEEK: u64 = 7 * 24 * 60 * MINUTE;
    let host = reviewing();
    marked(&host, "mergeable", SHA, json!("2026-11-18T10:30:00Z"));
    host.now(ASKED + WEEK + 1);
    assert_eq!(stopped("s1"), None);
    assert_eq!(waiting(&host), ["s2"]);
    assert!(host.github_calls().is_empty());
    let host = reviewing();
    marked(&host, "mergeable", SHA, json!("2026-11-18T10:30:00Z"));
    host.now(ASKED + WEEK);
    assert!(stopped("s1").is_some());
}

// ---- files that cannot be read ----

#[test]
fn a_file_that_cannot_be_read_is_left_as_it_is() {
    let host = reviewing();
    let kept = [
        "watched.json",
        "review-sessions.json",
        "cleanups.json",
        "session-removals.json",
    ];
    for file in kept {
        // A folder in its place: the system reads no file there, whoever runs the test.
        let path = in_data_dir(&host, file);
        let _ = fs::remove_file(&path);
        fs::create_dir(&path).unwrap();
    }
    marked(&host, "mergeable", SHA, json!("2026-11-18T10:30:00Z"));
    assert_eq!(stopped("s1"), None);
    let why =
        "対象リポジトリを覚えたファイル（watched.json）を読めません：EISDIR: illegal operation on a directory, read";
    let cannot = Err(PluginError::user(why));
    assert_eq!(block_on(ask("watch", json!({ "paths": [] }))), cannot);
    assert_eq!(block_on(ask("watched", Value::Null)), cannot);
    assert!(host.run_until(ask("list", json!({ "query": "" }))).is_ok());
    let of = |more: Value| {
        let mut params = json!({ "sessionId": "s1", "repo": "o/r", "number": 5, "kind": "merge" });
        params
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        params
    };
    for (method, action) in [("cleanup", "follow"), ("reviewSession", "track"), ("trackReview", "")] {
        let kept = block_on(ask(method, of(json!({ "action": action }))));
        assert!(matches!(kept, Err(PluginError::Internal(_))), "{method}: {kept:?}");
    }
    for method in ["cleanup", "reviewSession"] {
        let claimed = block_on(ask(method, of(json!({ "action": "claim" }))));
        assert_eq!(claimed, Ok(json!({ "claimed": false })), "{method}");
    }
    for file in kept {
        assert!(in_data_dir(&host, file).is_dir(), "{file}");
    }
}

#[test]
fn a_review_session_file_that_is_no_json_starts_from_none() {
    let host = reviewing();
    fs::write(in_data_dir(&host, "review-sessions.json"), "{ broken").unwrap();
    assert_eq!(stopped("s1"), None);
    assert_eq!(
        fs::read(in_data_dir(&host, "review-sessions.json")).unwrap(),
        b"{ broken"
    );
}

// ---- calls at once ----

/// A host with a repository in each of `folders`, where each answer takes a second.
fn slow(folders: &[&str]) -> FakeHost {
    let host = FakeHost::new();
    host.folders(folders)
        .answers_after(Duration::from_secs(1))
        .on_run(|call| {
            let dir = &call.args[1];
            let stdout = match call.args[2].as_str() {
                "rev-parse" => ".git\n".into(),
                "worktree" => format!("worktree {dir}\nHEAD {SHA}\nbranch refs/heads/main\n\n"),
                _ => format!("https://github.com/o{dir}.git\n"),
            };
            Ok(gasho_plugin::daemon::process::Output {
                stdout,
                stderr: String::new(),
            })
        });
    host
}

#[test]
fn the_folders_are_listed_once_for_all_who_wait() {
    let host = slow(&["/a", "/b"]);
    let run = host.start(GithubReview::run());
    let calls = [0, 1].map(|_| host.start(ask("options", Value::Null)));
    host.advance(Duration::from_secs(10));
    for call in calls {
        let paths = call.take().unwrap().unwrap();
        assert_eq!(
            paths,
            json!([{ "path": "/a", "github": "o/a" }, { "path": "/b", "github": "o/b" }])
        );
    }
    assert!(run.is_done());
    // Three commands for each repository.
    assert_eq!(host.runs().len(), 6);
}

#[test]
fn the_repositories_chosen_last_are_kept_whatever_each_choice_waits_for() {
    let host = slow(&["/a", "/b"]);
    // The first waits for the folders, the second has nothing to wait for but the first.
    let first = host.start(ask("watch", json!({ "paths": ["/a", "/b"] })));
    let second = host.start(ask("watch", json!({ "paths": [] })));
    let third = host.start(ask("watch", json!({ "paths": ["/none"] })));
    let fourth = host.start(ask("watch", json!({ "paths": ["/b"] })));
    assert!(!first.is_done() && !second.is_done());
    host.advance(Duration::from_secs(60));
    assert_eq!(first.take(), Some(Ok(json!(["/a", "/b"]))));
    assert_eq!(second.take(), Some(Ok(json!([]))));
    assert_eq!(third.take(), Some(Err(PluginError::user("選べない repo です：/none"))));
    assert_eq!(fourth.take(), Some(Ok(json!(["/b"]))));
    assert_eq!(read(&host, "watched.json"), json!({ "paths": ["/b"] }));
}

#[test]
fn it_stops_while_the_folders_are_listed() {
    let host = slow(&["/a"]);
    let run = host.start(GithubReview::run());
    let call = host.start(ask("options", Value::Null));
    assert!(!run.is_done() && host.pending_tasks() > 0);
    host.start(GithubReview::stop());
    host.run_tasks();
    assert!(run.is_done() && call.is_done());
    assert_eq!(host.pending_tasks(), 0);
}

// ---- images ----

#[test]
fn the_images_of_a_private_repository_are_copied() {
    let of = |n: u32| format!("https://github.com/user-attachments/assets/00000000-0000-4000-8000-{n:012}");
    let host = FakeHost::new();
    let read = Rc::new(Cell::new(0));
    let reads = read.clone();
    host.on_read_attachment(move |url| {
        reads.set(reads.get() + 1);
        Ok(url.ends_with('1').then(|| Attachment {
            media_type: "image/png".into(),
            data: b"P".to_vec(),
            src: "gasho-asset:machine-1/abc".into(),
        }))
    });
    let urls = json!({ "urls": [of(1), of(2), "https://example.com/a.png"] });
    let copies = block_on(ask("images", urls)).unwrap();
    assert_eq!(copies, json!({ of(1): "data:image/png;base64,UA==" }));
    assert_eq!(read.get(), 2);
}

#[test]
fn a_view_gets_what_shows_the_images_of_a_private_repository_without_the_images_themselves() {
    let of = |n: u32| format!("https://github.com/user-attachments/assets/00000000-0000-4000-8000-{n:012}");
    let host = FakeHost::new();
    host.on_read_attachment(move |url| match url.chars().last() {
        Some('1') => Ok(Some(Attachment {
            media_type: "image/png".into(),
            data: b"P".to_vec(),
            src: "gasho-asset:m1/1".into(),
        })),
        // Anyone can read this one.
        Some('2') => Ok(None),
        _ => Err(ExecError::exited(1, "", "HTTP 404")),
    });
    let urls = json!({ "urls": [of(1), of(2), of(3), of(1)] });
    assert_eq!(
        block_on(ask("attachments", urls)).unwrap(),
        json!({ of(1): "gasho-asset:m1/1" })
    );
    assert_eq!(host.attachments_read().len(), 3);
}
