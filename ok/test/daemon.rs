// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The prediction and the history against what the daemon part in TypeScript (up to 1.3.2) answered, asked Claude Code
//! and wrote (test/samples/), and what a sample, one call after another, does not show.

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use gasho_plugin::daemon::process::Output;
use gasho_plugin::daemon::sessions::Message;
use gasho_plugin::daemon::{Call, DaemonPlugin};
use gasho_plugin::samples::Samples;
use gasho_plugin::testing::{FakeHost, block_on};
use gasho_plugin::view::{NoViews, Session};
use gasho_plugin::{ExecError, PluginError};
use gasho_plugin_ok::{history as kept, predict as prediction};
use serde_json::{Value, json};

/// The methods of that daemon part, which its web part called.
struct Plugin;

impl DaemonPlugin for Plugin {
    type View = NoViews;

    async fn call(method: String, params: String, call: Call) -> Result<String, PluginError> {
        let failed = |e: std::io::Error| PluginError::internal(e.to_string());
        let answer = match method.as_str() {
            "predict" => {
                let params: Value = serde_json::from_str(&params).unwrap();
                let session = call.session.unwrap();
                match prediction::read(session, params["at"].as_f64().unwrap()).await? {
                    Some(asked) => json!({ "prompts": &*asked.prompts().await?, "reply": asked.reply() }),
                    None => json!({ "prompts": [] }),
                }
            }
            "history" => json!({ "count": kept::read().map_err(failed)?.examples.len(), "max": kept::MAX }),
            "clearHistory" => {
                kept::clear().map_err(failed)?;
                json!({ "count": 0, "max": kept::MAX })
            }
            _ => panic!("no method {method}"),
        };
        Ok(answer.to_string())
    }
}

#[test]
fn it_answers_as_the_typescript_did() {
    Samples::read(concat!(env!("CARGO_MANIFEST_DIR"), "/test/samples")).check::<Plugin>();
}

fn session() -> Session {
    Session {
        id: "s1".into(),
        agent: "claude".into(),
        cwd: "/work/app".into(),
        managed: true,
        ..Default::default()
    }
}

async fn call_of(method: &str, params: Value) -> Result<Value, PluginError> {
    let call = Call {
        session: Some(session()),
        ..Default::default()
    };
    let answer = Plugin::call(method.into(), params.to_string(), call).await?;
    Ok(serde_json::from_str(&answer).unwrap())
}

async fn predict(at: u64) -> Result<Value, PluginError> {
    call_of("predict", json!({ "at": at })).await
}

fn said(id: &str, role: &str, text: &str) -> Message {
    Message {
        id: Some(id.into()),
        role: role.into(),
        text: text.into(),
        at: None,
    }
}

fn answer(prompts: &[&str]) -> Output {
    Output {
        stdout: json!({ "result": json!(prompts).to_string() }).to_string(),
        stderr: String::new(),
    }
}

/// A session whose last reply is `reply`, and a Claude Code that answers "はい".
fn host(reply: &'static str) -> FakeHost {
    let host = FakeHost::new();
    fs::create_dir_all(host.data_dir()).unwrap();
    host.on_messages(move |_| {
        Ok(vec![
            said("u1", "user", "直して"),
            said(reply, "assistant", "直しました。"),
        ])
    })
    .on_run(|_| Ok(answer(&["はい"])));
    host
}

fn history(host: &FakeHost) -> PathBuf {
    PathBuf::from(host.data_dir()).join("history.json")
}

