// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// How gh's answers are read (gh.rs), against what the TypeScript of git, github, github-implement, github-review and
// kanban answered for the same input (fixtures/github.json: by function, rows of [input, answer], recorded on Node.js
// 24 at a88ed0f), and the scenes of their tests. `plugin` has how each plugin uses gh.rs to say what it says.

mod common;

use common::{fixture, optional};
use gasho_plugin::gh::{self, CheckState, CloseReason, Decision, Failure, Name, Numbers, Review, State, Tell};
use gasho_plugin::{ExecError, PluginError, js};
use serde_json::{Value, json};

/// The failures of gh in each plugin's words: what it tells apart, and where its words are not the SDK's.
mod plugin {
    use super::*;

    const READ: &str = "GitHub から読み込めませんでした";

    pub fn git(e: &ExecError) -> String {
        let tell = Tell {
            too_large: true,
            numbers: Numbers::IssuesAndPullRequests,
            ..Tell::default()
        };
        gh::failure(e, tell).message(READ)
    }

    pub fn github(e: &ExecError) -> String {
        let tell = Tell {
            stdout: true,
            too_large: true,
            scopes: true,
            bad_credentials: true,
            ..Tell::default()
        };
        match gh::failure(e, tell) {
            Failure::NotFound => {
                "GitHub で読めませんでした。gh でログインしているアカウントに権限がないか、見つかりません。".into()
            }
            f => f.message(READ),
        }
    }

    pub fn implement(e: &ExecError) -> String {
        let tell = Tell {
            too_large: true,
            numbers: Numbers::IssuesAndPullRequests,
            names: true,
            ..Tell::default()
        };
        gh::failure(e, tell).message("GitHub での処理に失敗しました")
    }

    /// slice(0, 200) (without half of a surrogate pair), where the others cut between characters as shown.
    fn sliced(line: &str) -> String {
        let units: Vec<u16> = line.encode_utf16().take(200).collect();
        let whole = char::decode_utf16(units).filter_map(Result::ok);
        format!("{READ}：{}", whole.collect::<String>())
    }

    pub fn review(e: &ExecError) -> String {
        let tell = Tell {
            bad_credentials: true,
            numbers: Numbers::PullRequests,
            ..Tell::default()
        };
        match gh::failure(e, tell) {
            Failure::NoSuchNumber => "この番号の Pull request は見つかりません。".into(),
            Failure::Other(line) => sliced(&line),
            f => f.message(READ),
        }
    }

    pub fn kanban(e: &ExecError) -> String {
        match gh::failure(e, Tell::default()) {
            Failure::Other(line) => sliced(&line),
            f => f.message(READ),
        }
    }
}

fn exec_error(v: &Value) -> ExecError {
    ExecError {
        message: v["message"].as_str().unwrap().into(),
        exit_code: v["exitCode"].as_i64().map(|n| n as i32),
        not_found: v["notFound"] == true,
        killed: v["killed"] == true,
        stdout: v["stdout"].as_str().unwrap().into(),
        stderr: v["stderr"].as_str().unwrap().into(),
        for_person: false,
    }
}

fn failed(stderr: &str) -> ExecError {
    ExecError {
        message: format!("Command failed: gh pr view 7 --repo o/authentication-app (exit code 1)\n{stderr}"),
        ..ExecError::exited(1, "", stderr)
    }
}

/// { ok } or { error }, as the fixture has what a check of an argument gave.
fn tried<T: Into<Value>>(r: Result<T, PluginError>) -> Value {
    match r {
        Ok(v) => json!({ "ok": v.into() }),
        Err(PluginError::User(m)) => json!({ "error": m }),
        Err(PluginError::Internal(m)) => panic!("not for the person: {m}"),
    }
}

// ---- 1. failures ----

#[test]
fn failures_are_told_apart_as_each_plugin_does() {
    for (input, want) in fixture("failures") {
        let e = exec_error(&input);
        let got = json!({
            "git": plugin::git(&e),
            "github": plugin::github(&e),
            "implement": plugin::implement(&e),
            "review": plugin::review(&e),
            "kanban": plugin::kanban(&e),
            "scope": gh::missing_scope(&gh::all_text(&e)),
            "field": gh::unknown_json_field(&e),
            "notAPull": gh::not_a_pull(&e),
        });
        assert_eq!(got, want, "{input}");
    }
}

