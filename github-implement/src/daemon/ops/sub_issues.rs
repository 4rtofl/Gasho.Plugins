// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! An issue's parent and its sub-issues, which `gh issue view --json` has no fields for.

use gasho_plugin::gh::{CloseReason, State, filled, github_url, json_num, num, text};
use serde_json::Value;

use super::Answer;
use crate::core::{ItemRead, failed};
use crate::gh::{graphql_of, issue_state, map, nodes};

macro_rules! issue {
    () => {
        "number title state stateReason url repository { nameWithOwner }"
    };
}
/// GitHub lets an issue have 100 sub-issues, so the first 100 are all of them.
const QUERY: &str = concat!(
    "query($owner: String!, $name: String!, $number: Int!) { repository(owner: $owner, name: $name) { issue(number: $number) { parent { ",
    issue!(),
    " } subIssues(first: 100) { nodes { ",
    issue!(),
    " } } } } }"
);

/// { repo, number, fresh? } → SubIssues, in GitHub's order. One GraphQL query (1 point), read when the issue's screen
/// shows, not in the background.
pub async fn sub_issues(p: &Value) -> Answer {
    let item = ItemRead::of(p)?;
    let answer = item.json(graphql_of(item.repo, QUERY, item.number)).await;
    let answer = answer.map_err(failed(&format!("read the sub-issues of #{}", item.number)))?;
    let issue = &answer["data"]["repository"]["issue"];
    let children = nodes(&issue["subIssues"]).iter().filter_map(related).collect();
    Ok(map([("parent", related(&issue["parent"])), ("children", Some(children))]).into())
}

/// An issue that is the parent or a sub-issue of another, maybe of another repository.
fn related(n: &Value) -> Option<Value> {
    let state = issue_state(&n["state"]);
    let reason = (state == State::Closed).then(|| CloseReason::of(&n["stateReason"]).unwrap_or(CloseReason::Completed));
    let issue = map([
        ("repo", Some(filled(&n["repository"]["nameWithOwner"])?.into())),
        ("number", Some(json_num(num(&n["number"])?))),
        ("title", Some(text(&n["title"])?.into())),
        ("state", Some(state.as_str().into())),
        ("stateReason", reason.map(|r| r.as_str().into())),
        ("url", Some(github_url(&n["url"])?.into())),
    ]);
    Some(issue.into())
}
