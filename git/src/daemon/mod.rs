// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The daemon part of the Git plugin (daemon.wasm): it reads a session's repository's open issues and pull requests, and
//! one of them, with the working server's gh (`github::read`), and draws them in the panels beside the session. What an app or the hub part asks for names the session and, in a folder of several repositories, the
//! repository inside it; these lead to the folder's GitHub repository as gasho-daemon found it, never to a path made up
//! elsewhere. `fresh` (the reload button) makes gh read again rather than gasho-daemon answering from what it kept.

mod answer;
mod gh;
mod item;
mod list;

use gasho_plugin::daemon::host::{self, LogLevel};
use gasho_plugin::daemon::{Call, DaemonPlugin, sessions};
use gasho_plugin::gh::number_arg;
use gasho_plugin::text::js_len;
use gasho_plugin::tree::{NodeRef, Tree, UiEvent};
use gasho_plugin::view::{Context, Screen, Session, View, ViewContext};
use gasho_plugin::{ExecError, PluginError};
use serde_json::Value;

use self::gh::Repo;
use self::item::ItemPanel;
use self::list::ListPanel;
use crate::place::Kind;

pub struct Git;

impl DaemonPlugin for Git {
    type View = Panel;

    async fn call(method: String, params: String, call: Call) -> Result<String, PluginError> {
        let p: Value = serde_json::from_str(&params).unwrap_or_default();
        let answer = match method.as_str() {
            // The open issues or pull requests: { kind, repo?, fresh? }, and session? from the hub part.
            "list" => {
                let (kind, repo) = place(&p, &call)?;
                answer::list(&repo, kind, &read_list(&repo, kind, is_true(&p["fresh"])).await?)
            }
            // One issue or pull request with its conversation: { kind, number, repo?, fresh? }.
            "item" => {
                let (kind, repo) = place(&p, &call)?;
                let number = number_arg(&p["number"])?;
                answer::detail(&read_item(&repo, kind, number, is_true(&p["fresh"])).await?)
            }
            _ => return Err(PluginError::internal(format!("git has no method {method}"))),
        };
        Ok(answer.to_string())
    }
}

/// A panel beside a session: the list of its kind, or one of it. It goes from one to the other as its params do, and reads
/// the one that shows.
pub struct Panel {
    context: Context,
    list: ListPanel,
    item: ItemPanel,
}

impl View for Panel {
    fn new(instance: String, context: Context) -> Self {
        Self {
            list: ListPanel::new(&instance, context.clone()),
            item: ItemPanel::new(instance, context.clone()),
            context,
        }
    }

    fn update(&self, _before: &ViewContext) {
        self.list.update();
        self.item.update();
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        if is_item(&self.context.get()) {
            self.item.render(t)
        } else {
            self.list.render(t)
        }
    }

    async fn handle(&self, event: UiEvent, screen: Screen) -> Result<(), PluginError> {
        if is_item(&self.context.get()) {
            self.item.handle(&event);
        } else {
            self.list.handle(&event, &screen);
        }
        Ok(())
    }
}

/// Whether the panel shows one issue or pull request, not the list.
fn is_item(context: &ViewContext) -> bool {
    context.id == "item" || context.param("number").is_some()
}

/// Which list it is of: the panel's own, or the param `kind` of the links that people kept.
fn kind_of(context: &ViewContext) -> Kind {
    let named = || Kind::of(&context.param("kind")?);
    Kind::of(&context.id).or_else(named).unwrap_or(Kind::Issues)
}

/// The list a call is about, and the GitHub repository of the session's folder (or of `repo` inside it).
fn place(p: &Value, call: &Call) -> Result<(Kind, Repo), PluginError> {
    let kind = p["kind"].as_str().and_then(Kind::of);
    let kind = kind.ok_or_else(|| PluginError::user("一覧の種類（issues か pulls）が正しくありません。"))?;
    // A call of the hub part belongs to no session: it names one.
    let named = || sessions::get(p["session"].as_str().filter(|_| call.caller == "hub")?);
    let session = call.session.clone().or_else(named);
    let session = session.ok_or_else(|| PluginError::user("このセッションは見つかりません。"))?;
    let inside = match p.get("repo") {
        None => "",
        Some(Value::String(path)) if js_len(path) <= 500 => path,
        Some(_) => return Err(PluginError::user("リポジトリの指定が正しくありません。")),
    };
    Ok((kind, repo_in(&session, inside)?))
}

/// The GitHub repository of the session's folder, or of the repository at `inside` in it.
fn repo_in(session: &Session, inside: &str) -> Result<Repo, PluginError> {
    let github = if inside.is_empty() {
        session.github.as_ref()
    } else {
        let found = session.repos.iter().find(|r| r.path == inside);
        found
            .ok_or_else(|| PluginError::user("このリポジトリは見つかりません。"))?
            .github
            .as_ref()
    };
    github.map(Repo::from).ok_or_else(|| {
        PluginError::user("このリポジトリは GitHub にありません（origin が GitHub のリポジトリではありません）。")
    })
}

/// As JavaScript takes it.
fn is_true(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `fresh`: not what gasho-daemon kept of gh's answers.
async fn read_list(repo: &Repo, kind: Kind, fresh: bool) -> Result<gh::List, PluginError> {
    let list = gh::list(repo, kind, if fresh { 0 } else { 30 }).await;
    list.map_err(|e| failed(&format!("list {} of {}", kind.as_str(), repo.path()), &e))
}

async fn read_item(repo: &Repo, kind: Kind, number: u32, fresh: bool) -> Result<gh::Detail, PluginError> {
    let item = gh::view(repo, kind, number, if fresh { 0 } else { 15 }).await;
    item.map_err(|e| failed(&format!("read {} #{number} of {}", kind.as_str(), repo.path()), &e))
}

fn failed(what: &str, e: &ExecError) -> PluginError {
    host::log(LogLevel::Error, &format!("gh could not {what}: {}", e.message));
    PluginError::user(gh::words(e))
}
