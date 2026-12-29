// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The daemon part of the GitHub plugin (daemon.wasm): it reads a session's repository's Actions, Projects and Packages
//! with the working server's gh, through gasho-daemon (`github::read`), and draws them in the panels beside the session
//! (view/). Everything only reads. A panel names the session and, in a folder of several repositories, the repository
//! inside it; these lead to the folder's GitHub repository as gasho-daemon found it, whose owner/name is checked before
//! it goes to gh as --repo.
//!
//! No panel calls a method: they are for the web part of the versions before 2.3.0, which a browser runs until its page
//! is loaded again.
#![cfg(feature = "daemon")]

mod actions;
mod data;
mod gh;
mod log;
mod packages;
mod projects;
mod view;

use gasho_plugin::daemon::host::{self, LogLevel};
use gasho_plugin::daemon::{Call, DaemonPlugin};
use gasho_plugin::gh::{all_text, branch_arg, id_arg, repo_of};
use gasho_plugin::text::js_len;
use gasho_plugin::view::GithubRepo;
use gasho_plugin::{ExecError, PluginError};
use serde_json::{Map, Value, json};

pub struct GitHub;

impl DaemonPlugin for GitHub {
    type View = view::Panel;

    async fn call(method: String, params: String, call: Call) -> Result<String, PluginError> {
        let p: Value = serde_json::from_str(&params).unwrap_or_default();
        let repo = || Repo::of(&p, &call);
        let answer = match method.as_str() {
            "runs" => runs(&repo()?, &p).await?,
            "run" => run(&repo()?, &p).await?,
            "projects" => projects(&repo()?, &p).await?,
            "project" => project(&repo()?, &p).await?,
            "packages" => packages(&repo()?, &p).await?,
            "package" => package(&repo()?, &p).await?,
            _ => return Err(PluginError::internal(format!("github has no method {method}"))),
        };
        Ok(Value::from(answer).to_string())
    }
}

gasho_plugin::daemon_plugin!(GitHub);

type Answer = Result<Map<String, Value>, PluginError>;

/// The runs of the repository, newest first: { workflow?, branch?, fresh? } → Runs.
async fn runs(repo: &Repo, p: &Value) -> Answer {
    let workflow = optional_id(p, "workflow", "ワークフローの指定")?;
    let branch = branch_arg(&p["branch"])?;
    let read = actions::list_runs(&repo.path, workflow, branch, max_age(p, 10)).await;
    Ok(repo.with(read.map_err(|e| failed(&format!("the runs of {}", repo.path), &e))?))
}

/// One run with its jobs and steps, at its latest attempt or at `attempt`: { id, attempt?, fresh? } → RunDetail.
async fn run(repo: &Repo, p: &Value) -> Answer {
    let id = id_arg(&p["id"], "実行の番号")?;
    let attempt = optional_id(p, "attempt", "実行の回")?;
    let read = actions::view_run(&repo.path, id, attempt, max_age(p, 10)).await;
    read.map_err(|e| {
        if !all_text(&e).contains("failed to get run: HTTP 404") {
            return failed(&format!("run {id} of {}", repo.path), &e);
        }
        PluginError::user(match attempt {
            Some(attempt) => format!("この実行（ID {id}）の {attempt} 回目は見つかりません。"),
            None => format!("この実行（ID {id}）は見つかりません。"),
        })
    })
}

/// The projects linked to the repository and its owner's others: { fresh? } → Projects.
async fn projects(repo: &Repo, p: &Value) -> Answer {
    let read = projects::list_projects(&repo.path, max_age(p, 60)).await;
    Ok(repo.with(read.map_err(|e| failed(&format!("the projects of {}", repo.path), &e))?))
}

/// One project of the repository's owner as a board: { number, fresh? } → Board.
async fn project(repo: &Repo, p: &Value) -> Answer {
    let number = id_arg(&p["number"], "Project の番号")?;
    let missing = || PluginError::user(format!("{} の Project #{number} は見つかりません。", repo.owner));
    let board = projects::read_board(&repo.path, number, max_age(p, 30))
        .await
        .map_err(|e| {
            if all_text(&e).contains("Could not resolve to a ProjectV2") {
                missing()
            } else {
                failed(&format!("project {number} of {}", repo.owner), &e)
            }
        })?;
    Ok(repo.with(board.ok_or_else(missing)?))
}

/// The packages of the repository: { fresh? } → Packages.
async fn packages(repo: &Repo, p: &Value) -> Answer {
    let read = packages::list_packages(&repo.path, max_age(p, 60)).await;
    Ok(repo.with(read.map_err(|e| failed(&format!("the packages of {}", repo.path), &e))?))
}

/// One package of the repository with its versions: { type, name, fresh? } → PackageDetail.
async fn package(repo: &Repo, p: &Value) -> Answer {
    let (Some(kind), Some(name)) = (packages::type_arg(&p["type"]), packages::name_arg(&p["name"])) else {
        return Err(PluginError::user("パッケージの指定が正しくありません。"));
    };
    let not_there = || PluginError::user(format!("このリポジトリのパッケージ {name} は見つかりません。"));
    match packages::read_package(&repo.path, kind, name, max_age(p, 60)).await {
        Ok(read) => Ok(repo.with(read.ok_or_else(not_there)?)),
        Err(e) => {
            if let Some(missing) = gh::missing(&all_text(&e)) {
                let url = format!("{}/packages", repo.url());
                return Ok(repo.with(gh::map([
                    (
                        "package",
                        Some(json!({ "type": kind, "name": name, "visibility": "", "url": url })),
                    ),
                    ("versions", Some(json!([]))),
                    ("truncated", Some(false.into())),
                    ("missing", Some(missing)),
                ])));
            }
            if all_text(&e).contains("Package not found") {
                return Err(not_there());
            }
            Err(failed(&format!("package {kind}/{name} of {}", repo.path), &e))
        }
    }
}

/// The GitHub repository a call or a panel is about.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Repo {
    owner: String,
    name: String,
    /// owner/name, checked.
    path: String,
}

impl Repo {
    /// That of the session's folder (or of `repo` inside it).
    fn of(p: &Value, call: &Call) -> Result<Self, PluginError> {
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
        Self::on_github(github)
    }

    fn on_github(github: Option<&GithubRepo>) -> Result<Self, PluginError> {
        let github = github.ok_or_else(|| {
            PluginError::user("このリポジトリは GitHub にありません（origin が GitHub のリポジトリではありません）。")
        })?;
        Ok(Self {
            owner: github.owner.clone(),
            name: github.name.clone(),
            path: repo_of(&github.owner, &github.name)?,
        })
    }

    fn url(&self) -> String {
        format!("https://github.com/{}", self.path)
    }

    /// `answer` with the repository it is of.
    fn with(&self, mut answer: Map<String, Value>) -> Map<String, Value> {
        answer.insert(
            "repo".into(),
            json!({ "owner": self.owner, "name": self.name, "url": self.url() }),
        );
        answer
    }
}

/// An id that may be left out, or be "".
fn optional_id(p: &Value, key: &str, what: &str) -> Result<Option<u64>, PluginError> {
    match p.get(key) {
        None => Ok(None),
        Some(v) if v == "" => Ok(None),
        Some(v) => id_arg(v, what).map(Some),
    }
}

/// How old an answer gasho-daemon kept may be: none for "read again now" from the reload button (`fresh`, true as
/// JavaScript takes it).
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
    host::log(LogLevel::Error, &format!("gh could not read {what}: {}", e.message));
    PluginError::user(gh::words(e))
}
