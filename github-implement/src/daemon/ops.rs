// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The operations, by the name the screen calls them with (`{ op, … }`) through the method `read` or `write`: one that
//! changes GitHub or what is kept is of `write`, whose calls Gasho's operation log has.

mod card;
mod comments;
mod events;
mod files;
mod items;
mod links;
mod lists;
mod lock;
mod log;
mod mergeable;
mod news;
mod projects;
mod stack;
mod sub_issues;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::images;
use gasho_plugin::gh::repo_arg;
use serde_json::{Value, json};

use crate::core::{self, ItemRead, ask_fresh, failed};
use crate::gh::Kind as ItemKind;

/// What an operation gives.
type Answer = Result<Value, PluginError>;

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
    Ok(json!({ "ok": true }))
}
