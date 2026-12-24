// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The review worktrees to remove once what was asked of their Agent is done (../cleanup.ts): "マージしてもらう" or
//! "差し戻す", asked with "終わったら片付ける".

use gasho_plugin::PluginError;
use gasho_plugin::text::js_head;
use gasho_plugin::{js, part_static};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::daemon::gh::Pr;
use crate::daemon::git::{PrWorktree, same_repo};
use crate::daemon::kept::{self, Claims, Entry, given};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Merge,
    SendBack,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Cleanup {
    /// OWNER/REPO, as GitHub named it when it was asked.
    pub repo: String,
    pub number: u32,
    pub kind: Kind,
    /// The head whose verdict it was asked of (the mark's sha).
    #[serde(default, deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    pub sha: Option<String>,
    /// When it was asked (ms since the epoch).
    pub at: u64,
    /// Why it could not be removed: not tried again.
    #[serde(default, deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

impl Entry for Cleanup {
    const FILE: &'static str = "cleanups.json";
    const LIST: &'static str = "cleanups";

    fn is_of(&self, other: &Self) -> bool {
        self.number == other.number && same_repo(&self.repo, &other.repo)
    }
}

/// The clocks of the working server and of GitHub may differ by this much.
pub const CLOCK_SLACK_MS: i64 = 60_000;

/// Whether what happened on GitHub `at` (ISO 8601) came after `since` (ms since the epoch, this machine's clock).
pub fn came_after(at: Option<&str>, since: u64) -> bool {
    at.and_then(js::time)
        .is_some_and(|at| at >= since as i64 - CLOCK_SLACK_MS)
}

impl Cleanup {
    /// Whether a pull request's worktree may be removed once what was asked is done. After a merge, any worktree of the
    /// pull request may, whatever its name; after a send-back the work goes on, so only one made for the review. Never
    /// the primary checkout.
    pub fn may_remove(&self, worktree: &PrWorktree, primary: &str) -> bool {
        worktree.path != primary && (self.kind == Kind::Merge || worktree.review)
    }

    /// Whether what was asked is done: it was merged, or I requested changes on it after it was asked.
    pub fn is_done(&self, pr: &Pr) -> bool {
        match self.kind {
            Kind::Merge => pr.state == "merged",
            Kind::SendBack => came_after(pr.changes_requested_at.as_deref(), self.at),
        }
    }
}

part_static! {
    static CLAIMS: Claims = Claims::default();
}

fn key(repo: &str, number: u32) -> String {
    format!("{}#{number}", repo.to_lowercase())
}

fn sha_arg(v: &Value) -> Result<String, PluginError> {
    let sha = v
        .as_str()
        .filter(|s| (7..=40).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit()));
    sha.map(str::to_ascii_lowercase)
        .ok_or_else(|| PluginError::user("判定の commit の指定が正しくありません。"))
}

/// The review worktree of `repo`#`number` once what was asked of its Agent is done, by `action`:
///
/// - "follow" { kind, sha }: remove it once `kind` ("merge" or "sendBack") is done, asked of the verdict on `sha` (the
///   head its mark names, by which the page tells the ask is of the verdict it shows); asked again, it starts over
/// - "forget": not to be removed (it was, or the person no longer wants it)
/// - "claim": a page is about to remove it ({ claimed }: false when another page is at it, or it failed before)
/// - "fail" { problem }: it could not be removed, and why, on its row; it is not tried again
pub fn act(repo: &str, number: u32, p: &Value) -> Result<Value, PluginError> {
    let is_it = |e: &Cleanup| e.number == number && same_repo(&e.repo, repo);
    let drop_claim = || CLAIMS.with(|c| c.drop(&key(repo, number)));
    match p["action"].as_str() {
        Some("follow") => {
            let kind = Kind::deserialize(&p["kind"]);
            let entry = Cleanup {
                repo: repo.into(),
                number,
                kind: kind.map_err(|_| PluginError::user("頼んだことの指定が正しくありません。"))?,
                sha: p.get("sha").map(sha_arg).transpose()?,
                at: gasho_plugin::time::now(),
                problem: None,
                rest: Map::new(),
            };
            drop_claim();
            kept::keep(entry)?;
        }
        Some("forget") => {
            drop_claim();
            kept::forget(is_it)?;
        }
        Some("claim") => {
            let waits = all()
                .iter()
                .any(|e| is_it(e) && e.problem.as_deref().unwrap_or_default().is_empty());
            let claimed = waits && CLAIMS.with(|c| c.take(&key(repo, number)));
            return Ok(json!({ "claimed": claimed }));
        }
        Some("fail") => {
            let problem = p["problem"].as_str().map(js::trim).filter(|p| !p.is_empty());
            let problem = js_head(problem.unwrap_or("片付けられませんでした。"), 500);
            drop_claim();
            kept::change(|all| {
                let entry = all.iter_mut().find(|e| is_it(e));
                entry.map(|e| e.problem = Some(problem)).is_some()
            })?;
        }
        _ => return Err(PluginError::user("片付けの指定が正しくありません。")),
    }
    Ok(json!({ "ok": true }))
}

/// Whether "マージしてもらう" asked for the worktree to be cleaned up.
pub fn after_merge(repo: &str, number: u32) -> bool {
    let asked = |e: &Cleanup| e.number == number && same_repo(&e.repo, repo) && e.kind == Kind::Merge;
    all().iter().any(asked)
}

pub fn all() -> Vec<Cleanup> {
    kept::entries_or_none()
}

/// Forgets those `gone` says have no review worktree any more (removed by hand, say).
pub fn prune(gone: impl FnMut(&Cleanup) -> bool) -> Result<(), PluginError> {
    kept::forget(gone).map(drop)
}
