// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the operations share: how old an answer may be, by the settings as they are now, and the reads of a worktree's
//! items and of one item, which the background reads use too. A read of one item uses what gasho-daemon kept as long as
//! the item's version (what the read of its worktree's items says of it) is the same, up to [`KEEP_MAX_SECONDS`].

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::future::poll_fn;
use std::pin::pin;

use gasho_plugin::daemon::github::{self, ReadOptions, WriteOptions};
use gasho_plugin::daemon::host::{self, LogLevel};
use gasho_plugin::gh::{list, not_a_pull, num, number_or_text_arg, repo_arg, too_large, unknown_json_field};
use gasho_plugin::time::now;
use gasho_plugin::{ExecError, PluginError};
use serde_json::{Map, Value};

use crate::args;
use crate::detail::{self, GH_COMMITS};
use crate::gh::{self, Items, Kind, WRITE_UNKNOWN, own_words};

/// The worktrees read in the background: those Gasho showed in the last day.
pub const SHOWN_WITHIN_MS: u64 = 24 * 60 * 60_000;
/// Those of them read every round: the ones shown in the last hour.
pub const RECENT_MS: u64 = 60 * 60_000;
const DEFAULT_REFRESH_SECONDS: f64 = 60.0;
/// gasho-daemon keeps a read for 600 seconds at most.
pub const KEEP_MAX_SECONDS: f64 = 600.0;
/// How long a number that GitHub did not have is left out of the query: gh fails on it, which is not kept.
const MISSING_FOR_MS: u64 = 10 * 60_000;
/// The most that gh may print of one item, of its conversation's first page and of a job's log.
pub const LARGE_OUTPUT: u32 = 32 * 1024 * 1024;

/// What the last read of a worktree's items said of one of its issues and pull requests.
#[derive(Clone)]
struct Version {
    /// Another one when the value changed.
    id: u64,
    value: String,
    /// When this value was first read: what gasho-daemon kept from before it may not have what changed it.
    since: u64,
    /// When it was last read (at the earliest, of an answer allowed to be old; ms), and the branch of the worktree it was
    /// read with, to read it again.
    at: f64,
    branch: Option<String>,
}

#[derive(Default)]
struct State {
    /// When a repository was last asked to be read again ([`ask_fresh`]), by owner/name in lower case.
    asked: BTreeMap<String, u64>,
    /// Until when a number that GitHub did not have is not asked for, by owner/name#number.
    missing: BTreeMap<String, u64>,
    /// By [`version_key`].
    versions: BTreeMap<String, Version>,
    last_id: u64,
    /// The fields of `gh issue view` and of `gh pr view --json` that gh said it does not know: never asked for again.
    unknown: [Vec<String>; 2],
}

gasho_plugin::part_static! {
    static STATE: RefCell<State> = RefCell::default();
}

fn state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

fn version_key(repo: &str, number: impl std::fmt::Display) -> String {
    format!("{}#{number}", repo.to_lowercase())
}

pub fn log(what: &str, e: &ExecError) {
    host::log(LogLevel::Error, &format!("{what}: {}", e.message));
}

/// The interval of the background reads, in seconds: 0 turns them off.
pub fn refresh_seconds() -> f64 {
    let set = host::settings().get("refreshSeconds").and_then(num);
    set.filter(|s| *s >= 0.0).unwrap_or(DEFAULT_REFRESH_SECONDS)
}

/// How old a kept answer may be: about the refresh interval, so that the background reads and the screen's share gh.
pub fn keep_seconds() -> f64 {
    match refresh_seconds() {
        0.0 => 30.0,
        s => (s - 5.0).clamp(5.0, KEEP_MAX_SECONDS),
    }
}

/// Whether the screen asks for a read of now.
pub fn is_fresh(params: &Value) -> bool {
    params["fresh"] == true
}

/// How old a read may be for a call: none when the screen asks for a fresh one.
pub fn max_age(params: &Value) -> f64 {
    if is_fresh(params) { 0.0 } else { keep_seconds() }
}