#[test]
fn failures_have_a_kind() {
    let all = Tell {
        stdout: true,
        too_large: true,
        scopes: true,
        bad_credentials: true,
        numbers: Numbers::IssuesAndPullRequests,
        names: true,
    };
    let kind = |stderr: &str| gh::failure(&failed(stderr), all);
    assert_eq!(gh::failure(&ExecError::not_found("gh"), all), Failure::NotInstalled);
    assert_eq!(gh::failure(&ExecError::killed("gh"), all), Failure::TimedOut);
    let too_large = ExecError {
        message: "Command failed: gh pr view 1 (output too large)\n".into(),
        ..ExecError::killed("gh")
    };
    assert_eq!(gh::failure(&too_large, all), Failure::TooLarge);
    // The plugins that do not tell it apart say that it took too long, as its `killed` says.
    assert_eq!(gh::failure(&too_large, Tell::default()), Failure::TimedOut);
    assert_eq!(kind("please run:  gh auth login"), Failure::LoggedOut);
    assert_eq!(kind("HTTP 401: Bad credentials"), Failure::LoggedOut);
    assert_eq!(
        kind("You need at least read:packages scope to list packages. (HTTP 403)"),
        Failure::MissingScope("read:packages")
    );
    assert_eq!(
        kind("Could not resolve to a PullRequest with the number of 1."),
        Failure::NoSuchNumber
    );
    assert_eq!(
        kind("Could not resolve to a Repository with the name 'o/r'."),
        Failure::NotFound
    );
    assert_eq!(
        kind("could not add label: 'won't fix' not found\n"),
        Failure::NoSuchName {
            what: Some(Name::Label),
            name: "won't fix".into()
        }
    );
    // GitHub's hourly limit is in gh's own words.
    assert_eq!(
        kind("HTTP 403: API rate limit exceeded for user ID 1."),
        Failure::Other("HTTP 403: API rate limit exceeded for user ID 1.".into())
    );
    let for_person = ExecError {
        for_person: true,
        message: "書き込めません。".into(),
        ..ExecError::exited(1, "", "")
    };
    assert_eq!(gh::failure(&for_person, all).message("x"), "書き込めません。");
}

#[test]
fn a_repository_named_after_authentication_is_not_taken_for_a_login() {
    for say in [
        plugin::git,
        plugin::github,
        plugin::implement,
        plugin::review,
        plugin::kanban,
    ] {
        assert!(say(&failed("HTTP 502: Bad Gateway")).ends_with("：HTTP 502: Bad Gateway"));
        assert!(say(&failed("error: authentication required")).contains("ログインしていません"));
    }
}

// ---- 2. the JSON of gh ----

fn label_json(l: &gh::Label) -> Value {
    optional(json!({ "name": l.name, "color": l.color }))
}

fn review_json(r: &Review, id: bool) -> Value {
    optional(json!({
        "id": r.id.as_ref().filter(|_| id),
        "author": r.author,
        "submittedAt": r.submitted_at,
        "state": r.state.as_str(),
        "body": r.body,
    }))
}

fn comment_json(c: &gh::Comment) -> Value {
    optional(json!({
        "author": c.author,
        "createdAt": c.created_at,
        "body": c.body,
        "url": c.url,
        "minimized": c.minimized.then_some(true),
    }))
}

