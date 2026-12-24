// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the daemon part reads of a repository and sends to the web part (src/types.ts, plugins/types.ts), and which of
//! its cards can be in "Blocked" (src/cards.ts makes the cards themselves, in the web part).

use std::collections::HashMap;

use gasho_plugin::gh;
use gasho_plugin::js;
use gasho_plugin::text::{js_head, js_len};
use serde::Serialize;
use serde_json::Value;

/// The longest note a Blocked card takes.
pub const BLOCKED_NOTE_MAX: usize = 200;
/// Repositories one working server can watch.
pub const MAX_REPOS: usize = 30;

/// A repository that can be watched, by its primary checkout.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RepoOption {
    pub path: String,
    /// OWNER/REPO; none when its origin is not on GitHub (it cannot be watched).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub github: Option<String>,
}

/// The repositories that can be watched, as git told them.
#[derive(Clone, Debug, Default)]
pub struct RepoList {
    pub repos: Vec<RepoOption>,
    /// The folders that git failed to tell of, and why: their repositories are not among `repos`.
    pub failed: Vec<(String, String)>,
}

impl RepoList {
    /// The repository whose primary checkout is `path`; none, or why git could not tell.
    pub fn find(&self, path: &str) -> Result<Option<&RepoOption>, String> {
        let found = self.repos.iter().find(|o| o.path == path);
        let of = self.failed.iter().find(|(dir, _)| dir == path);
        match (found, of, self.failed.first()) {
            (Some(_), ..) | (None, None, None) => Ok(found),
            (None, Some((_, why)), _) => Err(why.clone()),
            // It may be a worktree of this repository.
            (None, None, Some((dir, why))) => Err(format!("{why}（{dir}）")),
        }
    }
}

