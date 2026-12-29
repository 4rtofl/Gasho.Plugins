// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Making the worktree of a pull request, starting a session there, and what the sessions are sent: only for the pull
//! request the screen shows, with only what GitHub says of it now.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::github::Output;
use gasho_plugin::daemon::sessions::{InputResult, LaunchError, LaunchOptions, Started};
use gasho_plugin::testing::{FakeHost, GithubCall};
use gasho_plugin::view::Session;
use serde_json::{Value, json};

use crate::real_git::Temp;
use crate::{ASKED, SHA, answer, ask, in_data_dir, pull, read, write};

/// A clone of o/r in app, with a review worktree of #5, and GitHub's answer about #5, which the test may change.
pub struct Desk {
    pub temp: Temp,
    pub host: FakeHost,
    /// None: it cannot be read.
    pub pr: Rc<RefCell<Option<Value>>>,
}

const URL: &str = "https://github.com/o/r/pull/5";

impl Desk {
    pub fn new(name: &str) -> Self {
        let temp = Temp::new(name);
        temp.repository("app", "https://github.com/o/r.git");
        temp.git("app", &["worktree", "add", "-q", "--detach", &temp.path("review-r-5")]);
        let host = FakeHost::new();
        temp.serve(&host, |_, _, _| {});
        host.folders(&[&temp.path("app")]).now(ASKED);
        let pr = Rc::new(RefCell::new(Some(pull(5, json!({})))));
        let now = pr.clone();
        host.on_github(move |call| github(call, now.borrow().as_ref()));
        host.on_start(|_| Ok(started("s1")));
        host.on_send_input(|_| Ok(got()));
        Self { temp, host, pr }
    }

    /// GitHub says this of the pull request from now on, over what it said at first.
    pub fn says(&self, over: Value) {
        *self.pr.borrow_mut() = Some(pull(5, over));
    }

    pub fn worktree(&self) -> String {
        self.temp.path("review-r-5")
    }

    /// A session in the worktree.
    pub fn session(&self, id: &str) -> Session {
        Session {
            cwd: self.worktree(),
            ..crate::session(id)
        }
    }

    pub fn ask(&self, method: &str, over: Value) -> Result<Value, PluginError> {
        let mut params = json!({ "repo": "o/r", "number": 5, "url": URL });
        params
            .as_object_mut()
            .unwrap()
            .extend(over.as_object().unwrap().clone());
        self.host.run_until(ask(method, params))
    }

    /// Nothing was made, started or sent.
    fn did_nothing(&self) -> bool {
        self.host.launches().is_empty() && self.host.inputs().is_empty()
    }

    pub fn kept(&self, file: &str, list: &str) -> Vec<Value> {
        let is_there = std::path::Path::new(&self.host.data_dir()).join(file).exists();
        let list = is_there.then(|| read(&self.host, file)[list].clone());
        list.and_then(|l| l.as_array().cloned()).unwrap_or_default()
    }
}

fn github(call: &GithubCall, pr: Option<&Value>) -> Result<Output, gasho_plugin::ExecError> {
    if call.args[3].contains("r0: ") {
        return answer(json!({ "r0": null }));
    }
    match pr {
        // Those of the page and of what goes by itself, by number.
        Some(pr) if call.args[3].contains("l0: ") => answer(json!({ "l0": { "p5": pr } })),
        Some(pr) => {
            // As GitHub does: the latest ones, as many as asked for.
            let last = call.args[3].split_once("recent: comments(last: ").unwrap().1;
            let last: usize = last.split_once(')').unwrap().0.parse().unwrap();
            let mut pr = pr.clone();
            if let Some(nodes) = pr["recent"]["nodes"].as_array_mut() {
                nodes.drain(..nodes.len().saturating_sub(last));
            }
            answer(json!({ "repository": { "pullRequest": pr } }))
        }
        None => Err(gasho_plugin::ExecError::exited(1, "", "HTTP 502")),
    }
}

fn started(id: &str) -> Started {
    Started {
        id: id.into(),
        warning: None,
    }
}

fn got() -> InputResult {
    InputResult {
        queued: false,
        warning: None,
        unapplied: Vec::new(),
    }
}

