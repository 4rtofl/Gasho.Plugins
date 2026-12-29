// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The links between items: the issues a pull request closes, and sub-issues. GitHub's mutations take node IDs, which
//! one query reads first. They never change, so its kept answer can be old.

use gasho_plugin::daemon::github;
use gasho_plugin::gh::{filled, number_or_text_arg, repo_arg, text};
use gasho_plugin::{ExecError, PluginError};
use serde_json::Value;

use super::{Answer, changed, given, parsed, yes_arg};
use crate::args;
use crate::core::{KEEP_MAX_SECONDS, aged, failed, read_json, write};
use crate::gh::{graphql, mutation, own_words};

/// Links an issue for a pull request to close when it is merged (linked: true), or takes a link made by hand off
/// (false): { repo, number, issue, linked }. GitHub makes the change on the issue; a link made by the body ("Closes #12")
/// stays, as GitHub only takes it off with the body.
pub async fn link_issue(p: &Value) -> Answer {
    const IDS: &str = "query($owner: String!, $name: String!, $pull: Int!, $issue: Int!) { repository(owner: $owner, name: $name) { pullRequest(number: $pull) { id } issue(number: $issue) { id } } }";
    let repo = repo_arg(&p["repo"])?;
    let pull = number_or_text_arg(&p["number"])?;
    let issue = number_or_text_arg(&p["issue"])?;
    let (what, field) = match yes_arg(&p["linked"], "足すか外すかの指定が正しくありません。")? {
        true => ("link", "addCloseIssueReferences"),
        false => ("unlink", "removeCloseIssueReferences"),
    };
    let run = async {
        let mut args = graphql(repo, IDS);
        args.extend(args!["-F", format!("pull={pull}"), "-F", format!("issue={issue}")]);
        let ids = read_json(args, aged(repo, KEEP_MAX_SECONDS)).await?;
        let ids = &ids["data"]["repository"];
        let (Some(pull_id), Some(issue_id)) = (filled(&ids["pullRequest"]["id"]), filled(&ids["issue"]["id"])) else {
            return Err(own_words(&format!(
                "#{pull} の Pull request か #{issue} の Issue が見つかりません。"
            )));
        };
        let query = format!(
            "mutation($issue: ID!, $pull: ID!) {{ {field}(input: {{issueId: $issue, pullRequestIds: [$pull]}}) {{ clientMutationId }} }}"
        );
        write(repo, mutation(&query, &[("issue", issue_id), ("pull", pull_id)])).await
    };
    changed(&format!("{what} #{issue} to #{pull}"), run.await)
}

/// Makes an issue a sub-issue of another (action "add"), or takes it off its parent (action "remove"):
/// { repo, action, parent, child, parentRepo?, childRepo? }. Both are numbers in `repo` unless their own repository is
/// given: a sub-issue may be in another one.
pub async fn sub_issue(p: &Value) -> Answer {
    let repo = repo_arg(&p["repo"])?;
    let (action, field) = match text(&p["action"]) {
        Some("add") => ("add", "addSubIssue"),
        Some("remove") => ("remove", "removeSubIssue"),
        _ => return Err(PluginError::user("足すか外すかの指定が正しくありません。")),
    };
    let side = |repo_key: &str, key: &str| {
        let own = given(p, repo_key).map(repo_arg).transpose()?;
        Ok::<_, PluginError>((own.unwrap_or(repo), number_or_text_arg(&p[key])?))
    };
    let parent = side("parentRepo", "parent")?;
    let child = side("childRepo", "child")?;
    if parent.0.eq_ignore_ascii_case(child.0) && parent.1 == child.1 {
        return Err(PluginError::user("自分を自分の sub-issue にはできません。"));
    }
    let read = read_ids(repo, parent, child).await;
    let what = format!("read the IDs of #{} and #{}", parent.1, child.1);
    let answer = parsed(&read.map_err(failed(&what))?)?;
    let parent_id = id_of(&answer["data"]["parent"], parent)?;
    let child_id = id_of(&answer["data"]["child"], child)?;
    let query = format!(
        "mutation($parent: ID!, $child: ID!) {{ {field}(input: {{issueId: $parent, subIssueId: $child}}) {{ issue {{ number }} }} }}"
    );
    let done = write(repo, mutation(&query, &[("parent", parent_id), ("child", child_id)])).await;
    changed(&format!("{action} sub-issue #{} of #{}", child.1, parent.1), done)
}

/// The answer with the node IDs of both, each a repository and a number.
async fn read_ids(repo: &str, parent: (&str, u32), child: (&str, u32)) -> Result<String, ExecError> {
    const IDS: &str = "query($po: String!, $pn: String!, $pi: Int!, $co: String!, $cn: String!, $ci: Int!) { parent: repository(owner: $po, name: $pn) { issueOrPullRequest(number: $pi) { __typename ... on Issue { id } } } child: repository(owner: $co, name: $cn) { issueOrPullRequest(number: $ci) { __typename ... on Issue { id } } } }";
    let mut args = args!["api", "graphql", "-f", format!("query={IDS}")];
    for (key, (repo, number)) in [("p", parent), ("c", child)] {
        let (owner, name) = repo.split_once('/').unwrap_or((repo, ""));
        args.extend(args![
            "-f",
            format!("{key}o={owner}"),
            "-f",
            format!("{key}n={name}"),
            "-F",
            format!("{key}i={number}"),
        ]);
    }
    Ok(github::read(args, aged(repo, KEEP_MAX_SECONDS)).await?.stdout)
}

/// The node ID of one of them. A pull request has none here: it cannot be a parent or a sub-issue.
fn id_of<'a>(answer: &'a Value, (repo, number): (&str, u32)) -> Result<&'a str, PluginError> {
    let node = &answer["issueOrPullRequest"];
    if node["__typename"] == "PullRequest" {
        return Err(PluginError::user(format!(
            "#{number} は Pull request です。親と sub-issue にできるのは Issue だけです。"
        )));
    }
    filled(&node["id"]).ok_or_else(|| PluginError::user(format!("{repo} に #{number} はありません。")))
}
