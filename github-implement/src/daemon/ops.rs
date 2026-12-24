// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The operations, by the name the screen calls them with (`{ op, … }`) through the method `read` or `write`: one that
//! changes GitHub or what is kept is of `write`, whose calls Gasho's operation log has.

mod card;
mod items;
mod news;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::images;
use gasho_plugin::gh::{number_or_text_arg, repo_arg};
use serde_json::{Value, json};

use crate::core::{self, ItemRead, ask_fresh, failed, is_fresh};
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
    if called != Kind::Read && is_read(op) {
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
        _ => Err(PluginError::user(
            "github-implement の daemon の部分に、この操作がありません。working server の github-implement を新しくしてください。",
        )),
    }
}

fn is_read(op: &str) -> bool {
    matches!(
        op,
        "items" | "item" | "fresh" | "status" | "news" | "seen" | "merged" | "card" | "images"
    )
}

/// One issue or pull request with its conversation: { repo, kind, number, fresh? } → GitHubItemDetail.
async fn item(p: &Value) -> Answer {
    let repo = repo_arg(&p["repo"])?;
    let kind = ItemKind::arg(&p["kind"])?;
    let number = number_or_text_arg(&p["number"])?;
    let read = ItemRead {
        repo,
        number,
        fresh: is_fresh(p),
    };
    let item = core::read_detail(read, kind).await;
    Ok(item
        .map_err(failed(&format!("read {} #{number}", kind.as_str())))?
        .into())
}

/// The screen's reload button: { repo } → { ok: true }. What the screen reads next of the repository's worktree items and
/// of their parts (their conversation, checks, files, …) is read with gh from now, not what gasho-daemon kept from
/// before. It changes only what is kept in memory: a read.
fn fresh(p: &Value) -> Answer {
    ask_fresh(repo_arg(&p["repo"])?);
    Ok(json!({ "ok": true }))
}