/// The comment that holds the mark of my review.
pub fn marked(verdict: &str, sha: &str, url: &str) -> Value {
    json!({ "nodes": [{
        "viewerDidAuthor": true, "createdAt": "2026-11-18T09:00:00Z", "url": url,
        "body": format!("よいです。\n<!-- gasho-review verdict={verdict} sha={sha} -->"),
    }] })
}

fn user(e: Result<Value, PluginError>) -> String {
    match e {
        Err(PluginError::User(why)) => why,
        other => panic!("not refused for the person: {other:?}"),
    }
}

// ---- the texts ----

#[test]
fn what_is_sent_is_word_for_word_what_the_typescript_sent() {
    let recorded: Vec<Value> = serde_json::from_str(include_str!("instructions.json")).unwrap();
    let desk = Desk::new("texts");
    let origin = "https://github.com/4rtofl/app.git";
    desk.temp.git("app", &["remote", "set-url", "origin", origin]);
    let path = desk.temp.path("review-app-5");
    desk.temp.git("app", &["worktree", "add", "-q", "--detach", &path]);
    desk.host.sessions(&[Session {
        cwd: path,
        ..desk.session("s1")
    }]);
    for case in &recorded {
        let pr = &case["pr"];
        let kind = case["ask"].as_str();
        let verdict = if kind == Some("merge") { "mergeable" } else { "changes" };
        let url = pr["url"].as_str().unwrap();
        desk.says(json!({
            "title": pr["title"], "url": url, "headRefName": pr["branch"], "headRefOid": SHA,
            "repository": { "nameWithOwner": pr["repo"] }, "isCrossRepository": pr["fork"] == true,
            "headRepositoryOwner": { "login": pr["headOwner"] }, "viewerDidAuthor": pr["own"] == true,
            "maintainerCanModify": pr["canModify"] == true,
            "recent": marked(verdict, SHA, &format!("{url}#issuecomment-1")),
        }));
        let over = match kind {
            None => json!({ "sessionId": "s1", "template": case["body"] }),
            Some(kind) => {
                desk.host
                    .settings(json!({ "mergeMethod": case["method"], "deleteBranch": case["deleteBranch"] }));
                json!({ "sessionId": "s1", "kind": kind, "sha": SHA })
            }
        };
        let mut params = json!({ "repo": pr["repo"], "number": 5, "url": url });
        params
            .as_object_mut()
            .unwrap()
            .extend(over.as_object().unwrap().clone());
        let method = if kind.is_some() { "ask" } else { "review" };
        let out = desk.host.run_until(ask(method, params));
        assert!(out.is_ok(), "{out:?}: {case}");
        let sent = desk.host.inputs().pop().unwrap();
        assert_eq!(
            sent.text,
            case["text"].as_str().unwrap(),
            "{} {}",
            case["of"],
            case["ask"]
        );
        // Reviewing takes a high effort, following steps no more than medium, and mending what the session has.
        let effort = match kind {
            None => Some("high"),
            Some("fix") => None,
            Some(_) => Some("medium"),
        };
        assert_eq!(sent.options.effort.as_deref(), effort);
    }
}

#[test]
fn a_template_is_a_text_as_long_as_the_setting_lets_it_be() {
    let desk = Desk::new("long");
    desk.host.sessions(&[desk.session("s1")]);
    let send = |body: String| desk.ask("review", json!({ "sessionId": "s1", "template": body }));
    assert!(send("あ".repeat(4000)).is_ok());
    for bad in ["あ".repeat(4001), " \n".into()] {
        assert_eq!(user(send(bad)), "送る指示が正しくありません（4000 文字まで）。");
    }
    assert_eq!(desk.host.inputs().len(), 1);
}

// ---- only what GitHub says ----

