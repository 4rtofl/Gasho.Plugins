// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Merging a pull request, now or once GitHub may, and reverting a merged one.

use gasho_plugin::daemon::github::{self, ReadOptions};
use gasho_plugin::gh::{error_text, filled, github_url, json_num, num, number_or_text_arg, repo_arg, says, text};
use gasho_plugin::{ExecError, PluginError};
use serde_json::{Value, json};

use super::{Answer, changed, given, parsed, yes_arg};
use crate::args;
use crate::core::{KEEP_MAX_SECONDS, failed, write};
use crate::gh::{mutation, own_words, sha};

/// { repo, number, action: "merge", method: "merge" | "squash" | "rebase", deleteBranch?: boolean, head?: <sha> },
/// { repo, number, action: "auto", method, head? } (auto-merge on) and { repo, number, action: "cancel-auto" }. `head` is
/// the head commit the screen showed: GitHub refuses the merge if the branch has moved since.
pub async fn merge(p: &Value) -> Answer {
    let repo = repo_arg(&p["repo"])?;
    let number = number_or_text_arg(&p["number"])?;
    let head = given(p, "head")
        .map(|h| sha(h).ok_or_else(|| PluginError::user("head のコミットの指定が正しくありません。")))
        .transpose()?;
    let mut args = args!["pr", "merge", number, "--repo", repo];
    let action = text(&p["action"]).unwrap_or_default();
    match action {
        "merge" => {
            // With --repo, gh deletes only the branch on GitHub, never the local one (which a worktree may have checked
            // out).
            let deletes = given(p, "deleteBranch")
                .map(|d| yes_arg(d, "ブランチを消すかの指定が正しくありません。"))
                .transpose()?;
            args.push(method_arg(p)?);
            args.extend((deletes == Some(true)).then(|| "--delete-branch".into()));
        }
        // It deletes nothing: GitHub merges later, and deletes the branch then only if the repository says so.
        "auto" => args.extend(["--auto".into(), method_arg(p)?]),
        "cancel-auto" => args.push("--disable-auto".into()),
        _ => return Err(PluginError::user("マージの操作の指定が正しくありません。")),
    }
    if action != "cancel-auto" {
        args.extend(head.map(|h| format!("--match-head-commit={h}")));
    }
    let moved = |e: ExecError| {
        if says(&error_text(&e), "head branch was modified") {
            return own_words(
                "画面で読んだあとに、head のブランチに push がありました。読み直して、中身を確かめてからマージしてください。",
            );
        }
        e
    };
    changed(&format!("{action} #{number}"), write(repo, args).await.map_err(moved))
}

fn method_arg(p: &Value) -> Result<String, PluginError> {
    let method = text(&p["method"]).filter(|m| matches!(*m, "merge" | "squash" | "rebase"));
    let method = method.ok_or_else(|| PluginError::user("マージの方法の指定が正しくありません。"))?;
    Ok(format!("--{method}"))
}

/// Opens a pull request that reverts a merged one, as GitHub's "Revert" button does (a new branch with the commit that
/// undoes the merge, titled Revert "<title>"): { repo, number, draft? } → { number, url } of the new pull request.
pub async fn revert(p: &Value) -> Answer {
    const REVERT: &str = "mutation($id: ID!, $draft: Boolean!) { revertPullRequest(input: {pullRequestId: $id, draft: $draft}) { revertPullRequest { number url } } }";
    let repo = repo_arg(&p["repo"])?;
    let number = number_or_text_arg(&p["number"])?;
    let draft = given(p, "draft").map(|d| yes_arg(d, "Draft にするかの指定が正しくありません。"));
    let draft = draft.transpose()?.unwrap_or(false);

    let args = args!["pr", "view", number, "--repo", repo, "--json", "id"];
    // The node ID never changes, so the kept answer can be old.
    let options = ReadOptions {
        max_age_seconds: Some(KEEP_MAX_SECONDS as u32),
        ..ReadOptions::default()
    };
    let read = github::read(args, options).await;
    let read = read.map_err(failed(&format!("read the ID of #{number}")))?;
    let read = parsed(&read.stdout)?;
    let id = filled(&read["id"])
        .ok_or_else(|| PluginError::user(format!("{repo} に Pull request #{number} はありません。")))?;

    let mut args = mutation(REVERT, &[("id", id)]);
    args.extend(args!["-F", format!("draft={draft}")]);
    let made = write(repo, args).await;
    let made = parsed(&made.map_err(failed(&format!("revert #{number}")))?)?;
    let pull = &made["data"]["revertPullRequest"]["revertPullRequest"];
    match (num(&pull["number"]), github_url(&pull["url"])) {
        (Some(number), Some(url)) => Ok(json!({ "number": json_num(number), "url": url })),
        _ => Err(PluginError::user(
            "Revert する Pull request を作れたか分かりません。GitHub で確かめてください。",
        )),
    }
}
