// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the samples (samples.rs) do not show of the daemon part: reads at the same time, the files of its data-dir that
//! are broken or cannot be written, private images, a change that GitHub may have made, and what would make a sample too
//! large.

use std::cell::Cell;
use std::fs;
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::ExecError;
use gasho_plugin::daemon::github::{Attachment, Output};
use gasho_plugin::daemon::{Call, DaemonPlugin};
use gasho_plugin::testing::{FakeHost, GithubCall, block_on};
use gasho_plugin::time::with_timeout;
use gasho_plugin_github_implement::GitHubImplement;
use serde_json::{Map, Value, json};

const START: u64 = 1_800_000_000_000;
const MINUTE: u64 = 60_000;

/// What an operation that reads gives: its answer, or the message for the person.
async fn read(op: &str, params: Value) -> Result<Value, String> {
    call("read", op, params).await
}

/// The same of one that writes.
async fn write(op: &str, params: Value) -> Result<Value, String> {
    call("write", op, params).await
}

async fn call(method: &str, op: &str, mut params: Value) -> Result<Value, String> {
    params["op"] = op.into();
    let answer = GitHubImplement::call(method.into(), params.to_string(), Call::default()).await;
    answer
        .map(|a| serde_json::from_str(&a).unwrap())
        .map_err(|e| e.message().to_owned())
}

fn out(v: &Value) -> Result<Output, ExecError> {
    Ok(Output {
        stdout: v.to_string(),
        stderr: String::new(),
    })
}

fn issue(number: u32) -> Value {
    json!({ "number": number, "title": "t", "state": "OPEN", "url": format!("https://github.com/o/r/issues/{number}"), "updatedAt": "1" })
}

/// The answer to the read of a worktree's items, with the issue its branch is named after.
fn items_with(issue: &Value) -> Value {
    json!({ "data": { "repository": { format!("n{}", issue["number"]): issue } } })
}

fn is_items(c: &GithubCall) -> bool {
    c.args[0] == "api"
}

/// A host at START whose GitHub has every issue it is asked for, unchanged.
fn host() -> FakeHost {
    let host = FakeHost::new();
    host.now(START).on_github(|c| {
        let number = if is_items(c) { 7 } else { c.args[2].parse().unwrap() };
        out(&if is_items(c) {
            items_with(&issue(number))
        } else {
            issue(number)
        })
    });
    host
}

fn items(worktree: &str) -> Value {
    json!({ "repo": "o/r", "branch": "feat/7-x", "worktree": worktree })
}

fn item(number: u32) -> Value {
    json!({ "repo": "o/r", "kind": "issues", "number": number })
}

fn file(host: &FakeHost, name: &str) -> String {
    format!("{}/{name}", host.data_dir())
}

fn json_of(host: &FakeHost, name: &str) -> Value {
    serde_json::from_str(&fs::read_to_string(file(host, name)).unwrap()).unwrap()
}