#[test]
fn what_the_screen_says_of_a_pull_request_never_gets_into_what_is_sent() {
    let desk = Desk::new("said");
    desk.host.sessions(&[desk.session("s1")]);
    desk.says(
        json!({ "title": "GitHub の題", "recent": marked("mergeable", SHA, "https://github.com/o/r/pull/5#real") }),
    );
    let said = json!({
        "sessionId": "s1", "kind": "merge", "sha": SHA, "template": "{title} {branch}", "title": "画面の題", "branch": "from-the-screen",
        "mark": { "url": "https://example.com/" }, "method": "rebase", "path": "/elsewhere",
    });
    desk.ask("review", said.clone()).unwrap();
    desk.ask("ask", said).unwrap();
    let sent = desk.host.inputs();
    assert_eq!(sent.len(), 2);
    assert!(sent[0].text.starts_with("GitHub の題 feat/5\n"));
    assert!(sent[1].text.contains("https://github.com/o/r/pull/5#real"));
    for s in sent {
        for word in ["画面の題", "from-the-screen", "example.com", "--rebase", "/elsewhere"] {
            assert!(!s.text.contains(word), "{word} in {}", s.text);
        }
    }
}

#[test]
fn nothing_is_made_started_or_sent_for_another_pull_request_than_the_one_shown() {
    let desk = Desk::new("other");
    desk.host.sessions(&[desk.session("s1")]);
    let before = desk.temp.git("app", &["worktree", "list"]);
    let calls = [
        ("create", json!({})),
        ("start", json!({})),
        ("review", json!({ "sessionId": "s1", "template": "見て" })),
        ("ask", json!({ "sessionId": "s1", "kind": "merge", "sha": SHA })),
    ];
    let all = |why: &str| {
        for (method, over) in &calls {
            let refused = user(desk.ask(method, over.clone()));
            assert!(refused.contains(why), "{method}: {refused}");
        }
        assert!(desk.did_nothing());
        assert_eq!(desk.temp.git("app", &["worktree", "list"]), before);
    };
    desk.temp
        .git("app", &["remote", "set-url", "origin", "https://github.com/o/r.git"]);
    desk.says(json!({ "url": "https://github.com/o/moved/pull/5" }));
    all("画面に出ているものと違うので");
    *desk.pr.borrow_mut() = None;
    all("HTTP 502");
}

#[test]
fn a_verdict_is_found_behind_as_many_comments_as_the_panel_reads() {
    let desk = Desk::new("behind");
    desk.host.sessions(&[desk.session("s1")]);
    let mut recent = marked("mergeable", SHA, "https://github.com/o/r/pull/5#c");
    let comment = json!({ "viewerDidAuthor": false, "createdAt": "2026-11-18T09:30:00Z", "url": "https://github.com/o/r/pull/5#d", "body": "見ました" });
    let nodes = recent["nodes"].as_array_mut().unwrap();
    nodes.extend(vec![comment; 29]);
    desk.says(json!({ "recent": recent }));
    let out = desk.ask("ask", json!({ "sessionId": "s1", "kind": "merge", "sha": SHA }));
    assert!(out.is_ok(), "{out:?}");
    assert_eq!(desk.host.inputs().len(), 1);
}

#[test]
fn nothing_is_asked_of_a_verdict_that_is_not_the_one_shown() {
    let desk = Desk::new("verdict");
    desk.host.sessions(&[desk.session("s1")]);
    let url = "https://github.com/o/r/pull/5#c";
    let other = "f".repeat(40);
    let cases = [
        // Reviewed again since, with another verdict; pushed to since; merged since; no verdict any more.
        json!({ "recent": marked("changes", SHA, url) }),
        json!({ "recent": marked("mergeable", &other, url), "headRefOid": other }),
        json!({ "recent": marked("mergeable", SHA, url), "headRefOid": other }),
        json!({ "recent": marked("mergeable", SHA, url), "state": "MERGED" }),
        json!({}),
    ];
    for says in cases {
        desk.says(says.clone());
        let calls = [
            ("ask", json!({ "sessionId": "s1", "kind": "merge", "sha": SHA })),
            // Nor is a session started to ask it.
            ("start", json!({ "ask": { "kind": "merge", "sha": SHA } })),
        ];
        for (method, over) in calls {
            let why = user(desk.ask(method, over));
            assert!(
                why.contains("レビューの結果が、画面に出ているものから変わった"),
                "{method} {says}: {why}"
            );
        }
    }
    assert!(desk.did_nothing());

    desk.says(json!({ "recent": marked("mergeable", SHA, url) }));
    let started = desk.ask("start", json!({ "ask": { "kind": "merge", "sha": SHA } }));
    assert_eq!(started.unwrap()["sessionId"], "s1");
}