fn no(b: &bool) -> bool {
    !b
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Worktree {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    #[serde(skip_serializing_if = "no")]
    pub detached: bool,
    #[serde(skip_serializing_if = "no")]
    pub rebasing: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenPr {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub head_ref_name: String,
    #[serde(skip_serializing_if = "no")]
    pub is_draft: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    #[serde(skip_serializing_if = "no")]
    pub is_cross_repository: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClosedPr {
    pub number: u64,
    pub head_ref_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head_ref_oid: Option<String>,
    pub state: String,
    pub title: String,
    pub url: String,
}

/// The pull request a review worktree of github-review is for.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewPr {
    pub path: String,
    pub number: u32,
    pub title: String,
    pub url: String,
    pub state: &'static str,
    #[serde(skip_serializing_if = "no")]
    pub is_draft: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
}

/// A watched repository as last read.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Material {
    pub repo: String,
    pub primary: Worktree,
    pub worktrees: Vec<Worktree>,
    pub prs: Vec<OpenPr>,
    pub closed: Vec<ClosedPr>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reviews: Vec<ReviewPr>,
}

/// The card a Blocked record is for: a worktree's, or an open pull request's without a worktree.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BlockTarget {
    pub primary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pr: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BlockedRecord {
    #[serde(flatten)]
    pub target: BlockTarget,
    pub note: String,
    /// ms since the epoch: as the file has it.
    pub at: Value,
}

// ---- what gh gives ----

fn owned(v: &Value) -> Option<String> {
    v.as_str().map(Into::into)
}

/// Links shown in browsers: pages on github.com only.
fn url(v: &Value) -> Option<String> {
    v.as_str()
        .filter(|u| u.starts_with("https://github.com/"))
        .map(Into::into)
}

pub fn parse_prs(data: &Value) -> Vec<OpenPr> {
    let one = |p: &Value| {
        Some(OpenPr {
            number: p["number"].as_u64()?,
            title: owned(&p["title"])?,
            url: url(&p["url"])?,
            head_ref_name: owned(&p["headRefName"])?,
            is_draft: p["isDraft"] == true,
            updated_at: owned(&p["updatedAt"]),
            is_cross_repository: p["isCrossRepository"] == true,
        })
    };
    gh::list(data).iter().filter_map(one).collect()
}

/// Of each branch of the repository, the newest closed pull request (a fork's branch is not one of them).
pub fn parse_closed(data: &Value) -> Vec<ClosedPr> {
    let one = |p: &Value| {
        if p["isCrossRepository"] == true {
            return None;
        }
        Some(ClosedPr {
            number: p["number"].as_u64()?,
            head_ref_name: owned(&p["headRefName"])?,
            head_ref_oid: owned(&p["headRefOid"]),
            state: owned(&p["state"])?,
            title: owned(&p["title"]).unwrap_or_default(),
            url: url(&p["url"])?,
        })
    };
    let mut rows: Vec<ClosedPr> = gh::list(data).iter().filter_map(one).collect();
    rows.sort_by_key(|r| r.number);
    let mut newest: Vec<ClosedPr> = Vec::new();
    for row in rows {
        match newest.iter_mut().find(|n| n.head_ref_name == row.head_ref_name) {
            Some(older) => *older = row,
            None => newest.push(row),
        }
    }
    newest
}

/// What one GraphQL query gave for the review worktrees: the pull request of each, when GitHub has it.
pub fn parse_reviews(data: &Value, reviews: &[(u32, String)]) -> Vec<ReviewPr> {
    let one = |(number, path): &(u32, String)| {
        let p = &data["data"]["repository"][format!("pr{number}")];
        Some(ReviewPr {
            path: path.clone(),
            number: p["number"]
                .as_u64()
                .filter(|n| *n == u64::from(*number))
                .map(|_| *number)?,
            title: owned(&p["title"])?,
            url: url(&p["url"])?,
            state: match p["state"].as_str()? {
                "OPEN" => "open",
                "MERGED" => "merged",
                "CLOSED" => "closed",
                _ => return None,
            },
            is_draft: p["isDraft"] == true,
            updated_at: owned(&p["updatedAt"]),
        })
    };
    reviews.iter().filter_map(one).collect()
}

// ---- "Blocked" ----

impl Material {
    /// Whether the pull request that the card of `tree` shows was merged or closed: its review's, the open one of its
    /// branch, or the closed one while the worktree is on its last commit.
    fn done(&self, tree: &Worktree) -> bool {
        // The last of those with the same name, as a Map keeps it.
        let reviews: HashMap<&str, &str> = self.reviews.iter().map(|r| (r.path.as_str(), r.state)).collect();
        if let Some(state) = reviews.get(tree.path.as_str()) {
            return *state != "open";
        }
        let Some(branch) = &tree.branch else { return false };
        if self
            .prs
            .iter()
            .any(|p| !p.is_cross_repository && p.head_ref_name == *branch)
        {
            return false;
        }
        let closed = self.closed.iter().find(|p| p.head_ref_name == *branch);
        closed.is_some_and(|p| p.head_ref_oid.is_some() && p.head_ref_oid == tree.head)
    }

    /// Whether `target` names a card that can be in "Blocked": a worktree that is there and whose pull request is not
    /// merged or closed, or an open pull request of mine.
    pub fn blockable(&self, target: &BlockTarget) -> bool {
        if let Some(pr) = target.pr {
            return self.prs.iter().any(|p| p.number == pr);
        }
        let mut trees = std::iter::once(&self.primary).chain(&self.worktrees);
        let tree = trees.find(|t| Some(&t.path) == target.path.as_ref());
        tree.is_some_and(|t| !self.done(t))
    }
}

/// The text of a key that is not empty.
fn filled(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(Into::into)
}

/// The card `v` names ({ primary, path } or { primary, pr }), or none.
pub fn target_of(v: &Value) -> Option<BlockTarget> {
    let primary = filled(&v["primary"])?;
    let (path, pr) = match (v.get("path"), v.get("pr")) {
        (Some(path), None) => (Some(filled(path)?), None),
        (None, Some(pr)) => {
            const SAFE: f64 = 9_007_199_254_740_991.0;
            let n = pr.as_f64().filter(|n| n.fract() == 0.0 && *n > 0.0 && *n <= SAFE)?;
            (None, Some(n as u64))
        }
        _ => return None,
    };
    Some(BlockTarget { primary, path, pr })
}

/// The Blocked records of `v` (blocked.json); anything else is left out.
pub fn blocked_of(v: &Value) -> Vec<BlockedRecord> {
    let one = |r: &Value| {
        Some(BlockedRecord {
            target: target_of(r)?,
            note: js_head(r["note"].as_str()?, BLOCKED_NOTE_MAX),
            at: Some(&r["at"]).filter(|at| at.is_number())?.clone(),
        })
    };
    gh::list(&v["blocked"]).iter().filter_map(one).collect()
}

/// A board plugin's name: a folder of the board plugins' folder.
pub fn is_plugin_name(name: &str) -> bool {
    (1..=100).contains(&js_len(name)) && !name.contains('/')
}

/// Why `name` cannot be a new board plugin's, for people (src/chat.ts says it before it is sent).
pub fn new_plugin_problem(name: &str, names: &[String]) -> Option<String> {
    let letters = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
    if name.is_empty() {
        return Some("名前を入れてください。".into());
    }
    if name.len() > 64 || !name.starts_with(|c: char| c.is_ascii_alphanumeric()) || !name.chars().all(letters) {
        return Some("名前に使えるのは、英数字と - と _ です（64 文字まで。先頭は英数字）。".into());
    }
    if name == "node_modules" {
        return Some(format!("{name} は、カンバンが使う名前です。"));
    }
    names
        .iter()
        .any(|n| n == name)
        .then(|| format!("{name} は、もう置き場にあります。"))
}

/// `note` as it is kept: none when it is too long.
pub fn note_of(note: &str) -> Option<&str> {
    Some(js::trim(note)).filter(|n| js_len(n) <= BLOCKED_NOTE_MAX)
}