#[test]
fn json_with_missing_and_odd_fields_is_read_as_the_plugins_do() {
    for (input, want) in fixture("comments") {
        let got: Vec<Value> = gh::comments(&input).iter().map(comment_json).collect();
        assert_eq!(json!(got), want, "{input}");
    }
    for (input, want) in fixture("reviews") {
        let all = gh::reviews(&input);
        let git: Vec<Value> = all.iter().filter(|r| !r.bare).map(|r| review_json(r, false)).collect();
        let implement: Vec<Value> = all.iter().map(|r| review_json(r, true)).collect();
        assert_eq!(json!({ "git": git, "implement": implement }), want, "{input}");
    }
    for (input, want) in fixture("labels") {
        let all = gh::labels(&input);
        // The git plugin's TypeScript fails (null here) on labels that are neither a list nor null; here there are none.
        let git: Vec<Value> = all.iter().map(label_json).collect();
        assert!(
            want["git"].is_null() && git.is_empty() || json!(git) == want["git"],
            "{input}"
        );
        let implement: Vec<Value> = all.iter().filter(|l| !l.name.is_empty()).map(label_json).collect();
        assert_eq!(json!(implement), want["implement"], "{input}");
    }
    for (input, want) in fixture("state") {
        let state = State::of(&input[0]);
        let reason = CloseReason::of(&input[1]).filter(|_| state == State::Closed);
        let got = json!({
            "state": state.as_str(),
            "git": reason.filter(|r| *r != CloseReason::Duplicate).map(CloseReason::as_str),
            "implement": reason.map(CloseReason::as_str),
            "exact": State::exact(&input[0]).map(State::as_str),
        });
        assert_eq!(got, want, "{input}");
    }
    for (input, want) in fixture("decision") {
        assert_eq!(json!(Decision::of(&input).map(Decision::as_str)), want, "{input}");
    }
    for (input, want) in fixture("num") {
        assert_eq!(json!(gh::num(&input).map(gh::json_num)), want, "{input}");
    }
    for (input, want) in fixture("time") {
        assert_eq!(json!(js::time(input.as_str().unwrap())), want, "{input}");
    }
}

#[test]
fn text_links_and_colors_are_taken_only_in_their_form() {
    let v = json!({ "a": "x", "empty": "", "n": 5, "author": { "login": "u" }, "u": "https://github.com/o/r", "e": "https://evil.example/x", "h": "http://github.com/o/r", "c": "D73a4a", "d": "red;" });
    assert_eq!((gh::text(&v["a"]), gh::text(&v["empty"])), (Some("x"), Some("")));
    assert_eq!((gh::text(&v["n"]), gh::text(&v["none"])), (None, None));
    assert_eq!((gh::filled(&v["a"]), gh::filled(&v["empty"])), (Some("x"), None));
    assert_eq!(
        (gh::login(&v["author"]), gh::login(&v["a"]), gh::login(&v["none"])),
        (Some("u"), None, None)
    );
    assert_eq!(gh::github_url(&v["u"]), Some("https://github.com/o/r"));
    assert_eq!(
        (gh::github_url(&v["e"]), gh::https_url(&v["e"])),
        (None, Some("https://evil.example/x"))
    );
    assert_eq!(gh::https_url(&v["h"]), None);
    assert_eq!(
        (gh::label_color(&v["c"]), gh::label_color(&v["d"])),
        (Some("D73a4a"), None)
    );
    assert!(gh::list(&v["a"]).is_empty());
}

// ---- 3. arguments ----

#[test]
fn numbers_and_names_from_a_screen_are_checked_as_the_plugins_do() {
    for (input, want) in fixture("number") {
        assert_eq!(tried(gh::number_arg(&input)), want, "{input}");
    }
    for (input, want) in fixture("numberOrText") {
        assert_eq!(tried(gh::number_or_text_arg(&input)), want, "{input}");
    }
    for (input, want) in fixture("id") {
        assert_eq!(tried(gh::id_arg(&input, "番号")), want, "{input}");
    }
    for (input, want) in fixture("repo") {
        assert_eq!(tried(gh::repo_arg(&input)), want, "{input}");
    }
    for (input, want) in fixture("repoOf") {
        let (owner, name) = (input[0].as_str().unwrap(), input[1].as_str().unwrap());
        assert_eq!(tried(gh::repo_of(owner, name)), want, "{input}");
    }
    for (input, want) in fixture("branch") {
        assert_eq!(tried(gh::branch_arg(&input)), want, "{input}");
    }
}

// ---- 4. long text ----

#[test]
fn text_is_cut_where_the_plugins_cut_it() {
    for (input, want) in fixture("cut") {
        let (text, max) = (input[0].as_str().unwrap(), input[1].as_u64().unwrap() as usize);
        assert_eq!(gh::cut(text, max, "…"), want.as_str().unwrap(), "{input}");
    }
}