#[test]
fn a_session_elsewhere_is_sent_nothing() {
    let desk = Desk::new("elsewhere-session");
    let at = |id: &str, cwd: String| Session {
        cwd,
        ..desk.session(id)
    };
    desk.host.sessions(&[
        at("primary", desk.temp.path("app")),
        at("beside", desk.temp.path("review-r-55")),
        Session {
            managed: false,
            ..desk.session("not-gasho")
        },
        at("below", desk.temp.path("review-r-5/src")),
    ]);
    for id in ["primary", "beside", "not-gasho", "gone"] {
        let why = user(desk.ask("review", json!({ "sessionId": id, "template": "見て" })));
        assert_eq!(
            why,
            "このセッションは、Pull request #5 の worktree にはもうありません。"
        );
    }
    assert!(desk.did_nothing());
    assert!(
        desk.ask("review", json!({ "sessionId": "below", "template": "見て" }))
            .is_ok()
    );
}

// ---- starting a session ----

#[test]
fn a_session_starts_in_the_worktree_as_the_person_starts_one() {
    let desk = Desk::new("start");
    desk.host.on_start(|_| {
        Ok(Started {
            id: "s1".into(),
            warning: Some("このモデルはありません。".into()),
        })
    });
    let out = desk.ask("start", json!({})).unwrap();
    assert_eq!(
        out,
        json!({ "sessionId": "s1", "path": desk.worktree(), "trusted": false, "warning": "このモデルはありません。" })
    );
    let as_asked = LaunchOptions {
        tables: true,
        ..LaunchOptions::new(desk.worktree())
    };
    assert_eq!(desk.host.launches(), [as_asked]);
}

#[test]
fn a_session_just_started_gets_the_review_before_it_is_listed_and_another_does_not() {
    let desk = Desk::new("just-started");
    let review = |id: &str| desk.ask("review", json!({ "sessionId": id, "template": "見て" }));
    assert!(review("s1").is_err());
    desk.ask("start", json!({})).unwrap();
    assert!(desk.host.inputs().is_empty());
    review("s1").unwrap();
    assert_eq!(desk.host.inputs().len(), 1);
    assert!(review("s2").is_err());
    assert_eq!(desk.host.inputs().len(), 1);
}

#[test]
fn a_folder_not_trusted_is_asked_about_with_its_warnings_and_trusted_only_for_those() {
    let desk = Desk::new("trust");
    let warnings = Rc::new(RefCell::new(vec!["hooks があります".to_owned()]));
    let now = warnings.clone();
    desk.host.on_start(move |o| {
        if o.trust {
            Ok(started("s1"))
        } else {
            Err(LaunchError::NeedsTrust(now.borrow().clone()))
        }
    });
    let asked = json!({ "trust": { "path": desk.worktree(), "warnings": ["hooks があります"] } });
    assert_eq!(desk.ask("start", json!({})).unwrap(), asked);
    // What the person agreed to is not what there is now.
    assert_eq!(desk.ask("start", json!({ "trust": [] })).unwrap(), asked);
    assert!(desk.host.launches().iter().all(|o| !o.trust));
    let out = desk.ask("start", json!({ "trust": ["hooks があります"] })).unwrap();
    assert_eq!((&out["sessionId"], &out["trusted"]), (&json!("s1"), &json!(true)));
    // Agreed once, a folder without warnings is trusted too.
    warnings.borrow_mut().clear();
    assert_eq!(desk.ask("start", json!({ "trust": [] })).unwrap()["trusted"], true);
}

#[test]
fn a_session_starts_in_a_forks_code_only_once_the_person_saw_what_it_holds() {
    let desk = Desk::new("fork");
    desk.says(json!({ "isCrossRepository": true, "headRepositoryOwner": { "login": "someone" } }));
    let path = desk.worktree();
    std::fs::create_dir(format!("{path}/.claude")).unwrap();
    let asked = json!({ "fork": { "path": path, "files": [".claude/"], "title": "直す", "author": null } });
    assert_eq!(desk.ask("start", json!({})).unwrap(), asked);
    // Another file came since.
    std::fs::write(format!("{path}/CLAUDE.md"), "").unwrap();
    let out = desk.ask("start", json!({ "fork": [".claude/"] })).unwrap();
    assert_eq!(out["fork"]["files"], json!([".claude/", "CLAUDE.md"]));
    assert!(desk.did_nothing());
    let out = desk.ask("start", json!({ "fork": [".claude/", "CLAUDE.md"] })).unwrap();
    assert_eq!(out["sessionId"], "s1");
}

