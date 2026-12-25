// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the reads of the GitHub plugin share about gh, over `gasho_plugin::gh`. gasho-daemon runs gh for every plugin,
//! with the login of whoever runs it, and answers a read from what it kept when the same arguments were read recently.

use std::future::poll_fn;
use std::task::Poll;

use gasho_plugin::ExecError;
use gasho_plugin::daemon::github::{self, ReadOptions};
use gasho_plugin::gh::{self, Failure, Tell};
use gasho_plugin::text::from_json;
use serde_json::{Map, Value, json};

/// Reads GitHub: what gh wrote to stdout. A failure is told one turn later, so that every read of a `try_join` has
/// started when the first of them fails.
pub async fn read(args: Vec<String>, options: ReadOptions) -> Result<String, ExecError> {
    let read = github::read(args, options).await;
    if read.is_err() {
        let mut waited = false;
        poll_fn(|cx| {
            if std::mem::replace(&mut waited, true) {
                return Poll::Ready(());
            }
            cx.waker().wake_by_ref();
            Poll::Pending
        })
        .await;
    }
    read.map(|out| out.stdout)
}

/// Arguments of gh, of texts of any kind.
#[macro_export]
macro_rules! args {
    ($($arg:expr),* $(,)?) => { vec![$(::std::string::ToString::to_string(&$arg)),*] };
}

/// What `gh` printed, as JSON; null for what is none.
pub fn read_json(text: &str) -> Value {
    from_json(text).unwrap_or_default()
}

/// The object of what is there of `fields`.
pub fn map<const N: usize>(fields: [(&str, Option<Value>); N]) -> Map<String, Value> {
    fields
        .into_iter()
        .filter_map(|(key, v)| Some((key.to_owned(), v?)))
        .collect()
}

/// Text that is not "", as JSON.
pub fn filled(v: &Value) -> Option<Value> {
    gh::filled(v).map(Into::into)
}

/// The same, or "".
pub fn or_empty(v: &Value) -> Option<Value> {
    Some(gh::filled(v).unwrap_or_default().into())
}

/// A number that is not 0, as JSON.
pub fn nonzero(v: &Value) -> Option<Value> {
    gh::num(v).filter(|n| *n != 0.0).map(gh::json_num)
}

/// The failure of a read whose answer is not what was asked for.
pub fn odd(message: String) -> ExecError {
    ExecError {
        message,
        ..ExecError::exited(0, "", "")
    }
}

/// The scope that `text` (of a failed read, or of an answer's errors) says gh's login lacks, and the command that adds
/// it.
pub fn missing(text: &str) -> Option<Value> {
    gh::missing_scope(text).map(|scope| json!({ "scope": scope, "command": gh::scope_command(scope) }))
}

/// Why a `gh` call failed, for the person looking at the panel.
pub fn words(e: &ExecError) -> String {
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
        failure => failure.message("GitHub から読み込めませんでした"),
    }
}