/// The options of a read of `repo` that may be `seconds` old: whole ones, as gasho-daemon rounded them for the daemon
/// part in TypeScript.
pub fn aged(repo: &str, seconds: f64) -> ReadOptions {
    ReadOptions {
        repo: Some(repo.into()),
        max_age_seconds: Some(seconds.round() as u32),
        ..ReadOptions::default()
    }
}

/// The options of a read that may print up to [`LARGE_OUTPUT`].
pub fn large() -> ReadOptions {
    ReadOptions {
        max_output: Some(LARGE_OUTPUT),
        ..ReadOptions::default()
    }
}

/// What gh reads of a repository, which may be `seconds` old, as JSON.
pub async fn read_json(args: Vec<String>, options: ReadOptions) -> Result<Value, ExecError> {
    gh::parse(&github::read(args, options).await?.stdout)
}

gasho_plugin::part_static! {
    /// What the change that runs now does, in the words of the operations log ([`noted`]).
    static NOTE: RefCell<Option<String>> = RefCell::default();
}

/// Runs `change`, whose writes the operations log then says as `summary` ("#17 の担当から octocat を外す"), not as gh's
/// command: for what the person did in a view. (A `write` method is in the log with the words it was called with.)
pub async fn noted<T>(summary: &str, change: impl Future<Output = T>) -> T {
    let mut change = pin!(change);
    // Another change may run while this one waits: its words are there only while it goes on.
    poll_fn(|cx| {
        let before = NOTE.with(|n| n.replace(Some(summary.to_owned())));
        let polled = change.as_mut().poll(cx);
        NOTE.with(|n| n.replace(before));
        polled
    })
    .await
}

/// What gh prints when it changes something of `repo`. gasho-daemon keeps no answer of the repository from before. A gh
/// stopped for its time may have made the change: the error says so ([`WRITE_UNKNOWN`]), and the log has gh's own.
pub async fn write(repo: &str, args: Vec<String>) -> Result<String, ExecError> {
    let options = WriteOptions::repo(repo);
    let done = match NOTE.with(|n| n.borrow().clone()) {
        Some(summary) => github::write_noted(&summary, args, options).await,
        None => github::write(args, options).await,
    };
    match done {
        Err(e) if e.killed && !too_large(&e) => {
            log("gh was stopped before it ended a change", &e);
            Err(own_words(WRITE_UNKNOWN))
        }
        done => Ok(done?.stdout),
    }
}

/// From now on, the reads of the repository's worktree items and of their parts use only what gh reads from now.
pub fn ask_fresh(repo: &str) {
    state(|s| s.asked.insert(repo.to_lowercase(), now()));
}

/// `seconds`, or less: nothing read before the repository was last asked to be read again.
fn since_asked(repo: &str, seconds: f64) -> f64 {
    let at = state(|s| s.asked.get(&repo.to_lowercase()).copied());
    at.map_or(seconds, |at| seconds.min(seconds_since(at as f64)).max(0.0))
}

fn seconds_since(ms: f64) -> f64 {
    (now() as f64 - ms) / 1000.0
}

/// A failure of gh as the message for the screen, with a line in the log unless the plugin itself refused.
pub fn failed(what: &str) -> impl Fn(ExecError) -> PluginError {
    move |e| {
        if !e.for_person {
            log(&format!("gh could not {what}"), &e);
        }
        PluginError::user(gh::words(&e))
    }
}

/// The output of a GraphQL read, also when a part of it is something GitHub does not have (a number, a branch): gh fails
/// then, with the rest of the answer on stdout. A repository this login cannot read (no access, renamed, deleted) is
/// NOT_FOUND too, but nothing in it was read: that stays a failure.
pub fn allowing_not_found(answer: Result<github::Output, ExecError>) -> Result<Value, ExecError> {
    let e = match answer {
        Ok(out) => return gh::parse(&out.stdout),
        Err(e) => e,
    };
    if e.stdout.contains("\"NOT_FOUND\"")
        && let Ok(answer) = gh::parse(&e.stdout)
        && answer["data"]["repository"].is_object()
    {
        return Ok(answer);
    }
    Err(e)
}