fn names(host: &FakeHost) -> Vec<String> {
    let entries = fs::read_dir(host.data_dir()).unwrap();
    let mut names: Vec<_> = entries.map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

#[test]
fn calls_at_once_for_one_reply_share_one_run_and_its_failure_which_is_not_kept() {
    let host = host("r1");
    host.answers_after(Duration::from_secs(5));
    let both = || {
        let (a, b) = (host.start(predict(1)), host.start(predict(2)));
        host.advance(Duration::from_secs(4));
        // A third, later than those: it reads the conversation while Claude Code runs.
        let c = host.start(predict(3));
        host.advance(Duration::from_secs(5));
        assert!(!a.is_done() && !b.is_done() && !c.is_done());
        host.advance(Duration::from_secs(1));
        [a, b, c].map(|call| call.take().unwrap())
    };
    let failed = "次の指示を予測できませんでした（使えません）。";
    host.on_run(|_| Err(ExecError::exited(1, "", "使えません")));
    assert_eq!(both(), [(); 3].map(|()| Err(PluginError::user(failed))));
    assert_eq!(host.runs().len(), 1);
    host.on_run(|_| Ok(answer(&["はい"])));
    assert_eq!(
        both(),
        [(); 3].map(|()| Ok(json!({ "prompts": ["はい"], "reply": "r1" })))
    );
    assert_eq!(host.runs().len(), 2);
}

#[test]
fn the_answers_of_the_last_100_replies_are_kept() {
    let host = FakeHost::new();
    host.on_messages(|c| Ok(vec![said(&c.id, "assistant", "はい。")]))
        .on_run(|_| Ok(answer(&["はい"])))
        .settings(json!({ "learn": false }));
    let ask = |n: usize| {
        let call = Call {
            session: Some(Session {
                id: format!("s{n}"),
                ..session()
            }),
            ..Default::default()
        };
        block_on(Plugin::call("predict".into(), r#"{"at":1}"#.into(), call)).unwrap();
        host.runs().len()
    };
    for n in 0..101 {
        assert_eq!(ask(n), n + 1);
    }
    assert_eq!(ask(1), 101);
    assert_eq!(ask(0), 102, "the oldest went");
}

#[test]
fn a_conversation_that_cannot_be_read_says_why() {
    let host = host("r1");
    let why = PluginError::user("セッションの会話を読めませんでした：x");
    let e = why.clone();
    host.on_messages(move |_| Err(e.clone()));
    assert_eq!(block_on(predict(1)), Err(why));
}

#[test]
fn the_history_is_written_as_1_3_wrote_it() {
    let host = host("r1");
    block_on(predict(1_798_070_400_000)).unwrap();
    host.on_messages(|_| {
        Ok(vec![
            said("r1", "assistant", "直しました。"),
            said("u2", "user", "はい"),
            said("r2", "assistant", "しました。\n"),
        ])
    });
    block_on(predict(1_798_070_400_500)).unwrap();
    assert_eq!(
        fs::read_to_string(history(&host)).unwrap(),
        concat!(
            r#"{"examples":[{"cwd":"/work/app","at":1798070400000,"reply":"直しました。","prompts":["はい"],"sent":"はい","picked":1}],"#,
            r#""pending":{"s1":{"cwd":"/work/app","at":1798070400500,"reply":"しました。\n","prompts":["はい"]}}}"#
        )
    );
    assert_eq!(names(&host), ["history.json"]);
}

#[test]
fn a_history_that_is_not_json_is_set_aside_before_another_is_written() {
    let host = host("r1");
    host.now(1_000);
    fs::write(history(&host), r#"{"examples":[{"cwd""#).unwrap();
    assert_eq!(block_on(predict(1)).unwrap()["prompts"], json!(["はい"]));
    assert_eq!(names(&host), ["history.json", "history.json.broken-1000"]);
    let aside = history(&host).with_extension("json.broken-1000");
    assert_eq!(fs::read_to_string(aside).unwrap(), r#"{"examples":[{"cwd""#);
    let count = block_on(call_of("history", Value::Null));
    assert_eq!(count, Ok(json!({ "count": 0, "max": 1000 })));
}

#[test]
fn a_history_that_cannot_be_read_is_left_and_the_prediction_goes_on_without_it() {
    let host = host("r1");
    // A folder in its place: reading it fails, as a file of another user does.
    fs::create_dir(history(&host)).unwrap();
    assert_eq!(block_on(predict(1)), Ok(json!({ "prompts": ["はい"], "reply": "r1" })));
    assert_eq!(names(&host), ["history.json"]);
    assert!(history(&host).is_dir());
    assert_eq!(host.logs().len(), 2);
    let refused = block_on(call_of("history", Value::Null));
    assert!(matches!(refused, Err(PluginError::Internal(_))), "{refused:?}");
}

#[test]
fn claude_code_runs_90_seconds_at_most_in_the_plugins_folder_without_colours() {
    let host = host("r1");
    block_on(predict(1)).unwrap();
    let run = host.runs().remove(0);
    assert_eq!((run.command.as_str(), run.args[0].as_str()), ("claude", "-p"));
    assert_eq!(run.options.cwd, Some(host.data_dir()));
    assert_eq!(run.options.timeout_ms, Some(90_000));
    assert_eq!(run.options.max_output, Some(1024 * 1024));
    assert_eq!(run.options.env, [("NO_COLOR".to_owned(), "1".to_owned())]);
}
