// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A pull request's place in a stack of pull requests, and how far it is behind its base.

use std::sync::LazyLock;

use gasho_plugin::daemon::github::ReadOptions;
use gasho_plugin::gh::{State, branch_arg, filled, github_url, json_num, num, text};
use gasho_plugin::{PluginError, js};
use serde_json::{Value, json};

use super::Answer;
use crate::args;
use crate::core::{ItemRead, allowing_not_found, failed};
use crate::gh::{graphql_of, map, nodes};

/// Parents read above the one whose head is the base; past them the stack shows the branch they start from.
const DEPTH: usize = 5;
const PULL: &str =
    "number title state isDraft url headRefName baseRefName isCrossRepository createdAt mergedAt headRefOid";

/// Each parent's own parents, through its base branch (null when it was deleted). A ref's associatedPullRequests are
/// those whose head it is; two of them, so that an open one is found beside a merged one.
fn above(depth: usize) -> String {
    let more = match depth {
        0 => String::new(),
        _ => format!(
            " associatedPullRequests(first: 2, states: [OPEN, MERGED], orderBy: {{field: UPDATED_AT, direction: DESC}}) {{ nodes {{ {PULL} {} }} }}",
            above(depth - 1)
        ),
    };
    format!("baseRef {{ name target {{ oid }}{more} }}")
}

/// `baseRef` is of the base asked about, not the pull request's base now: a read with the base before a change keeps to
/// that base. `parent` is of any state, so that one that was merged (and its branch deleted) is found too.
static QUERY: LazyLock<String> = LazyLock::new(|| {
    format!(
        "query($owner: String!, $name: String!, $number: Int!, $head: String!, $base: String!, $baseRef: String!) {{ repository(owner: $owner, name: $name) {{ \
         defaultBranchRef {{ name }} \
         pullRequest(number: $number) {{ isCrossRepository createdAt }} \
         baseRef: ref(qualifiedName: $baseRef) {{ name target {{ oid }} compare(headRef: $head) {{ behindBy }} }} \
         children: pullRequests(baseRefName: $head, states: OPEN, first: 20, orderBy: {{field: CREATED_AT, direction: ASC}}) {{ nodes {{ {PULL} }} }} \
         parent: pullRequests(headRefName: $base, first: 3, orderBy: {{field: UPDATED_AT, direction: DESC}}) {{ nodes {{ {PULL} {} }} }} }} }}",
        above(DEPTH)
    )
});

/// { repo, number, head, base, fresh? } → PullStack. The screen gives the head and base it read (GitHubItemDetail), so
/// that it is one GraphQL query (1 point), read when a pull request's screen shows, not in the background.
pub async fn stack(p: &Value) -> Answer {
    let item = ItemRead::of(p)?;
    let (Some(head), Some(base)) = (branch_arg(&p["head"])?, branch_arg(&p["base"])?) else {
        return Err(PluginError::user("Pull request のブランチの指定が正しくありません。"));
    };
    let mut args = graphql_of(item.repo, &QUERY, item.number);
    args.extend(args![
        "-f",
        format!("head={head}"),
        "-f",
        format!("base={base}"),
        "-f",
        format!("baseRef=refs/heads/{base}"),
    ]);
    // A head GitHub cannot compare (deleted, or in a fork) is NOT_FOUND.
    let answer = allowing_not_found(item.read(args, ReadOptions::default()).await);
    let answer = answer.map_err(failed(&format!("read the stack of #{}", item.number)))?;
    Ok(parse(&answer["data"]["repository"], item.number, base))
}

/// A pull request of the stack.
struct Pull<'a> {
    raw: &'a Value,
    number: f64,
    state: State,
    head: &'a str,
    base: &'a str,
    json: Value,
}

fn pull(raw: &Value) -> Option<Pull<'_>> {
    let number = num(&raw["number"])?;
    let title = text(&raw["title"])?;
    let url = github_url(&raw["url"])?;
    let (head, base) = (filled(&raw["headRefName"])?, filled(&raw["baseRefName"])?);
    let state = State::of(&raw["state"]);
    let json = map([
        ("number", Some(json_num(number))),
        ("title", Some(title.into())),
        ("state", Some(state.as_str().into())),
        ("draft", (raw["isDraft"] == true).then(|| true.into())),
        ("url", Some(url.into())),
        ("head", Some(head.into())),
        ("base", Some(base.into())),
    ]);
    Some(Pull {
        raw,
        number,
        state,
        head,
        base,
        json: json.into(),
    })
}