/// The issues and pull requests of a worktree. `head`: its HEAD commit, without which no merged pull request is the
/// worktree's.
pub async fn read_items(
    repo: &str,
    branch: Option<&str>,
    max_age_seconds: f64,
    head: Option<&str>,
) -> Result<Items, ExecError> {
    let at = now();
    let named = branch.and_then(gh::branch_number).filter(|n| {
        let until = state(|s| s.missing.get(&format!("{repo}#{n}")).copied());
        until.unwrap_or(0) <= at
    });
    let allowed = since_asked(repo, max_age_seconds);
    let read = github::read(gh::items_args(repo, branch, named), aged(repo, allowed)).await;
    let answer = allowing_not_found(read)?;
    let items = Items::parse(&answer, named, at, head);
    if let Some(n) = named
        && items.named.is_none()
    {
        state(|s| s.missing.insert(format!("{repo}#{n}"), at + MISSING_FOR_MS));
    }
    keep_versions(repo, branch, &answer, allowed);
    Ok(items)
}

/// Keeps the versions of `answer`, which was allowed to be `allowed` seconds old.
fn keep_versions(repo: &str, branch: Option<&str>, answer: &Value, allowed: f64) {
    let answered = now();
    // An answer allowed to be older than the screen's (the operation "merged") may be of that long ago: opening an item
    // then reads its version again, unless the version was read since.
    let old = allowed > keep_seconds();
    let at = answered as f64 - if old { allowed * 1000.0 } else { 0.0 };
    state(|s| {
        for (n, value) in gh::versions(answer) {
            let key = version_key(repo, n);
            let branch = branch.map(Into::into);
            match s.versions.get_mut(&key) {
                Some(was) if old && was.at > at => {}
                Some(was) if was.value == value => (was.at, was.branch) = (at, branch),
                _ => {
                    s.last_id += 1;
                    let version = Version {
                        id: s.last_id,
                        value,
                        since: answered,
                        at,
                        branch,
                    };
                    s.versions.insert(key, version);
                }
            }
        }
    });
}

/// The item's version, read again with its worktree's items when it was read more than [`keep_seconds`] ago: the tabs
/// read the same, so gh runs only when gasho-daemon's answer is that old too.
async fn version_of(repo: &str, number: u32) -> Option<Version> {
    let key = version_key(repo, number);
    let kept = || state(|s| s.versions.get(&key).cloned());
    let v = kept()?;
    if seconds_since(v.at) > keep_seconds()
        && let Err(e) = read_items(repo, v.branch.as_deref(), keep_seconds(), None).await
    {
        log(&format!("could not read the version of {repo}#{number}"), &e);
    }
    kept()
}

/// The reads of one issue or pull request (its body, comments, files, …). While its version is the same, they use what
/// gasho-daemon kept since the version was first read, up to [`KEEP_MAX_SECONDS`]: changes GitHub does not show in it
/// (reactions, project values) show within that. Without a version of now (it is in no worktree's tabs), [`keep_seconds`]
/// as other reads; nothing kept when the screen asks for a fresh one or from before its reload button was last pressed
/// ([`ask_fresh`]).
#[derive(Clone, Copy)]
pub struct ItemRead<'a> {
    pub repo: &'a str,
    pub number: u32,
    pub fresh: bool,
}