#[test]
fn no_session_starts_without_a_worktree() {
    let desk = Desk::new("none");
    desk.temp.git("app", &["worktree", "remove", &desk.worktree()]);
    let why = user(desk.ask("start", json!({})));
    assert_eq!(why, "Pull request #5 の worktree がありません。");
    assert!(desk.did_nothing());
}

// ---- what is kept of what was sent ----

#[test]
fn a_session_sent_a_review_is_kept_before_it_gets_it_and_forgotten_when_it_did_not() {
    let desk = Desk::new("track");
    desk.host.sessions(&[desk.session("s1")]);
    desk.says(json!({ "recent": marked("changes", SHA, "https://github.com/o/r/pull/5#before") }));
    let dir = desk.host.data_dir();
    let had = Rc::new(Cell::new(false));
    let seen = had.clone();
    desk.host.on_send_input(move |_| {
        let has = |file: &str| std::fs::read_to_string(format!("{dir}/{file}")).unwrap().contains("s1");
        seen.set(has("session-removals.json") && has("review-sessions.json"));
        Ok(InputResult {
            warning: Some("effort を変えられませんでした。".into()),
            ..got()
        })
    });
    let review = json!({ "sessionId": "s1", "template": "見て" });
    let out = desk.ask("review", review.clone()).unwrap();
    assert_eq!(
        out,
        json!({ "queued": false, "warning": "effort を変えられませんでした。" })
    );
    assert!(had.get());
    let kept = desk.kept("session-removals.json", "sessions");
    assert_eq!(
        kept,
        [
            json!({ "sessionId": "s1", "repo": "o/r", "number": 5, "at": ASKED, "before": "https://github.com/o/r/pull/5#before" })
        ]
    );

    desk.host
        .on_send_input(|_| Err(PluginError::user("セッションがありません。")));
    assert_eq!(user(desk.ask("review", review)), "セッションがありません。");
    assert_eq!(desk.kept("session-removals.json", "sessions"), [json!(null); 0]);
    assert_eq!(desk.kept("review-sessions.json", "sessions"), [json!(null); 0]);
}

#[test]
fn a_review_goes_on_when_it_cannot_be_kept_but_nothing_is_sent_to_a_session_that_may_go() {
    let desk = Desk::new("unkept");
    desk.host.sessions(&[desk.session("s1")]);
    desk.says(json!({ "recent": marked("mergeable", SHA, "https://github.com/o/r/pull/5#c") }));
    let files = ["session-removals.json", "review-sessions.json", "cleanups.json"];
    for file in files {
        // A folder in its place: the system reads no file there, whoever runs the test.
        std::fs::create_dir_all(in_data_dir(&desk.host, file)).unwrap();
    }
    assert!(
        desk.ask("review", json!({ "sessionId": "s1", "template": "見て" }))
            .is_ok()
    );
    let merge = json!({ "sessionId": "s1", "kind": "merge", "sha": SHA, "cleanup": true });
    let refused = desk.ask("ask", merge.clone());
    assert!(matches!(refused, Err(PluginError::Internal(_))), "{refused:?}");
    assert_eq!(desk.host.inputs().len(), 1);

    std::fs::remove_dir(in_data_dir(&desk.host, files[0])).unwrap();
    let sent = desk.ask("ask", merge).unwrap();
    assert_eq!(sent["unfollowed"], "覚えておくファイルに書けませんでした。");
    for file in &files[1..] {
        assert!(in_data_dir(&desk.host, file).is_dir(), "{file}");
    }
}

