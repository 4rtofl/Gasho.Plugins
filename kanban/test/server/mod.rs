// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A working server with repositories, as git and gh tell of them, for the tests of the daemon part.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fs;

use gasho_plugin::daemon::process::Output;
use gasho_plugin::daemon::sessions::Session;
use gasho_plugin::daemon::{Call, DaemonPlugin, github};
use gasho_plugin::testing::{FakeHost, RunCall};
use gasho_plugin::{ExecError, PluginError};
use gasho_plugin_kanban::Kanban;
use gasho_plugin_kanban::card::{Card, Cards};
use serde_json::{Value, json};

#[path = "../zone/mod.rs"]
pub mod zone;

/// 2026-12-24T03:04:05Z
pub const NOW: u64 = 1_798_081_445_000;

/// A repository: its primary checkout is /r/<name>, and it is o/<name> on GitHub.
#[derive(Clone, Default)]
pub struct Repo {
    pub name: &'static str,
    /// Its worktrees besides the primary checkout: path, commit, branch (none: detached).
    pub trees: Vec<(&'static str, &'static str, Option<&'static str>)>,
    pub open: Vec<Value>,
    pub closed: Vec<Value>,
    /// What GitHub says of a review worktree's pull request, by "pr<number>".
    pub reviews: Value,
    pub plugin: Option<&'static str>,
}

pub fn repo(name: &'static str) -> Repo {
    Repo {
        name,
        ..Repo::default()
    }
}

fn out(text: impl Into<String>) -> Result<Output, ExecError> {
    Ok(Output {
        stdout: text.into(),
        stderr: String::new(),
    })
}

fn git(repos: &BTreeMap<String, Repo>, ran: &RunCall) -> Result<Output, ExecError> {
    if let Some(times) = zone::times_of(ran, &zone::TOKYO) {
        return times;
    }
    let dir = ran.args[1].clone();
    let Some(repo) = repos.get(&dir) else {
        return Err(ExecError::exited(128, "", "fatal: not a git repository"));
    };
    match ran.args[2..].iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["rev-parse", "--git-common-dir"] => out(format!("{dir}/.git\n")),
        ["rev-parse", "--absolute-git-dir"] => out(format!("{dir}/.git\n")),
        ["worktree", ..] => {
            let mut listed = format!("worktree {dir}\nHEAD m0\nbranch refs/heads/main\n");
            for (path, head, branch) in &repo.trees {
                let at = branch.map_or("detached".into(), |b| format!("branch refs/heads/{b}"));
                listed += &format!("\nworktree {path}\nHEAD {head}\n{at}\n");
            }
            out(listed)
        }
        ["remote", ..] | ["config", ..] => out(format!("https://github.com/o/{}.git\n", repo.name)),
        ["branch", ..] => out("(no branch)\n"),
        _ => panic!("no answer for git {:?}", ran.args),
    }
}

fn gh(repos: &BTreeMap<String, Repo>, args: &[String]) -> String {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let named = |name: &str| repos.values().find(|r| r.name == name).unwrap();
    match args[..] {
        ["api", "rate_limit"] => json!({}).to_string(),
        ["api", "graphql", .., name] if name.starts_with("name=") || name.starts_with("n=") => {
            let repo = named(name.split_once('=').unwrap().1);
            let mut answer = json!({ "nameWithOwner": format!("o/{}", repo.name) });
            for (key, pr) in repo.reviews.as_object().into_iter().flatten() {
                answer[key] = pr.clone();
            }
            json!({ "data": { "repository": answer } }).to_string()
        }
        ["pr", "list", "--repo", repo, .., "--state", state, _, _, _, _] => {
            let repo = named(repo.trim_start_matches("o/"));
            json!(if state == "open" { &repo.open } else { &repo.closed }).to_string()
        }
        _ => panic!("no answer for gh {args:?}"),
    }
}

/// An open pull request of mine from `branch`.
pub fn pr(number: u64, branch: &str, title: &str) -> Value {
    json!({ "number": number, "title": title, "url": format!("https://github.com/o/r/pull/{number}"), "headRefName": branch })
}

pub fn save(host: &FakeHost, name: &str, text: &str) {
    let file = format!("{}/plugins/{name}", host.data_dir());
    fs::create_dir_all(file.rsplit_once('/').unwrap().0).unwrap();
    fs::write(file, text).unwrap();
}

/// The host of a working server that watches `repos`, read once, with `files` in the board plugins' folder.
pub fn server(repos: &[Repo], files: &[(&str, &str)]) -> FakeHost {
    let host = FakeHost::new();
    let by_path: BTreeMap<String, Repo> = repos.iter().map(|r| (format!("/r/{}", r.name), r.clone())).collect();
    let paths: Vec<&str> = by_path.keys().map(String::as_str).collect();
    host.now(NOW).folders(&paths);
    for (name, text) in files {
        save(&host, name, text);
    }
    let plugins: serde_json::Map<String, Value> = repos
        .iter()
        .filter_map(|r| Some((format!("/r/{}", r.name), r.plugin?.into())))
        .collect();
    let watched =
        json!({ "paths": repos.iter().map(|r| format!("/r/{}", r.name)).collect::<Vec<_>>(), "plugins": plugins });
    fs::create_dir_all(host.data_dir()).unwrap();
    fs::write(format!("{}/watched.json", host.data_dir()), watched.to_string()).unwrap();
    let (of_git, of_gh) = (by_path.clone(), by_path);
    host.on_run(move |ran| match ran.command.as_str() {
        "git" => git(&of_git, ran),
        // The kanban asks ps for the working server's time zone and its environment.
        "ps" => out("  1 init\n"),
        other => panic!("ran {other}"),
    });
    host.on_github(move |asked| {
        Ok(github::Output {
            stdout: gh(&of_gh, &asked.args),
            stderr: String::new(),
        })
    });
    Kanban::init().unwrap();
    host.run_tasks();
    cards(&host);
    host.run_tasks();
    host
}

pub fn call(host: &FakeHost, method: &str, params: Value) -> Result<Value, String> {
    let gave = host.run_until(Kanban::call(method.into(), params.to_string(), Call::default()));
    told(method, gave)
}

pub fn told(method: &str, gave: Result<String, PluginError>) -> Result<Value, String> {
    match gave {
        Ok(text) => Ok(serde_json::from_str(&text).unwrap()),
        Err(PluginError::User(m)) => Err(m),
        Err(PluginError::Internal(m)) => panic!("{method}: {m}"),
    }
}

pub fn cards(host: &FakeHost) -> Cards {
    serde_json::from_value(call(host, "cards", json!({})).unwrap()).unwrap()
}

pub fn card<'a>(cards: &'a Cards, label: &str) -> &'a Card {
    let found = cards.cards.iter().find(|c| c.state.label == label);
    found.unwrap_or_else(|| panic!("no card {label}: {:?}", labels(cards)))
}

pub fn labels(cards: &Cards) -> Vec<&str> {
    cards.cards.iter().map(|c| c.state.label.as_str()).collect()
}

pub fn session(id: &str, cwd: &str, status: &str) -> Session {
    Session {
        id: id.into(),
        cwd: cwd.into(),
        status: status.into(),
        ..Session::default()
    }
}

/// One that Gasho started, used last at `at`.
pub fn managed(id: &str, cwd: &str, status: &str, at: u64) -> Session {
    Session {
        managed: true,
        last_activity_at: Some(at),
        ..session(id, cwd, status)
    }
}