/// Whether the branch of `merged`, a merged pull request, was used after the merge, as a long-lived one is (develop,
/// merged into main at each release): it moved on from the commit that was merged, or `child`, a pull request based on
/// it, was made since. `branch` is the branch as it is now; one that was deleted is not used.
fn used_since(merged: &Value, branch: &Value, child: &Value) -> bool {
    let time = |v: &Value| text(v).and_then(js::time);
    let moved = || text(&branch["target"]["oid"]) != text(&merged["headRefOid"]);
    let made_since = || matches!((time(&child["createdAt"]), time(&merged["mergedAt"])), (Some(c), Some(m)) if c > m);
    branch.is_object() && (moved() || made_since())
}

/// The output of [`QUERY`]. `number` and `base` are those it was asked about.
fn parse(repo: &Value, number: u32, base: &str) -> Value {
    let default_branch = text(&repo["defaultBranchRef"]["name"]);
    let this = &repo["pullRequest"];
    let is_fork = this["isCrossRepository"] == true;
    let base_ref = &repo["baseRef"];

    // From this one up.
    let mut parents: Vec<Pull> = Vec::new();
    // The branch the next parent's head is, as it is now (null when it was deleted), and what is based on it.
    let (mut branch, mut branch_ref, mut child) = (base, base_ref, this);
    let mut of_branch = nodes(&repo["parent"]);
    while Some(branch) != default_branch {
        // The one of this repository whose head it is: an open one, else the latest merged one, unless the branch is
        // still used.
        let is_parent = |p: &Pull| {
            let known = p.number == f64::from(number) || parents.iter().any(|q| q.number == p.number);
            p.raw["isCrossRepository"] != true
                && p.head == branch
                && !known
                && match p.state {
                    State::Closed => false,
                    State::Merged => !used_since(p.raw, branch_ref, child),
                    State::Open => true,
                }
        };
        let mut found: Vec<Pull> = of_branch.iter().filter_map(pull).filter(is_parent).collect();
        if found.is_empty() {
            break;
        }
        let parent = found.swap_remove(found.iter().position(|p| p.state == State::Open).unwrap_or(0));
        (branch, child, branch_ref) = (parent.base, parent.raw, &parent.raw["baseRef"]);
        of_branch = nodes(&branch_ref["associatedPullRequests"]);
        parents.push(parent);
    }

    // When the parent was merged, where its commits went: past the parents that were merged too, to the head of the
    // nearest one still open, or to the root (when it is there).
    let merged_into = match parents.iter().position(|p| p.state != State::Merged) {
        Some(0) => None,
        Some(open) => Some(parents[open].head),
        None => (!parents.is_empty() && branch_ref.is_object()).then_some(branch),
    };
    // Only of a branch of this repository: compare(headRef:) finds one of the name of a fork's head too.
    let behind_by = num(&base_ref["compare"]["behindBy"]).filter(|_| !is_fork).map(json_num);
    let gone = |branch: &Value| (!branch.is_object()).then(|| true.into());
    let children = if is_fork { &[] } else { nodes(&repo["children"]) };
    map([
        (
            "defaultBranch",
            default_branch.filter(|b| !b.is_empty()).map(Into::into),
        ),
        (
            "root",
            Some(map([("name", Some(branch.into())), ("gone", gone(branch_ref))]).into()),
        ),
        ("parents", Some(parents.iter().rev().map(|p| p.json.clone()).collect())),
        (
            "children",
            Some(children.iter().filter_map(pull).map(|p| p.json).collect()),
        ),
        (
            "base",
            Some(
                map([
                    ("name", Some(json!(base))),
                    ("gone", gone(base_ref)),
                    ("behindBy", behind_by),
                ])
                .into(),
            ),
        ),
        ("mergedInto", merged_into.map(Into::into)),
    ])
    .into()
}
