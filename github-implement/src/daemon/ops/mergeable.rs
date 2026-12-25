// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Whether a pull request can be merged now, how, and what keeps it from it.

use std::time::Duration;

use gasho_plugin::ExecError;
use gasho_plugin::daemon::github::ReadOptions;
use gasho_plugin::gh::{filled, last_runs, login, text};
use gasho_plugin::time::sleep;
use serde_json::{Value, json};

use super::Answer;
use crate::core::{ItemRead, failed};
use crate::gh::{self, graphql_of, is_any, map, own_words, sha};

const QUERY: &str = "query($owner: String!, $name: String!, $number: Int!) { repository(owner: $owner, name: $name) { mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed autoMergeAllowed deleteBranchOnMerge viewerDefaultMergeMethod pullRequest(number: $number) { isDraft mergeable mergeStateStatus reviewDecision canBeRebased isCrossRepository headRefOid baseRefName headRef { name } isMergeQueueEnabled isInMergeQueue viewerCanEnableAutoMerge viewerCanDisableAutoMerge autoMergeRequest { mergeMethod enabledAt enabledBy { login } } commits(last: 1) { nodes { commit { statusCheckRollup { contexts(first: 100) { nodes { __typename ... on CheckRun { name status conclusion startedAt checkSuite { workflowRun { event workflow { name } } } isRequired(pullRequestNumber: $number) } ... on StatusContext { context state isRequired(pullRequestNumber: $number) } } } } } } } } } }";

/// GitHub works out whether a pull request merges cleanly after it is first asked: one more read, a moment later.
const UNKNOWN_RETRY: Duration = Duration::from_millis(2500);

/// { repo, number, fresh? } → PullMerge. One GraphQL query (1 point) reads the repository's merge settings with the pull
/// request, as `gh pr view --json` has neither those nor which checks the base branch requires.
pub async fn mergeable(p: &Value) -> Answer {
    let item = ItemRead::of(p)?;
    let merge = read(item).await;
    merge.map_err(failed(&format!("read whether #{} can be merged", item.number)))
}

async fn read(item: ItemRead<'_>) -> Result<Value, ExecError> {
    let read = async |options: ReadOptions| {
        let out = item.read(graphql_of(item.repo, QUERY, item.number), options).await?;
        Ok(parse(&gh::parse(&out.stdout)?["data"]["repository"]))
    };
    let mut merge = read(ReadOptions::default()).await?;
    let is_unknown = |merge: &Value| merge["blockers"] == json!([{ "kind": "unknown" }]);
    if merge.as_ref().is_some_and(is_unknown) {
        sleep(UNKNOWN_RETRY).await;
        let now = ReadOptions {
            max_age_seconds: Some(0),
            ..ReadOptions::default()
        };
        merge = read(now).await?;
    }
    merge.ok_or_else(|| own_words("この番号の Pull request は見つかりません。"))
}

fn method(v: &Value) -> Option<&'static str> {
    match text(v)? {
        "MERGE" => Some("merge"),
        "SQUASH" => Some("squash"),
        "REBASE" => Some("rebase"),
        _ => None,
    }
}

#[derive(PartialEq)]
enum Outcome {
    Pass,
    Fail,
    Pending,
}

/// A required check run passes when it succeeded or was skipped or neutral, as GitHub counts it.
fn outcome(c: &Value) -> Outcome {
    if c["__typename"] == "StatusContext" {
        return match &c["state"] {
            s if is_any(s, &["SUCCESS"]) => Outcome::Pass,
            s if is_any(s, &["FAILURE", "ERROR"]) => Outcome::Fail,
            _ => Outcome::Pending,
        };
    }
    if !is_any(&c["status"], &["COMPLETED"]) {
        Outcome::Pending
    } else if is_any(&c["conclusion"], &["SUCCESS", "SKIPPED", "NEUTRAL"]) {
        Outcome::Pass
    } else {
        Outcome::Fail
    }
}

/// Of the last run of each check: the required ones that failed, those of them that have not finished, and those that
/// failed but are not required (a merge is still allowed).
fn checks(contexts: &Value) -> [Vec<&str>; 3] {
    let [mut failing, mut pending, mut unstable] = [const { Vec::new() }; 3];
    // Two workflows', or two events' (push and pull_request), may have checks of the same name, and each counts.
    let runs = last_runs(contexts, |c| {
        let run = &c["checkSuite"]["workflowRun"];
        vec![&c["name"], &c["context"], &run["workflow"]["name"], &run["event"]]
    });
    for c in runs {
        let name = text(&c["name"]).or_else(|| text(&c["context"]));
        let Some(name) = name.filter(|n| !n.is_empty()) else {
            continue;
        };
        match (c["isRequired"] == true, outcome(c)) {
            (true, Outcome::Fail) => failing.push(name),
            (true, Outcome::Pending) => pending.push(name),
            (false, Outcome::Fail) => unstable.push(name),
            _ => {}
        }
    }
    [failing, pending, unstable]
}

