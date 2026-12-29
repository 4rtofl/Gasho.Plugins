// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The operations, by the name the screen calls them with (`{ op, … }`) through the method `read` or `write`: one that
//! changes GitHub or what is kept is of `write`, whose calls Gasho's operation log has.

mod auto_remove;
mod card;
mod change;
mod comment;
mod comments;
mod edit;
mod events;
mod files;
mod items;
mod link;
mod links;
mod lists;
mod lock;
mod log;
mod merge;
mod mergeable;
mod news;
mod project;
mod projects;
mod rerun;
mod stack;
mod sub_issues;

use gasho_plugin::daemon::images;
use gasho_plugin::gh::repo_arg;
use gasho_plugin::{ExecError, PluginError};
use serde_json::{Value, json};

use crate::core::{self, ItemRead, ask_fresh, failed};
use crate::gh::{self, Kind as ItemKind};

/// What an operation gives.
type Answer = Result<Value, PluginError>;

/// What one that changes something gives when it did.
fn done() -> Answer {
    Ok(json!({ "ok": true }))
}

/// The same, of the command of gh that did it; `what` it was to do is for the log.
fn changed(what: &str, ran: Result<String, ExecError>) -> Answer {
    ran.map_err(failed(what))?;
    done()
}

/// What gh printed once it did what it was asked, as JSON. That it is not is no failure of gh.
fn parsed(json: &str) -> Result<Value, PluginError> {
    gh::parse(json).map_err(|e| PluginError::internal(e.message))
}

/// What a call gives under `key`, null too.
fn given<'a>(p: &'a Value, key: &str) -> Option<&'a Value> {
    p.get(key)
}

/// true or false; `wrong` is the message for anything else.
fn yes_arg(v: &Value, wrong: &str) -> Result<bool, PluginError> {
    v.as_bool().ok_or_else(|| PluginError::user(wrong))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Read,
    Write,
}

/// Runs the operation that `p` names, when it is of the kind of the method it was called through: a write never runs
/// outside the operation log.
pub async fn run(called: Kind, p: &Value) -> Answer {
    let op = p["op"].as_str().unwrap_or_default();
    if called != Kind::Read && READS.contains(&op) {
        return Err(PluginError::user(format!("操作「{op}」は read で呼んでください。")));
    }
    if called != Kind::Write && WRITES.contains(&op) {
        return Err(PluginError::user(format!("操作「{op}」は write で呼んでください。")));
    }
    match op {
        "items" => items::items(p).await,
        "item" => item(p).await,
        "fresh" => fresh(p),
        "status" => items::status(),
        "news" => news::news(p).await,
        "seen" => news::seen(p),
        "merged" => items::merged(p).await,
        "card" => card::card(p).await,
        "images" => images::copies(&p["urls"]).await,
        "comments" => comments::comments(p).await,
        "events" => events::events(p).await,
        "links" => links::links(p).await,
        "mergeable" => mergeable::mergeable(p).await,
        "stack" => stack::stack(p).await,
        "sub-issues" => sub_issues::sub_issues(p).await,
        "projects" => projects::projects(p).await,
        "files" => files::files(p).await,
        "log" => log::log(p).await,
        "locked" => lock::locked(p).await,
        "branches" => lists::branches(p).await,
        "assignable" => lists::assignable(p).await,
        "labels" => lists::labels(p).await,
        "milestones" => lists::milestones(p).await,
        "meta" => lists::meta(p).await,
        "transfer-targets" => lists::transfer_targets(p).await,
        "auto-remove" => auto_remove::auto_remove(p),
        "base" => change::base(p).await,
        "comment" => comment::comment(p).await,
        "comment-delete" => comment::delete(p).await,
        "comment-edit" => comment::edit(p).await,
        "create-label" => change::create_label(p).await,
        "edit" => edit::edit(p).await,
        "link-issue" => link::link_issue(p).await,
        "lock" => change::lock(p).await,
        "merge" => merge::merge(p).await,
        "milestone" => change::milestone(p).await,
        "pin" => change::pin(p).await,
        "project" => project::project(p).await,
        "reaction" => comment::reaction(p).await,
        "ready" => change::ready(p).await,
        "rerun" => rerun::rerun(p).await,
        "revert" => merge::revert(p).await,
        "reviewers" => change::reviewers(p).await,
        "state" => change::state(p).await,
        "sub-issue" => link::sub_issue(p).await,
        "transfer" => change::transfer(p).await,
        "update-branch" => change::update_branch(p).await,
        _ => Err(PluginError::user(
            "github-implement の daemon の部分に、この操作がありません。working server の github-implement を新しくしてください。",
        )),
    }
}

/// The operations of `read`.
const READS: [&str; 25] = [
    "assignable",
    "branches",
    "card",
    "comments",
    "events",
    "files",
    "fresh",
    "images",
    "item",
    "items",
    "labels",
    "links",
    "locked",
    "log",
    "merged",
    "mergeable",
    "meta",
    "milestones",
    "news",
    "projects",
    "seen",
    "stack",
    "status",
    "sub-issues",
    "transfer-targets",
];

/// The operations of `write`.
const WRITES: [&str; 22] = [
    "auto-remove",
    "base",
    "comment",
    "comment-delete",
    "comment-edit",
    "create-label",
    "edit",
    "link-issue",
    "lock",
    "merge",
    "milestone",
    "pin",
    "project",
    "reaction",
    "ready",
    "rerun",
    "revert",
    "reviewers",
    "state",
    "sub-issue",
    "transfer",
    "update-branch",
];

/// One issue or pull request with its conversation: { repo, kind, number, fresh? } → GitHubItemDetail.
async fn item(p: &Value) -> Answer {
    repo_arg(&p["repo"])?;
    let kind = ItemKind::arg(&p["kind"])?;
    let read = ItemRead::of(p)?;
    let item = core::read_detail(read, kind).await;
    let what = format!("read {} #{}", kind.as_str(), read.number);
    Ok(item.map_err(failed(&what))?.into())
}

/// The screen's reload button: { repo } → { ok: true }. What the screen reads next of the repository's worktree items and
/// of their parts (their conversation, checks, files, …) is read with gh from now, not what gasho-daemon kept from
/// before. It changes only what is kept in memory: a read.
fn fresh(p: &Value) -> Answer {
    ask_fresh(repo_arg(&p["repo"])?);
    done()
}
