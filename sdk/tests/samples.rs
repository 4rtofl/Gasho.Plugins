// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The check of a daemon part in Rust against the samples recorded from the one in TypeScript (gasho_plugin::samples).
// The samples are those of the daemon part made for these tests (scripts/test/fixtures/notes) and three of git's list. Notes
// is the same part in Rust, with one mistake at a time (BUG): each must be told, and where it is.
#![cfg(feature = "daemon")]

use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};

use gasho_plugin::daemon::{Call, DaemonPlugin, github, host, process};
use gasho_plugin::samples::{Sample, Samples};
use gasho_plugin::testing::RunCall;
use gasho_plugin::view::NoViews;
use gasho_plugin::{ExecError, PluginError, random_uuid, spawn, time};
use serde_json::{Value, json};

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn notes() -> Samples {
    Samples::read(repository().join("scripts/test/fixtures/notes/test/samples"))
}

fn git() -> Samples {
    Samples::read(repository().join("sdk/tests/fixtures/git-list"))
}

const NONE: u8 = 0;
const OTHER_ORDER: u8 = 1;
const WRONG_ANSWER: u8 = 2;
const WRONG_ERROR: u8 = 3;
const INTERNAL_ERROR: u8 = 4;
const WRONG_OPTION: u8 = 5;
const WRONG_ARGUMENT: u8 = 6;
const NO_COMMAND: u8 = 7;
const TWICE: u8 = 8;
const WRONG_FILE: u8 = 9;
const NO_FILE: u8 = 10;
const LEFT_FILE: u8 = 11;
const PANICS: u8 = 12;
const NULL_FOR_NONE: u8 = 13;
const REAL_TIME: u8 = 14;
const FLOATS: u8 = 15;
const EXTRA_COMMAND: u8 = 16;

thread_local! {
    static CALLS: Cell<u32> = const { Cell::new(0) };
}

/// scripts/test/fixtures/notes/src/daemon/index.ts, with the mistake `BUG`.
struct Notes<const BUG: u8>;

fn internal(e: impl std::fmt::Display) -> PluginError {
    PluginError::internal(e.to_string())
}

fn file() -> String {
    format!("{}/notes.json", host::data_dir())
}