#[test]
fn a_session_given_more_to_do_than_the_review_stays() {
    let desk = Desk::new("more");
    desk.host.sessions(&[desk.session("s1")]);
    desk.says(json!({ "recent": marked("mergeable", SHA, "https://github.com/o/r/pull/5#c") }));
    let sent = json!({ "sessionId": "s1", "repo": "o/r", "number": 5, "at": ASKED });
    write(&desk.host, "session-removals.json", &json!({ "sessions": [sent] }));
    desk.host.on_send_input(|_| Ok(InputResult { queued: true, ..got() }));
    let out = desk
        .ask("ask", json!({ "sessionId": "s1", "kind": "merge", "sha": SHA }))
        .unwrap();
    assert_eq!(out, json!({ "queued": true }));
    assert_eq!(desk.kept("session-removals.json", "sessions"), [json!(null); 0]);
}

#[test]
fn an_ask_keeps_whether_to_clean_up_once_it_is_done() {
    let desk = Desk::new("follow");
    desk.host.sessions(&[desk.session("s1")]);
    let url = "https://github.com/o/r/pull/5#c";
    let asks = |kind: &str, cleanup: bool| {
        desk.says(json!({ "recent": marked(if kind == "merge" { "mergeable" } else { "changes" }, SHA, url) }));
        desk.ask(
            "ask",
            json!({ "sessionId": "s1", "kind": kind, "sha": SHA, "cleanup": cleanup }),
        )
        .unwrap();
        desk.kept("cleanups.json", "cleanups")
    };
    let entry = |kind: &str| json!({ "repo": "o/r", "number": 5, "kind": kind, "sha": SHA, "at": ASKED });
    assert_eq!(asks("merge", true), [entry("merge")]);
    // An ask without it takes the place of the one before too.
    assert_eq!(asks("sendBack", false), [json!(null); 0]);
    assert_eq!(asks("sendBack", true), [entry("sendBack")]);

    // What did not go is not followed.
    desk.host.on_send_input(|_| Err(PluginError::user("だめ")));
    write(&desk.host, "cleanups.json", &json!({ "cleanups": [] }));
    let ask = json!({ "sessionId": "s1", "kind": "sendBack", "sha": SHA, "cleanup": true });
    assert_eq!(user(desk.ask("ask", ask)), "だめ");
    assert_eq!(desk.kept("cleanups.json", "cleanups"), [json!(null); 0]);
}

#[test]
fn a_worktree_not_made_for_the_review_is_cleaned_up_only_after_a_merge_and_the_checkout_never() {
    let desk = Desk::new("names");
    desk.temp.git("app", &["worktree", "remove", &desk.worktree()]);
    desk.temp.git(
        "app",
        &["worktree", "add", "-q", "-b", "feat/5", &desk.temp.path("mine")],
    );
    let url = "https://github.com/o/r/pull/5#c";
    let asks = |kind: &str, cwd: String| {
        desk.host.sessions(&[Session {
            cwd,
            ..desk.session("s1")
        }]);
        desk.says(json!({ "recent": marked(if kind == "merge" { "mergeable" } else { "changes" }, SHA, url) }));
        desk.ask(
            "ask",
            json!({ "sessionId": "s1", "kind": kind, "sha": SHA, "cleanup": true }),
        )
        .unwrap();
        desk.kept("cleanups.json", "cleanups").len()
    };
    let mine = desk.temp.path("mine");
    assert_eq!(asks("merge", mine.clone()), 1);
    assert_eq!(asks("sendBack", mine), 0);
    desk.temp.git("app", &["worktree", "remove", &desk.temp.path("mine")]);
    desk.temp.git("app", &["checkout", "-q", "feat/5"]);
    assert_eq!(asks("merge", desk.temp.path("app")), 0);
}

#[test]
fn how_a_merge_is_asked_goes_by_the_settings() {
    let host = FakeHost::new();
    let now = || host.run_until(ask("mergeOptions", json!({}))).unwrap();
    assert_eq!(now(), json!({ "method": "merge", "deleteBranch": true }));
    host.settings(json!({ "mergeMethod": "squash", "deleteBranch": false }));
    assert_eq!(now(), json!({ "method": "squash", "deleteBranch": false }));
    host.settings(json!({ "mergeMethod": "octopus" }));
    assert_eq!(now(), json!({ "method": "merge", "deleteBranch": true }));
}