/// None when the pull request is not there.
fn parse(repo: &Value) -> Option<Value> {
    let pr = Some(&repo["pullRequest"]).filter(|pr| pr.is_object())?;

    // The methods the repository allows, in GitHub's order, and the one GitHub offers this login first (the last one it
    // used).
    let allowed = [
        ("merge", "mergeCommitAllowed"),
        ("squash", "squashMergeAllowed"),
        ("rebase", "rebaseMergeAllowed"),
    ];
    let methods: Vec<&str> = allowed
        .iter()
        .filter(|(_, key)| repo[key] == true)
        .map(|(m, _)| *m)
        .collect();
    let preferred = method(&repo["viewerDefaultMergeMethod"]).filter(|m| methods.contains(m));

    let commit = &pr["commits"]["nodes"][0]["commit"];
    let [failing, pending, unstable] = checks(&commit["statusCheckRollup"]["contexts"]["nodes"]);

    let is = |key: &str, word: &str| is_any(&pr[key], &[word]);
    let status = |word: &str| is("mergeStateStatus", word);
    let mut blockers = Vec::new();
    if pr["isDraft"] == true {
        blockers.push(json!({ "kind": "draft" }));
    }
    if is("mergeable", "CONFLICTING") || status("DIRTY") {
        blockers.push(json!({ "kind": "conflict" }));
    }
    if !failing.is_empty() || !pending.is_empty() {
        blockers.push(json!({ "kind": "checks", "failing": failing, "pending": pending }));
    }
    // Without a rule that requires reviews, a request for changes does not keep GitHub from merging.
    if status("BLOCKED") {
        if is("reviewDecision", "CHANGES_REQUESTED") {
            blockers.push(json!({ "kind": "review", "decision": "changes_requested" }));
        } else if is("reviewDecision", "REVIEW_REQUIRED") {
            blockers.push(json!({ "kind": "review", "decision": "review_required" }));
        }
    }
    // The base branch requires the head to be up to date with it.
    if status("BEHIND") {
        blockers.push(json!({ "kind": "behind" }));
    }
    // GitHub has not worked out yet whether it merges cleanly.
    if blockers.is_empty() && (is("mergeable", "UNKNOWN") || status("UNKNOWN")) {
        blockers.push(json!({ "kind": "unknown" }));
    }
    // A rule of the base branch that is none of the above (signed commits, resolved conversations, …).
    if blockers.is_empty() && status("BLOCKED") {
        blockers.push(json!({ "kind": "rule" }));
    }

    let on = &pr["autoMergeRequest"];
    let auto_on = method(&on["mergeMethod"]).map(|m| {
        let by = login(&on["enabledBy"]).filter(|by| !by.is_empty());
        let at = filled(&on["enabledAt"]);
        let on = map([
            ("method", Some(m.into())),
            ("by", by.map(Into::into)),
            ("at", at.map(Into::into)),
        ]);
        on.into()
    });
    let auto = map([
        ("allowed", Some((repo["autoMergeAllowed"] == true).into())),
        ("canEnable", Some((pr["viewerCanEnableAutoMerge"] == true).into())),
        ("canDisable", Some((pr["viewerCanDisableAutoMerge"] == true).into())),
        ("on", auto_on),
    ]);
    // The head branch, when it is in this repository and still there: what a merge can delete.
    let head = filled(&pr["headRef"]["name"]).filter(|_| pr["isCrossRepository"] != true);
    let merge = map([
        ("methods", Some(methods.into())),
        ("preferred", preferred.map(Into::into)),
        // False when the commits cannot be rebased onto the base (rebase is then not offered).
        ("rebaseable", Some((pr["canBeRebased"] != false).into())),
        ("deletesBranch", Some((repo["deleteBranchOnMerge"] == true).into())),
        ("head", head.map(Into::into)),
        // A merge only happens if the head is still this commit.
        ("headOid", sha(&pr["headRefOid"]).map(Into::into)),
        ("base", filled(&pr["baseRefName"]).map(Into::into)),
        // The base branch merges through a merge queue: a merge puts the pull request in it, and deletes no branch.
        ("queue", Some((pr["isMergeQueueEnabled"] == true).into())),
        ("queued", Some((pr["isInMergeQueue"] == true).into())),
        ("blockers", Some(blockers.into())),
        ("unstable", Some(unstable.into())),
        ("auto", Some(auto.into())),
    ]);
    Some(merge.into())
}