fn read() -> Result<Vec<Value>, PluginError> {
    let text = fs::read_to_string(file()).unwrap_or_else(|_| r#"{"notes":[]}"#.into());
    let v: Value = serde_json::from_str(&text).map_err(internal)?;
    Ok(v["notes"].as_array().cloned().unwrap_or_default())
}

// Not as JSON.stringify writes it: the files are compared by what they hold.
fn write(notes: &[Value]) -> Result<(), PluginError> {
    fs::write(file(), json!({ "notes": notes }).to_string()).map_err(internal)
}

impl<const BUG: u8> Notes<BUG> {
    async fn head(dir: &str) -> String {
        let args = match BUG {
            WRONG_ARGUMENT => ["-C", dir, "rev-parse", "main"],
            _ => ["-C", dir, "rev-parse", "HEAD"],
        };
        let options = process::RunOptions {
            cwd: Some(host::data_dir()),
            env: vec![("LC_ALL".into(), "C".into()), ("GIT_OPTIONAL_LOCKS".into(), "0".into())],
            timeout_ms: Some(if BUG == WRONG_OPTION { 30_000 } else { 15_000 }),
            max_output: Some(1024),
            stdin: None,
        };
        match process::run("git", args, options).await {
            Ok(o) => o.stdout.trim().to_owned(),
            Err(e) if e.killed => "slow".into(),
            Err(_) => "none".into(),
        }
    }

    async fn user() -> Result<Value, PluginError> {
        let options = github::ReadOptions {
            max_age_seconds: Some(600),
            repo: Some("o/app".into()),
            max_output: Some(2048),
            timeout_ms: None,
        };
        let out = github::read(["api", "user"], options).await.map_err(internal)?;
        Ok(serde_json::from_str::<Value>(&out.stdout).map_err(internal)?["login"].clone())
    }

    async fn list(call: Call) -> Result<Value, PluginError> {
        let Some(session) = call.session else {
            return Err(match BUG {
                WRONG_ERROR => PluginError::user("このセッションはありません。"),
                INTERNAL_ERROR => PluginError::internal("このセッションは見つかりません。"),
                _ => PluginError::user("このセッションは見つかりません。"),
            });
        };
        let began = time::now();
        let (head, user) = if BUG == OTHER_ORDER {
            let user = Self::user().await?;
            (Self::head(&session.cwd).await, user)
        } else {
            let head = Self::head(&session.cwd).await;
            (head, Self::user().await?)
        };
        if BUG == TWICE {
            Self::user().await?;
        }
        if BUG == EXTRA_COMMAND
            && let Ok(o) = process::run("git", ["rev-parse", "--git-dir"], process::RunOptions::default()).await
        {
            assert_eq!(o.stdout, ".git\n");
        }
        let left = 20_000_u64.saturating_sub(time::now() - began);
        let mut answer = json!({
            "file": file(),
            "head": head,
            "user": user,
            "calls": CALLS.replace(CALLS.get() + 1) + 1,
        });
        if left >= 1_000 && BUG != NO_COMMAND {
            let options = github::ReadOptions {
                timeout_ms: Some(left as u32),
                ..Default::default()
            };
            let out = github::read(["api", "rate_limit"], options).await.map_err(internal)?;
            let limit: f64 = out.stdout.trim().parse().map_err(internal)?;
            answer["limit"] = if BUG == FLOATS {
                json!(limit)
            } else {
                json!(limit as u64)
            };
        }
        answer["notes"] = json!(read()?);
        match host::settings().get("greeting") {
            Some(g) => answer["greeting"] = g.clone(),
            None if BUG == NULL_FOR_NONE => answer["greeting"] = Value::Null,
            None => {}
        }
        if BUG == WRONG_ANSWER {
            answer["notes"] = json!([]);
        }
        Ok(answer)
    }

    fn add(params: &Value) -> Result<Value, PluginError> {
        let Some(text) = params["text"].as_str().filter(|t| !t.is_empty()) else {
            return Err(PluginError::user("本文がありません。"));
        };
        let at = if BUG == REAL_TIME { 1 } else { time::now() };
        let note = json!({ "id": random_uuid(), "text": text, "at": at });
        let mut notes = read()?;
        notes.push(note.clone());
        if BUG == WRONG_FILE {
            notes.reverse();
        }
        if BUG != NO_FILE {
            write(&notes)?;
        }
        if BUG == LEFT_FILE {
            fs::write(format!("{}.tmp", file()), "").map_err(internal)?;
        }
        let kept = format!("{}/kept/{}", host::data_dir(), note["id"].as_str().unwrap());
        fs::create_dir_all(kept).map_err(internal)?;
        Ok(note)
    }

    fn remove(params: &Value) -> Result<Value, PluginError> {
        let _ = fs::remove_dir_all(format!("{}/kept/{}", host::data_dir(), params["id"].as_str().unwrap()));
        let left: Vec<Value> = read()?.into_iter().filter(|n| n["id"] != params["id"]).collect();
        if left.is_empty() {
            fs::remove_file(file()).map_err(internal)?;
        } else {
            write(&left)?;
        }
        Ok(Value::Null)
    }

    async fn close() -> Result<Value, PluginError> {
        let options = github::WriteOptions {
            repo: "o/r".into(),
            timeout_ms: Some(9_000),
            max_output: None,
        };
        match github::write(["issue", "close", "7"], options).await {
            Ok(o) => Ok(json!(o.stdout.trim())),
            Err(e) if e.for_person => Err(PluginError::user(e.message)),
            Err(e) => Err(internal(e.message)),
        }
    }
}

impl<const BUG: u8> DaemonPlugin for Notes<BUG> {
    type View = NoViews;

    fn init() -> Result<(), PluginError> {
        fs::create_dir_all(format!("{}/kept", host::data_dir())).map_err(internal)
    }

    async fn call(method: String, params: String, call: Call) -> Result<String, PluginError> {
        let params: Value = serde_json::from_str(&params).map_err(internal)?;
        assert!(BUG != PANICS || method != "add", "a mistake of the Rust");
        let answer = match method.as_str() {
            "list" => Self::list(call).await?,
            "add" => Self::add(&params)?,
            "remove" => Self::remove(&params)?,
            "close" | "sneak" => Self::close().await?,
            "refresh" => {
                spawn(async {
                    process::run("git", ["fetch"], Default::default()).await.unwrap();
                    process::run("git", ["status"], Default::default()).await.unwrap();
                });
                json!("started")
            }
            _ => return Err(internal(method)),
        };
        Ok(answer.to_string())
    }
}

/// What the check says of Notes with the mistake `BUG` against one sample.
fn told<const BUG: u8>(scene: &str) -> Vec<String> {
    Sample::read(repository().join(format!("scripts/test/fixtures/notes/test/samples/{scene}.json")))
        .differences::<Notes<BUG>>()
}

#[test]
fn a_part_that_answers_as_the_typescript_does_passes() {
    notes().check::<Notes<NONE>>();
}

#[test]
fn the_order_of_the_commands_says_nothing_and_neither_does_1_or_1_0() {
    notes().check::<Notes<OTHER_ORDER>>();
    notes().check::<Notes<FLOATS>>();
}

#[test]
fn an_answer_or_an_error_that_differs_is_told_with_its_place() {
    assert_eq!(
        told::<WRONG_ANSWER>("slow"),
        [r#"slow.json, call 1 (list): answer.notes: the sample has 1 items, the Rust 0"#]
    );
    // An item that is not there is not null.
    assert_eq!(
        told::<NULL_FOR_NONE>("slow"),
        ["slow.json, call 1 (list): answer.greeting: not in the sample, the Rust has null"]
    );
    assert_eq!(
        told::<WRONG_ERROR>("failures"),
        [
            r#"failures.json, call 2 (list): error for the person: the sample has "このセッションは見つかりません。", the Rust "このセッションはありません。""#
        ]
    );
    assert_eq!(
        told::<INTERNAL_ERROR>("failures"),
        [
            r#"failures.json, call 2 (list): the sample has the error for the person "このセッションは見つかりません。", the Rust an error for the log "このセッションは見つかりません。""#
        ]
    );
    assert_eq!(
        told::<REAL_TIME>("add-list-remove")[0],
        "add-list-remove.json, call 2 (add): answer.at: the sample has 1798070400000, the Rust 1"
    );
}

#[test]
fn a_command_that_differs_is_told_with_its_option_or_argument() {
    assert_eq!(
        told::<WRONG_OPTION>("slow"),
        ["slow.json, call 1 (list): git -C /w/app rev-parse HEAD: timeoutMs: the sample has 15000, the Rust 30000"]
    );
    let wrong = told::<WRONG_ARGUMENT>("slow");
    assert_eq!(
        wrong[0],
        r#"slow.json, call 1 (list): git -C /w/app rev-parse HEAD: args[3]: the sample has "HEAD", the Rust "main""#
    );
    assert_eq!(
        told::<NO_COMMAND>("add-list-remove")[0],
        "add-list-remove.json, call 1 (list): the Rust did not run gh api rate_limit"
    );
    assert_eq!(
        told::<TWICE>("slow"),
        ["slow.json, call 1 (list): the Rust ran gh api user, which the sample has not (or not as often)"]
    );
}

#[test]
fn a_file_that_differs_is_missing_or_is_left_is_told() {
    let wrong = told::<WRONG_FILE>("add-list-remove");
    assert_eq!(
        wrong[0],
        r#"add-list-remove.json, call 3 (add): file notes.json: notes[0].at: the sample has 1798070400000, the Rust 1798156800000"#
    );
    assert_eq!(
        told::<NO_FILE>("add-list-remove")[0],
        "add-list-remove.json, call 2 (add): file notes.json: the Rust did not write it"
    );
    assert_eq!(
        told::<LEFT_FILE>("add-list-remove")[0],
        "add-list-remove.json, call 2 (add): file notes.json.tmp: the Rust wrote it, the TypeScript did not"
    );
}

#[test]
fn a_part_that_panics_is_told_and_the_other_samples_are_checked_all_the_same() {
    let told = notes().differences::<Notes<PANICS>>();
    assert_eq!(
        told,
        [
            "add-list-remove.json, call 2 (add): the Rust panicked: a mistake of the Rust",
            "failures.json, call 1 (add): the Rust panicked: a mistake of the Rust",
        ]
    );
}

#[test]
fn a_command_the_rust_needs_in_place_of_what_the_typescript_read_itself_can_be_allowed() {
    fn gitdir(call: &RunCall) -> Option<Result<process::Output, ExecError>> {
        (call.args == ["rev-parse", "--git-dir"]).then(|| {
            Ok(process::Output {
                stdout: ".git\n".into(),
                stderr: String::new(),
            })
        })
    }
    notes().allow(gitdir).check::<Notes<EXTRA_COMMAND>>();
    // The answers of the sample are not given to a command it has not.
    assert!(
        told::<EXTRA_COMMAND>("slow")[0].contains("the Rust ran git rev-parse --git-dir, which the sample has not")
    );
}

/// In place of git's daemon part, of three samples recorded from the one it had in TypeScript (tests/fixtures/git-list/):
/// it runs the gh of the sample's call and gives its answer, with another title when `BUG`.
struct Git<const BUG: u8>;

impl<const BUG: u8> DaemonPlugin for Git<BUG> {
    type View = NoViews;

    async fn call(method: String, params: String, call: Call) -> Result<String, PluginError> {
        assert_eq!(method, "list");
        let params: Value = serde_json::from_str(&params).unwrap();
        let n = CALLS.replace(CALLS.get() + 1) as usize;
        let samples = ["list-issues", "list-pulls", "list-refused"].map(|f| {
            let text = fs::read_to_string(repository().join(format!("sdk/tests/fixtures/git-list/{f}.json"))).unwrap();
            serde_json::from_str::<Value>(&text).unwrap()
        });
        // The call of this place in its sample with these params, about a session or none.
        let about_none = |c: &Value| c.get("session") == Some(&Value::Null);
        let c = samples
            .iter()
            .filter_map(|s| s["calls"].get(n))
            .find(|c| c["params"] == params && about_none(c) == call.session.is_none())
            .unwrap();
        for ran in c["commands"].as_array().unwrap() {
            let n = |k: &str| ran[k].as_u64().map(|n| n as u32);
            let options = github::ReadOptions {
                max_age_seconds: n("maxAgeSeconds"),
                timeout_ms: n("timeoutMs"),
                max_output: n("maxBuffer"),
                repo: None,
            };
            let args = ran["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap());
            let _ = github::read(args, options).await;
        }
        if let Some(e) = c["result"]["error"].as_str() {
            return Err(PluginError::user(e));
        }
        let mut answer = c["result"]["answer"].clone();
        if BUG == WRONG_ANSWER && answer["items"][0].is_object() {
            answer["items"][0]["title"] = json!("別の題");
        }
        Ok(answer.to_string())
    }
}

#[test]
fn the_samples_of_git_s_list_are_read_and_a_wrong_title_is_told() {
    git().check::<Git<NONE>>();
    let told = git().differences::<Git<WRONG_ANSWER>>();
    let title = r#"answer.items[0].title: the sample has "ブランチグラフが崩れる", the Rust "別の題""#;
    assert_eq!(
        told,
        [
            format!("list-issues.json, call 1 (list): {title}"),
            format!("list-issues.json, call 2 (list): {title}"),
            r#"list-pulls.json, call 1 (list): answer.items[0].title: the sample has "Use REST", the Rust "別の題""#
                .into(),
        ]
    );
}

#[test]
#[should_panic(expected = "slow.json, call 1 (list): answer.notes: the sample has 1 items, the Rust 0")]
fn check_fails_with_every_difference() {
    notes().check::<Notes<WRONG_ANSWER>>();
}

#[test]
#[should_panic(expected = "holds no sample")]
fn a_folder_without_samples_is_a_mistake() {
    Samples::read(repository().join("sdk/src"));
}
