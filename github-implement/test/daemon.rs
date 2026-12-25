// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the samples (samples.rs) do not show of the daemon part: reads at the same time, the files of its data-dir that
//! are broken or cannot be written, private images, and what would make a sample too large.

use std::cell::Cell;
use std::fs;
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::ExecError;
use gasho_plugin::daemon::github::{Attachment, Output};
use gasho_plugin::daemon::{Call, DaemonPlugin};
use gasho_plugin::testing::{FakeHost, GithubCall, block_on};
use gasho_plugin_github_implement::GitHubImplement;
use serde_json::{Map, Value, json};

const START: u64 = 1_800_000_000_000;
const MINUTE: u64 = 60_000;

/// What an operation that reads gives: its answer, or the message for the person.
async fn read(op: &str, mut params: Value) -> Result<Value, String> {
    params["op"] = op.into();
    let answer = GitHubImplement::call("read".into(), params.to_string(), Call::default()).await;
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
        })),
        PUBLIC => Ok(None),
        _ => Err(ExecError::exited(1, "", "")),
    });
    let urls = [PRIVATE, PUBLIC, FAILS, "https://example.com/a.png", PRIVATE];
    let copies = block_on(read("images", json!({ "urls": urls }))).unwrap();
    assert_eq!(copies, json!({ PRIVATE: "data:image/png;base64,AQID" }));
    assert_eq!(host.attachments_read(), [PRIVATE, PUBLIC, FAILS]);
}