impl ItemRead<'_> {
    /// Of a call: { repo, number, fresh? }.
    pub fn of(p: &Value) -> Result<ItemRead<'_>, PluginError> {
        Ok(ItemRead {
            repo: repo_arg(&p["repo"])?,
            number: number_or_text_arg(&p["number"])?,
            fresh: is_fresh(p),
        })
    }

    /// The answer of gh, as JSON.
    pub async fn json(&self, args: Vec<String>) -> Result<Value, ExecError> {
        gh::parse(&self.read(args, ReadOptions::default()).await?.stdout)
    }

    /// What gh prints. An age that `options` give applies as it is.
    pub async fn read(&self, args: Vec<String>, options: ReadOptions) -> Result<github::Output, ExecError> {
        let Self { repo, number, fresh } = *self;
        let v = version_of(repo, number).await;
        let known = v.as_ref().filter(|v| seconds_since(v.at) <= keep_seconds());
        let seconds = match known {
            _ if fresh => 0.0,
            Some(v) => seconds_since(v.since as f64).min(KEEP_MAX_SECONDS),
            None => keep_seconds(),
        };
        let aged = aged(repo, since_asked(repo, seconds));
        let options = ReadOptions {
            repo: aged.repo,
            max_age_seconds: options.max_age_seconds.or(aged.max_age_seconds),
            ..options
        };
        let out = github::read(args, options).await?;
        // A version read while gh ran may be of a change gh read GitHub before: what was kept up to now is too old for it.
        state(|s| {
            let after = s.versions.get_mut(&version_key(repo, number));
            if let Some(after) = after.filter(|after| v.is_none_or(|v| v.id != after.id)) {
                after.since = now();
            }
        });
        Ok(out)
    }
}

/// One issue or pull request, as the kind it is: a link or a number typed by hand may name an issue as a pull request or
/// the other way round, and the screen shows it as the kind the answer says.
pub async fn read_detail(item: ItemRead<'_>, kind: Kind) -> Result<Map<String, Value>, ExecError> {
    let ItemRead { repo, number, .. } = item;
    let mut read = match read_as(item, kind).await {
        Err(e) if kind == Kind::Pulls && not_a_pull(&e) => read_as(item, Kind::Issues).await?,
        read => read?,
    };
    // gh issue view answers a pull request's number with the pull request, without the fields of one.
    if read
        .as_ref()
        .is_some_and(|i| i["kind"] == "issues" && i["url"].as_str().is_some_and(detail::is_pull_url))
    {
        read = read_as(item, Kind::Pulls).await?;
    }
    let mut read = read.ok_or_else(gh::no_item)?;
    if read.get("commits").is_some_and(|c| list(c).len() == GH_COMMITS) {
        match item.json(detail::commits_count_args(repo, number)).await {
            Ok(answer) => {
                if let Some(total) = detail::commits_count(&answer) {
                    read.insert("commitsTotal".into(), total);
                }
            }
            // The commits gh gave still show.
            Err(e) => log(&format!("could not count the commits of {repo}#{number}"), &e),
        }
    }
    Ok(read)
}

/// The item, read as `kind`; None when gh's answer is not one.
async fn read_as(item: ItemRead<'_>, kind: Kind) -> Result<Option<Map<String, Value>>, ExecError> {
    loop {
        let fields = state(|s| detail::fields(kind, &s.unknown[kind as usize]));
        let args = args![
            kind.cmd(),
            "view",
            item.number,
            "--repo",
            item.repo,
            "--json",
            fields.join(",")
        ];
        let e = match item.read(args, large()).await {
            Ok(out) => return Ok(detail::parse(&gh::parse(&out.stdout)?, kind)),
            Err(e) => e,
        };
        // Asked for: a read that ran at the same time may have left it out already, and gh would not say it again.
        let field = unknown_json_field(&e).filter(|f| fields.contains(&f.as_str()) && detail::is_droppable(kind, f));
        let Some(field) = field else { return Err(e) };
        // Items are then shown without what the field shows (why an issue was closed, that it is pinned, …).
        state(|s| {
            let unknown = &mut s.unknown[kind as usize];
            if !unknown.contains(&field) {
                host::log(
                    LogLevel::Warn,
                    &format!(
                        "gh does not know the field {field} of gh {} view --json: read without it",
                        kind.cmd()
                    ),
                );
                unknown.push(field);
            }
        });
    }
}
