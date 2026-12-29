// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The review worktrees to remove once what was asked of their Agent is done: "マージしてもらう" or "差し戻す", asked with
//! "終わったら片付ける". A merge that did not happen (a conflict whose resolution changed the content, failing checks…) is
//! never done, and its worktree stays. tidy.rs removes them.

use gasho_plugin::PluginError;
use gasho_plugin::js;
use gasho_plugin::text::js_head;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::daemon::gh::Pr;
use crate::daemon::git::{PrWorktree, same_repo};
use crate::daemon::kept::{self, Entry, given};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Merge,
    SendBack,
}

impl Kind {
    /// Whether a pull request's worktree may be removed once this is done. After a merge, any worktree of the pull
    /// request may, whatever its name; after a send-back the work goes on, so only one made for the review. Never the
    /// primary checkout.
    pub fn may_remove(self, worktree: &PrWorktree, primary: &str) -> bool {
        worktree.path != primary && (self == Self::Merge || worktree.review)
    }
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
    pub fn is_of_pr(&self, repo: &str, number: u32) -> bool {
        self.number == number && same_repo(&self.repo, repo)
    }

    /// It is still to be removed: it was not tried in vain.
    pub fn waits(&self) -> bool {
        self.problem.as_deref().unwrap_or_default().is_empty()
    }

    pub fn may_remove(&self, worktree: &PrWorktree, primary: &str) -> bool {
        self.kind.may_remove(worktree, primary)
    }

    /// Whether what was asked is done: it was merged, or I requested changes on it after it was asked.
    pub fn is_done(&self, pr: &Pr) -> bool {
        match self.kind {
            Kind::Merge => pr.state == "merged",
            Kind::SendBack => came_after(pr.changes_requested_at.as_deref(), self.at),
        }
    }
}

/// The worktree of `repo`#`number` is removed once `kind` is done, asked of the verdict on `sha` (the head its mark names,
/// by which the page tells the ask is of the verdict it shows); asked again, it starts over.
pub fn follow(repo: &str, number: u32, kind: Kind, sha: &str) -> Result<(), PluginError> {
    kept::keep(Cleanup {
        repo: repo.into(),
        number,
        kind,
        sha: Some(sha.into()),
        at: gasho_plugin::time::now(),
        problem: None,
        rest: Map::new(),
    })
}

/// It is not to be removed: it was, or the person no longer wants it.
pub fn forget(repo: &str, number: u32) -> Result<(), PluginError> {
    prune(|e| e.is_of_pr(repo, number))
}

/// It could not be removed, and why, on its row; it is not tried again.
pub fn fail(repo: &str, number: u32, problem: &str) -> Result<(), PluginError> {
    let changed = kept::change(|all: &mut Vec<Cleanup>| {
        let entry = all.iter_mut().find(|e| e.is_of_pr(repo, number));
        entry.map(|e| e.problem = Some(js_head(problem, 500))).is_some()
    });
    changed.map(drop)
}

/// Whether "マージしてもらう" asked for the worktree to be cleaned up.
pub fn after_merge(repo: &str, number: u32) -> bool {
    all().iter().any(|e| e.is_of_pr(repo, number) && e.kind == Kind::Merge)
}

pub fn all() -> Vec<Cleanup> {
    kept::entries_or_none()
}

/// Forgets those `gone` says have no review worktree any more (removed by hand, say).
pub fn prune(gone: impl FnMut(&Cleanup) -> bool) -> Result<(), PluginError> {
    kept::forget(gone).map(drop)
}