#[test]
fn long_comments_and_reviews_are_cut_between_characters_and_the_latest_are_kept() {
    let x = "x".repeat(59_999);
    let long = format!("{x}👍🏽{}", "x".repeat(10_000));
    let cut = format!("{x}{}", gh::CUT_NOTE);
    let read = gh::comments(&json!([{ "createdAt": "c", "body": long }]));
    assert_eq!(read[0].body, cut);
    let read = gh::reviews(&json!([{ "submittedAt": "s", "state": "COMMENTED", "body": long }]));
    assert_eq!((read[0].body.as_str(), read[0].bare), (cut.as_str(), false));
    // 60,000 UTF-16 units are not too long, whatever their length in bytes.
    let whole = "😀".repeat(30_000);
    assert_eq!(gh::clip(&whole), whole);

    let comments: Vec<Value> = (0..205)
        .map(|i| json!({ "createdAt": "c", "body": format!("c{i}") }))
        .collect();
    let (kept, left_out) = gh::latest(gh::comments(&json!(comments)), 200);
    assert_eq!((kept.len(), kept[0].body.as_str(), left_out), (200, "c5", 5));
    assert_eq!(gh::latest(vec![1, 2], 2), (vec![1, 2], 0));
}

// ---- 5. checks ----

fn check_json(c: &gh::Check) -> Value {
    optional(json!({ "name": c.name, "state": c.state.as_str(), "url": c.url, "description": c.description }))
}

#[test]
fn checks_are_summed_up_with_the_cancelled_apart() {
    for (input, want) in fixture("checks") {
        let apart: Vec<Value> = gh::checks(&input).iter().map(check_json).collect();
        let mut review = gh::context_checks(&input);
        // github-review's TypeScript told the cancelled as failed.
        for c in review.iter_mut().filter(|c| c.state == CheckState::Cancelled) {
            c.state = CheckState::Failure;
        }
        let review: Vec<Value> = review.iter().map(check_json).collect();
        assert_eq!(json!({ "apart": apart, "review": review }), want, "{input}");
    }
    for (input, want) in fixture("rollup") {
        assert_eq!(json!(gh::rollup_state(&input).map(CheckState::as_str)), want, "{input}");
    }
    let cancelled = json!({ "__typename": "CheckRun", "name": "t", "status": "COMPLETED", "conclusion": "CANCELLED" });
    assert_eq!(gh::check_state(&cancelled), CheckState::Cancelled);
    assert_eq!(gh::context_checks(&json!([cancelled]))[0].state, CheckState::Cancelled);
}

#[test]
fn a_check_of_graphql_is_named_after_its_workflow_so_that_one_of_another_does_not_hide_it() {
    let run = |workflow: &str, conclusion: &str, at: &str| {
        json!({
            "__typename": "CheckRun", "name": "test", "status": "COMPLETED", "conclusion": conclusion, "startedAt": at,
            "checkSuite": { "workflowRun": { "workflow": { "name": workflow } } },
        })
    };
    let checks = gh::context_checks(&json!([
        run("CI", "FAILURE", "2026-12-22T16:00:00Z"),
        run("Docs", "SUCCESS", "2026-12-22T17:00:00Z"),
        run("test", "SUCCESS", "2026-12-22T17:00:00Z"),
        { "__typename": "StatusContext", "context": "epic-approved", "state": "PENDING" },
    ]));
    let shown = gh::parts::shown_checks(&checks);
    let names: Vec<&str> = shown.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["CI / test", "epic-approved", "Docs / test", "test"]);
}

#[test]
fn the_last_run_of_each_check_is_told_by_the_key_of_the_caller() {
    let run = |event: &str, at: &str| json!({ "name": "test", "event": event, "status": "COMPLETED", "startedAt": at });
    let runs = json!([
        run("push", "2026-12-22T16:00:00Z"),
        run("pull_request", "2026-12-22T17:00:00Z")
    ]);
    assert_eq!(gh::last_runs(&runs, |c| vec![&c["name"]]).len(), 1);
    assert_eq!(gh::last_runs(&runs, |c| vec![&c["name"], &c["event"]]).len(), 2);
}
