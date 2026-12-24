// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The daemon part of the Git plugin (daemon.wasm): it reads a session's repository's open issues and pull requests, and
//! one of them, with the working server's gh (`github::read`). The web part names the session and, in a folder of several
//! repositories, the repository inside it; these lead to the folder's GitHub repository as gasho-daemon found it, never
//! to a path the browser made up. `fresh: true` (the reload button) makes gh read again rather than gasho-daemon
//! answering from what it kept.
#![cfg(feature = "daemon")]

mod gh;

use gasho_plugin::daemon::host::{self, LogLevel};
use gasho_plugin::daemon::{Call, DaemonPlugin};
use gasho_plugin::gh::number_arg;
use gasho_plugin::text::js_len;
use gasho_plugin::view::NoViews;
use gasho_plugin::{ExecError, PluginError};
use serde_json::Value;

use crate::gh::{Kind, Repo};

pub struct Git;

impl DaemonPlugin for Git {
    type View = NoViews;

    async fn call(method: String, params: String, call: Call) -> Result<String, PluginError> {
        let p: Value = serde_json::from_str(&params).unwrap_or_default();
        let answer = match method.as_str() {
            // The open issues or pull requests: { kind, repo?, fresh? }.
            "list" => {
                let (kind, repo) = place(&p, &call)?;
                gh::list(&repo, kind, max_age(&p, 30))
                    .await
                    .map_err(|e| failed(&format!("list {} of {}", kind.as_str(), repo.path()), &e))?
            }
            // One issue or pull request with its conversation: { kind, number, repo?, fresh? }.
            "item" => {
                let (kind, repo) = place(&p, &call)?;
                let number = number_arg(&p["number"])?;
                gh::view(&repo, kind, number, max_age(&p, 15))
                    .await
                    .map_err(|e| failed(&format!("read {} #{number} of {}", kind.as_str(), repo.path()), &e))?
            }
            _ => return Err(PluginError::internal(format!("git has no method {method}"))),
        };
        Ok(answer.to_string())
    }
}

gasho_plugin::daemon_plugin!(Git);

/// The list a call is about, and the GitHub repository of the session's folder (or of `repo` inside it).
fn place(p: &Value, call: &Call) -> Result<(Kind, Repo), PluginError> {
    let kind = match p["kind"].as_str() {
        Some("issues") => Kind::Issues,
        Some("pulls") => Kind::Pulls,
        _ => return Err(PluginError::user("一覧の種類（issues か pulls）が正しくありません。")),
    };
    let session = call
        .session
        .as_ref()
        .ok_or_else(|| PluginError::user("このセッションは見つかりません。"))?;
    let inside = match p.get("repo") {
        None => "",
        Some(Value::String(path)) if js_len(path) <= 500 => path,
        Some(_) => return Err(PluginError::user("リポジトリの指定が正しくありません。")),
    };
    let github = if inside.is_empty() {
        session.github.as_ref()
    } else {
        let found = session.repos.iter().find(|r| r.path == inside);
        found
            .ok_or_else(|| PluginError::user("このリポジトリは見つかりません。"))?
            .github
            .as_ref()
    };
    let github = github.ok_or_else(|| {
        PluginError::user("このリポジトリは GitHub にありません（origin が GitHub のリポジトリではありません）。")
    })?;
    Ok((
        kind,
        Repo {
            owner: github.owner.clone(),
            name: github.name.clone(),
        },
    ))
}

/// How old an answer gasho-daemon kept may be: none when read again with the reload button (`fresh`, true as JavaScript
/// takes it).
fn max_age(p: &Value, seconds: u32) -> u32 {
    let fresh = match &p["fresh"] {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    };
    if fresh { 0 } else { seconds }
}

fn failed(what: &str, e: &ExecError) -> PluginError {
    host::log(LogLevel::Error, &format!("gh could not {what}: {}", e.message));
    PluginError::user(gh::words(e))
}
