// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A worktree's issues and pull requests, and the worktrees that are kept.

use gasho_plugin::gh::{State, branch_arg, json_num, num, repo_arg, text};
use gasho_plugin::git::{basename, review_folder};
use gasho_plugin::time::now;
use serde_json::{Value, json};

use super::Answer;
use crate::core::{KEEP_MAX_SECONDS, RECENT_MS, SHOWN_WITHIN_MS, failed, log, max_age, read_items, refresh_seconds};
use crate::gh::worktree_arg;
use crate::head::{Lists, trim_slash};
use crate::store;

/// A worktree's issues and pull requests: { repo, branch?, worktree, repoDir?, fresh? } → WorktreeItems, with why it was
/// not removed without asking once merged. `repoDir` is the folder of the worktree's main worktree, where its HEAD is
/// found. It also writes down that Gasho showed the worktree, so that the background reads it again.
pub async fn items(p: &Value) -> Answer {
    let repo = repo_arg(&p["repo"])?;
    let branch = branch_arg(&p["branch"])?;
    let worktree = worktree_arg(&p["worktree"])?;
    let repo_dir = text(&p["repoDir"]);
    let kept = store::seen(worktree, repo, branch, now(), repo_dir);
    let listed = match branch {
        Some(_) => Lists::default().find(worktree, repo_dir).await,
        None => None,
    };
    let head = listed.as_ref().map(|w| w.head.as_str());
    let read = read_items(repo, branch, max_age(p), head).await;
    let mut items = read.map_err(failed("read the items of a worktree"))?.json();
    if let Some(why) = kept.not_removed {
        items.insert("notRemoved".into(), json!(why));
    }
    Ok(items.into())
}

/// What the background reads: the worktrees shown in the last day, those of them shown in the last hour (read every
/// round), and the interval → { worktrees, recent, refreshSeconds }.
pub fn status() -> Answer {
    let shown = |within: u64| store::shown_since(now().saturating_sub(within)).len();
    Ok(json!({
        "worktrees": shown(SHOWN_WITHIN_MS),
        "recent": shown(RECENT_MS),
        "refreshSeconds": json_num(refresh_seconds()),
    }))
}

/// github-review's review worktrees, which it removes itself.
fn is_review_worktree(path: &str) -> bool {
    review_folder(basename(trim_slash(path))).is_some()
}

/// The worktrees that may be removed without asking once nobody uses them for "removeMergedMinutes": { unseenForMs? } →
/// { now, worktrees: MergedWorktree[] }. Those shown in the last day (the ones read in the background), but not in the
/// last `unseenForMs`, whose branch's pull request is merged at the commit the worktree has checked out, as the merged
/// section of an item's screen takes them; never the main worktree, nor a review worktree. `now` is the working server's
/// clock, as the sessions' times are.
pub async fn merged(p: &Value) -> Answer {
    let now = now();
    let unseen_for = num(&p["unseenForMs"]).unwrap_or(0.0);
    let mut lists = Lists::default();
    let mut worktrees: Vec<Value> = Vec::new();
    for (path, w) in store::shown_since(now.saturating_sub(SHOWN_WITHIN_MS)) {
        if now as f64 - w.seen_at < unseen_for {
            continue;
        }
        let there = |v: &Option<String>| v.clone().filter(|t| !t.is_empty());
        let (Some(branch), Some(repo_dir)) = (there(&w.branch), there(&w.repo_dir)) else {
            continue;
        };
        if trim_slash(&path) == trim_slash(&repo_dir) || is_review_worktree(&path) {
            continue;
        }
        // Gone, or another branch checked out since it was shown: the branch's pull request is not of what is there now.
        let listed = lists.find(&path, Some(&repo_dir)).await;
        let Some(listed) = listed.filter(|l| l.branch.as_ref() == Some(&branch)) else {
            continue;
        };
        // A merge shows within KEEP_MAX_SECONDS, sooner when the background reads read it.
        let pulls = match read_items(&w.repo, Some(&branch), KEEP_MAX_SECONDS, Some(&listed.head)).await {
            Ok(items) => items.pulls,
            Err(e) => {
                log(
                    &format!("could not read whether the pull request of {path} is merged"),
                    &e,
                );
                continue;
            }
        };
        let Some(pull) = pulls.iter().find(|i| i.state == State::Merged) else {
            continue;
        };
        let mut worktree = json!({
            "path": path,
            "repoDir": repo_dir,
            "branch": branch,
            "repo": w.repo,
            "number": json_num(pull.number),
            "head": listed.head,
            "seenAt": json_num(w.seen_at),
        });
        if let Some(why) = w.not_removed {
            worktree["notRemoved"] = json!(why);
        }
        worktrees.push(worktree);
    }
    Ok(json!({ "now": now, "worktrees": worktrees }))
}
