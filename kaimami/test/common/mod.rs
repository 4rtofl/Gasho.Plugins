// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A fake gasho-daemon whose copies of sessions answer in time: a question that ends in a number is answered after that
//! many seconds, "<the session>: <the question>", and one that does not is answered at once.
#![allow(dead_code)]

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gasho_plugin::PluginError;
use gasho_plugin::daemon::{Call, DaemonPlugin, host};
use gasho_plugin::testing::{FakeHost, Started};
use gasho_plugin::time::sleep;
use gasho_plugin::view::Session;
use gasho_plugin_kaimami::Kaimami;
use serde_json::{Value, json};

pub const STOPPED: &str = "覗くのを止めました。";

pub fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

/// The time of this machine, which the files have too.
pub fn real_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64
}

/// The person's question of a prompt; "" when it has none.
pub fn question_of(prompt: &str) -> &str {
    let after = prompt.split_once("利用者の質問: ").map_or("", |(_, q)| q);
    after.rsplit_once('\n').map_or("", |(q, _)| q)
}

pub fn new_host() -> FakeHost {
    let host = FakeHost::new();
    host.now(real_now()).on_ask_copy(|call| {
        let question = question_of(&call.prompt).to_owned();
        let answer = format!("{}: {question}", call.id);
        let after = question.rsplit(' ').next().and_then(|n| n.parse().ok()).unwrap_or(0);
        Ok(Box::pin(async move {
            sleep(secs(after)).await;
            Ok(answer)
        }))
    });
    host
}

pub async fn call_of(
    agent: &'static str,
    id: String,
    method: &'static str,
    params: Value,
) -> Result<Value, PluginError> {
    let call = Call {
        session: Some(Session {
            id,
            agent: agent.into(),
            cwd: "/work/app".into(),
            ..Session::default()
        }),
        ..Call::default()
    };
    let out = Kaimami::call(method.into(), params.to_string(), call).await?;
    Ok(serde_json::from_str(&out).expect("JSON"))
}

pub async fn call(id: &str, method: &'static str, params: Value) -> Result<Value, PluginError> {
    call_of("claude", id.to_owned(), method, params).await
}

/// Starts a peek of the session `id`.
pub fn peek(host: &FakeHost, id: &str, waiter: &str, question: &str) -> Started<Result<Value, PluginError>> {
    let (id, params) = (id.to_owned(), json!({ "waiter": waiter, "question": question }));
    start(host, async move { call(&id, "peek", params).await })
}

/// Starts a call, with what it starts beside it.
pub fn start<T: 'static>(host: &FakeHost, call: impl Future<Output = T> + 'static) -> Started<T> {
    let started = host.start(call);
    // The fake host polls a task that a started future spawned from its next turn on.
    host.run_tasks();
    started
}

/// What a peek that is over gave: its answer, or its error.
pub fn said(peek: &Started<Result<Value, PluginError>>) -> String {
    match peek.take().expect("the peek is over") {
        Ok(v) => v["answer"].as_str().expect("an answer").to_owned(),
        Err(PluginError::User(e)) => e,
        Err(PluginError::Internal(e)) => format!("internal: {e}"),
    }
}

pub fn cancel(host: &FakeHost, waiter: &str) {
    let out = host.run_until(call("s1", "cancel", json!({ "waiter": waiter })));
    assert_eq!(out, Ok(Value::Null));
}

/// The waiters of the peeks that wait for their turn.
pub fn waiting(host: &FakeHost) -> Value {
    host.run_until(call("s1", "waiting", json!({}))).unwrap()["waiters"].take()
}

/// The questions asked so far, in order.
pub fn asked(host: &FakeHost) -> Vec<String> {
    let copies = host.copies();
    copies.iter().map(|c| question_of(&c.call.prompt).to_owned()).collect()
}

pub fn data(path: &str) -> PathBuf {
    PathBuf::from(host::data_dir()).join(path)
}

/// The names in a folder of the data-dir; none when it is not there.
pub fn listed(dir: &str) -> Vec<String> {
    let entries = std::fs::read_dir(data(dir)).into_iter().flatten();
    let mut names: Vec<String> = entries.map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

/// Says that a file or a folder was last written `age` before now.
pub fn written_ago(path: &str, age: Duration) {
    let file = std::fs::File::open(data(path)).unwrap();
    file.set_modified(SystemTime::now() - age).unwrap();
}