/// The names in the data-dir.
fn names(host: &FakeHost) -> Vec<String> {
    let entries = fs::read_dir(host.data_dir()).unwrap();
    let mut names: Vec<_> = entries.map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

fn max_ages(host: &FakeHost, of: fn(&GithubCall) -> bool) -> Vec<Option<u32>> {
    let calls = host.github_calls();
    calls.iter().filter(|c| of(c)).map(|c| c.max_age_seconds).collect()
}

/// `f` for each case, each as a part that has just started.
fn each<T: Send, const N: usize>(cases: [T; N], f: impl Fn(T) + Sync) {
    let f = &f;
    std::thread::scope(|s| {
        for case in cases {
            s.spawn(move || f(case));
        }
    });
}

// ---- the files ----

#[test]
fn a_file_that_is_not_json_is_set_aside_and_not_written_over() {
    each(["", "{\"worktrees\": {\"/w\": {\"repo\""], |broken| {
        let host = host();
        fs::create_dir_all(host.data_dir()).unwrap();
        fs::write(file(&host, "worktrees.json"), broken).unwrap();
        fs::write(file(&host, "seen.json"), broken).unwrap();
        block_on(read("items", items("/w"))).unwrap();
        block_on(read(
            "seen",
            json!({ "repo": "o/r", "number": 7, "marks": { "comment": "2026-12-01" } }),
        ))
        .unwrap();

        let names = names(&host);
        assert_eq!(names.len(), 4, "{names:?}");
        for name in ["seen.json", "worktrees.json"] {
            let aside = names
                .iter()
                .find(|n| n.starts_with(&format!("{name}.broken-")))
                .unwrap();
            assert_eq!(fs::read_to_string(file(&host, aside)).unwrap(), broken);
        }
        assert_eq!(
            json_of(&host, "worktrees.json")["worktrees"]["/w"]["branch"],
            "feat/7-x"
        );
        assert_eq!(
            json_of(&host, "seen.json")["items"]["o/r#7"]["marks"],
            json!({ "comment": "2026-12-01" })
        );
        assert_eq!(host.logs().len(), 2);
    });
}

#[test]
fn what_github_gave_is_shown_also_when_nothing_can_be_read_or_written() {
    // A folder where a file should be cannot be read, and a file where the data-dir should be cannot hold one.
    each([true, false], |folder| {
        let host = host();
        if folder {
            fs::create_dir_all(file(&host, "worktrees.json/x")).unwrap();
            fs::create_dir_all(file(&host, "seen.json/x")).unwrap();
        } else {
            fs::write(host.data_dir(), "").unwrap();
        }
        assert_eq!(block_on(read("items", items("/w"))).unwrap()["named"]["number"], 7);
        let news = json!({ "repo": "o/r", "items": [{ "kind": "issues", "number": 7 }] });
        assert_eq!(block_on(read("news", news)).unwrap(), json!({}));
        // What is kept stays in memory.
        assert_eq!(block_on(read("status", json!({}))).unwrap()["worktrees"], 1);
        let logs = host.logs();
        for name in ["worktrees.json", "seen.json"] {
            assert!(logs.iter().any(|(_, l)| l.contains(name)), "{logs:?}");
        }
        if folder {
            assert_eq!(names(&host), ["seen.json", "worktrees.json"]);
            assert!(fs::exists(file(&host, "worktrees.json/x")).unwrap());
        }
    });
}

#[test]
fn what_the_version_before_writes_while_this_one_takes_over_is_kept() {
    let host = host();
    block_on(read("items", items("/w"))).unwrap();
    block_on(read(
        "seen",
        json!({ "repo": "o/r", "number": 7, "marks": { "comment": "2026-12-01" } }),
    ))
    .unwrap();
    let kept = json!({ "worktrees": {
        "/old": { "repo": "o/r", "seenAt": START - 1 },
        "/w": { "repo": "o/r", "branch": "feat/7-x", "seenAt": START - 1 },
    } });
    fs::write(file(&host, "worktrees.json"), kept.to_string()).unwrap();
    let seen = json!({ "items": {
        "o/r#7": { "marks": { "comment": "2026-11-01", "review": "2026-12-02" }, "at": START },
        "o/r#8": { "marks": { "check": "2026-12-03" }, "at": START },
    } });
    fs::write(file(&host, "seen.json"), seen.to_string()).unwrap();

    block_on(read("items", items("/w2"))).unwrap();
    block_on(read("seen", json!({ "repo": "o/r", "number": 9 }))).unwrap();
    let worktrees = json_of(&host, "worktrees.json")["worktrees"].clone();
    assert_eq!(
        worktrees.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["/old", "/w", "/w2"]
    );
    assert_eq!(worktrees["/w"]["seenAt"], START);
    let items = json_of(&host, "seen.json")["items"].clone();
    assert_eq!(
        items["o/r#7"]["marks"],
        json!({ "comment": "2026-12-01", "review": "2026-12-02" })
    );
    assert_eq!(items["o/r#8"]["marks"], json!({ "check": "2026-12-03" }));
}

#[test]
fn only_so_many_are_kept_the_oldest_go_first() {
    let host = host();
    let many = |n: u64, of: fn(u64) -> (String, Value)| (0..n).map(of).collect::<Map<_, _>>();
    let worktrees = many(500, |i| {
        (format!("/w{i}"), json!({ "repo": "o/r", "seenAt": START - 1 - i }))
    });
    let items = many(2000, |i| {
        (format!("o/r#{}", i + 1), json!({ "marks": {}, "at": START - 1 - i }))
    });
    fs::create_dir_all(host.data_dir()).unwrap();
    fs::write(
        file(&host, "worktrees.json"),
        json!({ "worktrees": worktrees }).to_string(),
    )
    .unwrap();
    fs::write(file(&host, "seen.json"), json!({ "items": items }).to_string()).unwrap();
    block_on(read("items", self::items("/new"))).unwrap();
    block_on(read("seen", json!({ "repo": "o/r", "number": 5000 }))).unwrap();

    let worktrees = json_of(&host, "worktrees.json")["worktrees"].clone();
    assert_eq!(worktrees.as_object().unwrap().len(), 500);
    assert!(worktrees.get("/new").is_some() && worktrees.get("/w498").is_some() && worktrees.get("/w499").is_none());
    let items = json_of(&host, "seen.json")["items"].clone();
    assert_eq!(items.as_object().unwrap().len(), 2000);
    assert!(items.get("o/r#5000").is_some() && items.get("o/r#2000").is_none());
}

#[test]
fn a_page_that_shows_a_worktree_without_reading_it_is_written_down_every_10_minutes() {
    let host = host();
    block_on(read("items", items("/w"))).unwrap();
    for m in 1..=25 {
        host.now(START + m * MINUTE);
        block_on(read("merged", json!({ "shown": ["/w"] }))).unwrap();
    }
    assert_eq!(
        json_of(&host, "worktrees.json")["worktrees"]["/w"]["seenAt"],
        START + 20 * MINUTE
    );
}

// ---- how old an answer may be ----

#[test]
fn an_item_changed_while_it_was_read_is_not_read_from_what_was_kept_until_then() {
    let host = FakeHost::new();
    let updated = Rc::new(Cell::new("1"));
    let of = updated.clone();
    host.now(START).on_github(move |c| {
        let mut issue = issue(7);
        issue["updatedAt"] = of.get().into();
        out(&if is_items(c) { items_with(&issue) } else { issue })
    });
    block_on(read("items", items("/w"))).unwrap();
    host.advance(Duration::from_secs(20));

    host.answers_after(Duration::from_secs(5));
    updated.set("2");
    let tabs = host.start(read("items", items("/w")));
    host.advance(Duration::from_secs(1));
    let first = host.start(read("item", item(7)));
    // The tabs' read ends 5 s after it began, with the change; the item's, which may be of before it, 1 s later.
    host.advance(Duration::from_secs(10));
    assert!(first.is_done() && tabs.is_done());

    let again = host.start(read("item", item(7)));
    host.advance(Duration::from_secs(5));
    assert!(again.is_done());
    // Kept since the item's read ended, 5 s before; not since the change was read, 6 s before.
    assert_eq!(max_ages(&host, |c| !is_items(c)), [Some(21), Some(5)]);
}

#[test]
fn an_age_goes_to_gasho_daemon_in_whole_seconds() {
    let host = host();
    block_on(read("items", items("/w"))).unwrap();
    for ms in [400, 600, 9_600] {
        host.now(START + ms);
        block_on(read("item", item(7))).unwrap();
    }
    assert_eq!(max_ages(&host, |c| !is_items(c)), [Some(0), Some(1), Some(10)]);
}

#[test]
fn a_field_gh_does_not_know_is_left_out_by_reads_that_ran_at_the_same_time() {
    let host = FakeHost::new();
    host.answers_after(Duration::from_secs(1)).on_github(|c| {
        if c.args.last().unwrap().contains("isPinned") {
            return Err(ExecError::exited(
                1,
                "",
                "Unknown JSON field: \"isPinned\"\nAvailable fields:\n",
            ));
        }
        out(&issue(c.args[2].parse().unwrap()))
    });
    let numbers = json!([1, 2, 3].map(|n| json!({ "kind": "issues", "number": n })));
    host.run_until(read("news", json!({ "repo": "o/r", "items": numbers })))
        .unwrap();
    // Each was refused once and read again; the log says it once.
    assert_eq!(host.github_calls().len(), 6);
    assert_eq!(host.logs().len(), 1);
    assert_eq!(json_of(&host, "seen.json")["items"].as_object().unwrap().len(), 3);
}

// ---- whether a pull request can be merged ----

#[test]
fn a_pull_request_that_github_works_out_is_read_again_once_after_2_500_ms() {
    // What GitHub says at the first and at the second read, and what the screen is told.
    let cases = [
        (["UNKNOWN", "MERGEABLE"], json!([]), 2),
        (["UNKNOWN", "UNKNOWN"], json!([{ "kind": "unknown" }]), 2),
        (["UNKNOWN", ""], json!("この番号の Pull request は見つかりません。"), 2),
        (["MERGEABLE", "MERGEABLE"], json!([]), 1),
    ];
    each(cases, |(says, told, reads)| {
        let host = FakeHost::new();
        let asked = Cell::new(0);
        host.now(START).on_github(move |_| {
            let mergeable = says[asked.replace(asked.get() + 1)];
            let pull = json!({ "mergeable": mergeable, "mergeStateStatus": mergeable });
            let pull = (!mergeable.is_empty()).then_some(pull);
            out(&json!({ "data": { "repository": { "pullRequest": pull } } }))
        });
        let read = host.start(read("mergeable", json!({ "repo": "o/r", "number": 7 })));
        host.advance(Duration::from_millis(2_499));
        assert_eq!(host.github_calls().len(), 1);
        assert_eq!(read.is_done(), reads == 1);
        host.advance(Duration::from_millis(1));
        assert!(read.is_done());
        let ages = [Some(55), Some(0)];
        assert_eq!(max_ages(&host, |_| true), ages[..reads]);
        let gave = read.take().unwrap();
        let gave = gave.map_or_else(Value::from, |merge| merge["blockers"].clone());
        assert_eq!(gave, told);
    });
}

// ---- what is sent ----

#[test]
fn a_body_is_sent_whole_and_a_long_comment_cut_between_characters() {
    let host = FakeHost::new();
    host.on_github(|_| {
        let mut issue = issue(7);
        issue["body"] = "本".repeat(65_536).into();
        let long = format!("{}👍🏽{}", "c".repeat(59_999), "c".repeat(100));
        issue["comments"] = json!([{ "createdAt": "2026-12-01T00:00:00Z", "body": long }]);
        out(&issue)
    });
    let item = block_on(read("item", item(7))).unwrap();
    assert_eq!(item["body"], "本".repeat(65_536));
    let cut = format!(
        "{}\n\n…（長いので、ここから先は GitHub で読んでください）",
        "c".repeat(59_999)
    );
    assert_eq!(item["comments"][0]["body"], cut);
}

#[test]
fn only_the_images_that_not_everyone_can_read_are_copied() {
    const PRIVATE: &str = "https://github.com/user-attachments/assets/6ccdf6c6-91fd-4d53-86ba-ef9e6236b80e";
    const PUBLIC: &str = "https://github.com/user-attachments/assets/1b2c3d4e-0000-4000-8000-00000000abcd";
    const FAILS: &str = "https://github.com/user-attachments/assets/9f8e7d6c-0000-4000-8000-00000000abcd";
    let host = FakeHost::new();
    host.on_read_attachment(|url| match url {
        PRIVATE => Ok(Some(Attachment {
            media_type: "image/png".into(),
            data: vec![1, 2, 3],
            src: "gasho-asset:machine-1/abc".into(),
        })),
        PUBLIC => Ok(None),
        _ => Err(ExecError::exited(1, "", "")),
    });
    let urls = [PRIVATE, PUBLIC, FAILS, "https://example.com/a.png", PRIVATE];
    let copies = block_on(read("images", json!({ "urls": urls }))).unwrap();
    assert_eq!(copies, json!({ PRIVATE: "data:image/png;base64,AQID" }));
    assert_eq!(host.attachments_read(), [PRIVATE, PUBLIC, FAILS]);
}

// ---- the texts gh reads from a file ----

/// The file that a command of gh reads a text from.
fn text_file(c: &GithubCall) -> &str {
    let of = |a: &'static str| c.args.iter().find_map(move |arg| arg.strip_prefix(a));
    of("--body-file=").or_else(|| of("body=@")).unwrap()
}

/// The operations that write a text, with it.
fn texts(body: &str) -> [(&'static str, Value, &'static str); 3] {
    [
        (
            "edit",
            json!({ "repo": "o/r", "kind": "issues", "number": 7, "body": body }),
            "本文",
        ),
        (
            "comment",
            json!({ "repo": "o/r", "kind": "pulls", "number": 7, "body": body }),
            "コメント",
        ),
        (
            "comment-edit",
            json!({ "repo": "o/r", "id": "IC_1", "body": body }),
            "コメント",
        ),
    ]
}

#[test]
fn a_text_of_65_536_characters_reaches_gh_in_a_file_of_the_data_dir_which_goes_after() {
    each([true, false], |succeeds| {
        let host = FakeHost::new();
        // 3 bytes a character: past the 128 KiB that Linux takes at most per argument.
        let body = format!("@/etc/passwd\n{}", "あ".repeat(65_536 - 13));
        let sent = Rc::new(Cell::new(0));
        let (count, text, dir) = (sent.clone(), body.clone(), host.data_dir());
        host.on_github(move |c| {
            let file = text_file(c);
            assert_eq!(std::path::Path::new(file).parent().unwrap().to_str(), Some(&*dir));
            assert!(fs::read_to_string(file).unwrap() == text);
            assert!(c.args.iter().all(|a| a.len() < 1024));
            count.set(count.get() + 1);
            if succeeds {
                out(&json!({}))
            } else {
                Err(ExecError::exited(1, "", "HTTP 502: Bad Gateway\n"))
            }
        });
        for (op, params, _) in texts(&body) {
            assert_eq!(block_on(write(op, params)).is_ok(), succeeds, "{op}");
            assert_eq!(names(&host), [""; 0], "{op}");
        }
        assert_eq!(sent.get(), 3);
        for (op, params, what) in texts(&"あ".repeat(65_537)) {
            let refused = block_on(write(op, params)).unwrap_err();
            assert_eq!(refused, format!("{what}が長すぎます（65,536 文字まで）。"));
        }
        assert_eq!(sent.get(), 3);
    });
}

#[test]
fn half_a_character_in_a_text_is_written_as_u_fffd() {
    let host = FakeHost::new();
    host.on_github(|c| {
        assert_eq!(fs::read_to_string(text_file(c)).unwrap(), "a\u{fffd}b");
        out(&json!({}))
    });
    let params = r#"{ "op": "comment", "repo": "o/r", "kind": "issues", "number": 7, "body": "a\ud83db" }"#;
    let answer = block_on(GitHubImplement::call("write".into(), params.into(), Call::default()));
    assert_eq!(answer.unwrap(), r#"{"ok":true}"#);
}

#[test]
fn a_call_that_is_stopped_leaves_no_text_and_one_a_stopped_part_left_goes_3_minutes_after_the_start() {
    let host = FakeHost::new();
    host.answers_after(Duration::from_secs(5))
        .on_github(|_| out(&json!({})));
    let (op, params, _) = texts("b")[1].clone();
    let stopped = host.start(with_timeout(Duration::from_secs(1), write(op, params)));
    assert_eq!(names(&host).len(), 1);
    host.advance(Duration::from_secs(1));
    assert!(stopped.take().unwrap().is_err());
    assert_eq!(names(&host), [""; 0]);

    // The version before may still give gh one of these.
    for name in ["text-1.md", "text-2.md.0123.tmp", "worktrees.json", "other.md"] {
        fs::write(file(&host, name), "{}").unwrap();
    }
    let run = host.start(GitHubImplement::run());
    host.advance(Duration::from_secs(179));
    assert_eq!(names(&host).len(), 4);
    host.advance(Duration::from_secs(1));
    assert_eq!(names(&host), ["other.md", "worktrees.json"]);
    assert!(!run.is_done());
}

// ---- a change that GitHub may have made ----

const STOPPED: &str = "stopped (took too long or was aborted)";

/// The error of a gh that gasho-daemon stopped for its time.
fn stopped() -> ExecError {
    ExecError {
        message: format!("Command failed: gh … ({STOPPED})\n"),
        ..ExecError::killed("gh")
    }
}

#[test]
fn a_change_whose_gh_was_stopped_may_have_been_made_and_its_message_says_so() {
    let host = FakeHost::new();
    host.on_github(|c| {
        if c.write {
            return Err(stopped());
        }
        out(&json!({ "id": "PR_1" }))
    });
    let writes = [
        ("comment", json!({ "kind": "issues", "body": "LGTM" })),
        ("create-label", json!({ "name": "bug", "color": "1d76db" })),
        ("merge", json!({ "action": "merge", "method": "squash" })),
        ("rerun", json!({ "run": 5 })),
        ("revert", json!({})),
    ];
    for (n, (op, mut params)) in writes.into_iter().enumerate() {
        params["repo"] = "o/r".into();
        params["number"] = 12.into();
        let said = block_on(write(op, params)).unwrap_err();
        assert!(said.contains("GitHub で行われたか分かりません"), "{op}: {said}");
        // The screen knows it by this very text (WRITE_UNKNOWN of src/unknown.ts).
        assert!(
            include_str!("../src/unknown.ts").contains(&format!("\"{said}\"")),
            "{op}: {said}"
        );
        // The log has why.
        let logs = host.logs();
        assert_eq!(logs.len(), n + 1, "{op}: {logs:?}");
        assert!(logs[n].1.contains(STOPPED), "{op}: {logs:?}");
    }
}

#[test]
fn a_change_that_failed_or_whose_read_before_it_was_stopped_keeps_its_message() {
    let said = |answer: fn(&GithubCall) -> ExecError, op: &str, params: Value| {
        let host = FakeHost::new();
        host.on_github(move |c| Err(answer(c)));
        block_on(write(op, params)).unwrap_err()
    };
    let comment = json!({ "repo": "o/r", "kind": "issues", "number": 12, "body": "LGTM" });
    assert_eq!(
        said(|_| ExecError::exited(1, "", "HTTP 403: Forbidden"), "comment", comment),
        "GitHub での処理に失敗しました：HTTP 403: Forbidden"
    );
    let link = json!({ "repo": "o/r", "number": 12, "issue": 3, "linked": true });
    let read_stopped = |c: &GithubCall| {
        assert!(!c.write);
        stopped()
    };
    assert_eq!(
        said(read_stopped, "link-issue", link),
        "GitHub からの応答が遅く、読み込めませんでした。"
    );
}

// ---- the failed jobs run again ----

#[test]
fn after_the_failed_jobs_run_again_their_start_is_waited_for_up_to_10_seconds() {
    // The jobs as GitHub shows them at each read, how many reads there are, and whether the log says something.
    let done = || json!({ "jobs": [{ "status": "completed" }] });
    let cases = [
        (
            vec![
                done(),
                done(),
                json!({ "jobs": [{ "status": "completed" }, { "status": "queued" }] }),
            ],
            3,
            false,
        ),
        (vec![json!({ "jobs": [{ "status": "in_progress" }] })], 1, false),
        (vec![done()], 10, false),
        (vec![json!({})], 10, false),
        (vec![done(), Value::Null], 2, true),
    ];
    std::thread::scope(|s| {
        for (jobs, reads, logs) in cases {
            s.spawn(move || {
                let host = host();
                block_on(read("items", items("/w"))).unwrap();
                let asked = Cell::new(0);
                host.on_github(move |c| {
                    if c.args[0] == "run" {
                        assert!(c.write && c.repo.as_deref() == Some("o/r"));
                        assert_eq!(c.args, ["run", "rerun", "5", "--failed", "--repo", "o/r"]);
                        return out(&json!({}));
                    }
                    if c.args[0] == "api" && c.args[1] == "graphql" {
                        return out(&items_with(&issue(7)));
                    }
                    if c.args[0] == "issue" {
                        return out(&issue(7));
                    }
                    assert_eq!(
                        c.args,
                        ["api", "repos/o/r/actions/runs/5/jobs?filter=latest&per_page=100"]
                    );
                    assert_eq!((c.max_age_seconds, &c.repo), (Some(0), &None));
                    let n = asked.replace(asked.get() + 1);
                    match &jobs[n.min(jobs.len() - 1)] {
                        Value::Null => Err(ExecError::exited(1, "", "HTTP 502: Bad Gateway\n")),
                        jobs => out(jobs),
                    }
                });
                let jobs_reads = || {
                    host.github_calls()
                        .iter()
                        .filter(|c| c.args[1].starts_with("repos/"))
                        .count()
                };
                let rerun = host.start(write("rerun", json!({ "repo": "o/r", "run": 5 })));
                for n in 1..=reads {
                    host.advance(Duration::from_millis(999));
                    assert_eq!(jobs_reads(), n - 1);
                    assert!(!rerun.is_done());
                    host.advance(Duration::from_millis(1));
                    assert_eq!(jobs_reads(), n);
                }
                assert_eq!(rerun.take().unwrap(), Ok(json!({ "ok": true })));
                assert_eq!(host.logs().len(), usize::from(logs), "{:?}", host.logs());

                // What was read while it waited has the checks from before.
                host.advance(Duration::from_secs(3));
                block_on(read("item", item(7))).unwrap();
                assert_eq!(max_ages(&host, |c| c.args[0] == "issue"), [Some(3)]);
            });
        }
    });
}

// ---- the reads in the background ----

const HOUR: u64 = 60 * MINUTE;

/// A host whose data-dir has worktrees of o/<name>, each shown so many milliseconds before START, and whose GitHub has
/// nothing for them.
fn with_worktrees(shown: &[(String, u64)]) -> FakeHost {
    let host = FakeHost::new();
    host.now(START)
        .on_github(|_| out(&json!({ "data": { "repository": { "__typename": "Repository" } } })));
    let of = |(name, ago): &(String, u64)| {
        let kept = json!({ "repo": format!("o/{name}"), "seenAt": START - ago });
        (format!("/w/{name}"), kept)
    };
    let worktrees: Map<_, _> = shown.iter().map(of).collect();
    fs::create_dir_all(host.data_dir()).unwrap();
    fs::write(
        file(&host, "worktrees.json"),
        json!({ "worktrees": worktrees }).to_string(),
    )
    .unwrap();
    host
}

fn named(shown: &[(&str, u64)]) -> FakeHost {
    let shown: Vec<_> = shown.iter().map(|(name, ago)| ((*name).to_owned(), *ago)).collect();
    with_worktrees(&shown)
}

fn reads_of(host: &FakeHost, repo: &str) -> usize {
    let calls = host.github_calls();
    calls.iter().filter(|c| c.repo.as_deref() == Some(repo)).count()
}

/// Goes on for so many minutes, one after another.
fn minutes(host: &FakeHost, n: u64) {
    (0..n).for_each(|_| host.advance(Duration::from_millis(MINUTE)));
}

#[test]
fn a_worktree_of_the_last_hour_is_read_every_round_and_another_of_the_last_day_every_10_minutes() {
    let host = named(&[("now", 0), ("new", 58 * MINUTE), ("old", 2 * HOUR), ("gone", 25 * HOUR)]);
    let _run = host.start(GitHubImplement::run());
    host.advance(Duration::from_millis(MINUTE - 1));
    assert_eq!(host.github_calls().len(), 0);
    host.advance(Duration::from_millis(1));
    let reads = || ["now", "new", "old", "gone"].map(|name| reads_of(&host, &format!("o/{name}")));
    assert_eq!(reads(), [1, 1, 1, 0]);
    // "new" is of the last hour still at its second round, and leaves it.
    minutes(&host, 1);
    assert_eq!(reads(), [2, 2, 1, 0]);
    minutes(&host, 8);
    assert_eq!(reads(), [10, 2, 1, 0]);
    minutes(&host, 1);
    assert_eq!(reads(), [11, 2, 2, 0]);
    minutes(&host, 1);
    assert_eq!(reads(), [12, 3, 2, 0]);
    // As the tabs read, so that they share what gh gave.
    assert!(host.github_calls().iter().all(|c| c.max_age_seconds == Some(55)));

    // Opened, "old" is of the last hour.
    block_on(read("items", json!({ "repo": "o/old", "worktree": "/w/old" }))).unwrap();
    assert_eq!(reads(), [12, 3, 3, 0]);
    minutes(&host, 2);
    assert_eq!(reads(), [14, 3, 5, 0]);
}

#[test]
fn of_26_worktrees_3_of_the_last_hour_318_reads_are_made_an_hour() {
    let recent = (0..3).map(|i| (format!("recent{i}"), 0));
    let older = (0..23).map(|i| (format!("older{i}"), 2 * HOUR + i * 30 * MINUTE));
    let host = with_worktrees(&recent.chain(older).collect::<Vec<_>>());
    let _run = host.start(GitHubImplement::run());
    minutes(&host, 60);
    assert_eq!(host.github_calls().len(), 3 * 60 + 23 * 6);
}

#[test]
fn the_interval_set_applies_from_the_next_round_and_0_reads_nothing() {
    let host = named(&[("w", 0)]);
    let _run = host.start(GitHubImplement::run());
    // The first wait began with the interval of then.
    host.settings(json!({ "refreshSeconds": 120 }));
    minutes(&host, 1);
    assert_eq!(reads_of(&host, "o/w"), 1);
    minutes(&host, 1);
    assert_eq!(reads_of(&host, "o/w"), 1);
    minutes(&host, 1);
    assert_eq!(reads_of(&host, "o/w"), 2);
    host.settings(json!({ "refreshSeconds": 0 }));
    // The round that was waited for already.
    minutes(&host, 2);
    assert_eq!(reads_of(&host, "o/w"), 3);
    minutes(&host, 30);
    assert_eq!(reads_of(&host, "o/w"), 3);
    // Looked at again every minute.
    host.settings(json!({ "refreshSeconds": 10 }));
    minutes(&host, 1);
    assert_eq!(reads_of(&host, "o/w"), 3);
    host.advance(Duration::from_secs(10));
    assert_eq!(reads_of(&host, "o/w"), 4);
}

/// The issue and the pull requests of a worktree, all open but the last.
fn open_items() -> Value {
    let pull = |number: u32, state: &str| json!({ "__typename": "PullRequest", "number": number, "title": "t", "state": state, "url": format!("https://github.com/o/r/pull/{number}"), "updatedAt": "1" });
    json!({ "data": { "repository": {
        "n7": issue(7),
        "pulls": { "nodes": [pull(8, "OPEN"), pull(9, "OPEN"), pull(10, "CLOSED")] },
    } } })
}

#[test]
fn the_open_items_of_a_worktree_are_read_too_also_when_one_of_them_cannot_be() {
    let host = FakeHost::new();
    host.now(START).on_github(|c| match &*c.args[2] {
        "7" => out(&issue(7)),
        "8" => Err(ExecError::exited(1, "", "HTTP 502: Bad Gateway\n")),
        "9" => out(&json!({ "number": 9, "title": "t", "state": "OPEN", "url": "https://github.com/o/r/pull/9" })),
        _ => out(&open_items()),
    });
    block_on(read("items", items("/w"))).unwrap();
    let _run = host.start(GitHubImplement::run());
    minutes(&host, 1);
    let calls = host.github_calls();
    let read: Vec<_> = calls[1..].iter().map(|c| [&*c.args[0], &*c.args[2]]).collect();
    assert_eq!(read[1..], [["issue", "7"], ["pr", "8"], ["pr", "9"]]);
    assert_eq!(read.len(), 4);
    assert_eq!(host.logs().len(), 1);
}

#[test]
fn stop_ends_the_background_while_it_waits_and_while_gh_runs() {
    each([30, 61], |seconds| {
        let host = named(&[("a", 0), ("b", 0)]);
        host.answers_after(Duration::from_secs(5));
        let run = host.start(GitHubImplement::run());
        host.advance(Duration::from_secs(seconds));
        assert!(!run.is_done());
        host.run_until(GitHubImplement::stop());
        host.advance(Duration::ZERO);
        assert!(run.take().unwrap().is_ok());
        minutes(&host, 5);
        assert_eq!(host.github_calls().len(), usize::from(seconds > 60));
    });
}

// ---- the worktrees removed without asking ----

#[test]
fn of_two_pages_that_claim_a_worktree_at_once_one_removes_it() {
    let host = named(&[("w", 0)]);
    let claim = || {
        write(
            "auto-remove",
            json!({ "action": "claim", "worktree": "/w/w", "seenAt": START }),
        )
    };
    let (a, b) = host.run_until(gasho_plugin::futures::future::join(claim(), claim()));
    assert_eq!([a, b], [true, false].map(|claimed| Ok(json!({ "claimed": claimed }))));
}
