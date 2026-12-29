// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The changes the conversation shows between the comments: labels and assignees put on and taken off, closed, reopened
//! and merged.

use gasho_plugin::gh::{CloseReason, filled, label_color, login, text};
use gasho_plugin::js;
use serde_json::Value;

use super::Answer;
use crate::core::{ItemRead, failed};
use crate::gh::{graphql_of, map, nodes};

macro_rules! types {
    () => {
        "LABELED_EVENT, UNLABELED_EVENT, ASSIGNED_EVENT, UNASSIGNED_EVENT, CLOSED_EVENT, REOPENED_EVENT"
    };
}
macro_rules! label {
    () => {
        "createdAt actor { login } label { name color }"
    };
}
macro_rules! assignee {
    () => {
        "createdAt actor { login } assignee { ... on Actor { login } }"
    };
}
macro_rules! event_nodes {
    () => {
        concat!(
            "__typename ... on LabeledEvent { ",
            label!(),
            " } ... on UnlabeledEvent { ",
            label!(),
            " } ... on AssignedEvent { ",
            assignee!(),
            " } ... on UnassignedEvent { ",
            assignee!(),
            " } ... on ClosedEvent { createdAt actor { login } stateReason } ... on ReopenedEvent { createdAt actor { login } }"
        )
    };
}
/// The latest 100 changes. Issues and pull requests name their kinds of timeline items apart, and only pull requests
/// merge: GitHub refuses the whole query when an issue's part names a merge.
const QUERY: &str = concat!(
    "query($owner: String!, $name: String!, $number: Int!) { repository(owner: $owner, name: $name) { issueOrPullRequest(number: $number) { ... on Issue { timelineItems(last: 100, itemTypes: [",
    types!(),
    "]) { nodes { ",
    event_nodes!(),
    " } } } ... on PullRequest { timelineItems(last: 100, itemTypes: [",
    types!(),
    ", MERGED_EVENT]) { nodes { ",
    event_nodes!(),
    " ... on MergedEvent { createdAt actor { login } } } } } } } }"
);

/// How far apart a merge and the close it comes with may be.
const MERGE_CLOSE_MS: u64 = 60_000;

/// { repo, number, fresh? } → GitHubEvent[], oldest first. One GraphQL query (1 point), read when the conversation shows,
/// not in the background.
pub async fn events(p: &Value) -> Answer {
    let item = ItemRead::of(p)?;
    let answer = item.json(graphql_of(item.repo, QUERY, item.number)).await;
    let answer = answer.map_err(failed(&format!("read the events of #{}", item.number)))?;
    Ok(parse(
        &answer["data"]["repository"]["issueOrPullRequest"]["timelineItems"],
    ))
}

struct Event {
    kind: &'static str,
    at: Option<i64>,
    json: Value,
}

fn event(n: &Value) -> Option<Event> {
    let kind = match text(&n["__typename"])? {
        "LabeledEvent" => "labeled",
        "UnlabeledEvent" => "unlabeled",
        "AssignedEvent" => "assigned",
        "UnassignedEvent" => "unassigned",
        "ClosedEvent" => "closed",
        "ReopenedEvent" => "reopened",
        "MergedEvent" => "merged",
        _ => return None,
    };
    let at = filled(&n["createdAt"])?;
    let (mut label, mut assignee, mut reason) = (None, None, None);
    match kind {
        "labeled" | "unlabeled" => {
            let name = filled(&n["label"]["name"])?;
            let color = label_color(&n["label"]["color"]).map(Into::into);
            label = Some(map([("name", Some(name.into())), ("color", color)]).into());
        }
        "assigned" | "unassigned" => assignee = login(&n["assignee"]).filter(|a| !a.is_empty()).map(Into::into),
        "closed" => reason = CloseReason::of(&n["stateReason"]).map(|r| r.as_str().into()),
        _ => {}
    }
    let actor = login(&n["actor"]).filter(|a| !a.is_empty());
    let json = map([
        ("type", Some(kind.into())),
        ("at", Some(at.into())),
        ("actor", actor.map(Into::into)),
        ("label", label),
        ("assignee", assignee),
        ("stateReason", reason),
    ]);
    Some(Event {
        kind,
        at: js::time(at),
        json: json.into(),
    })
}

fn parse(timeline: &Value) -> Value {
    let events: Vec<Event> = nodes(timeline).iter().filter_map(event).collect();
    // A merge closes the pull request too, up to a second before or after it; the merge says it. A merged one is never
    // reopened after, so the close of the merge is one near it that no reopen comes after.
    let merges: Vec<i64> = events
        .iter()
        .filter(|e| e.kind == "merged")
        .filter_map(|e| e.at)
        .collect();
    let reopened = events.iter().rposition(|e| e.kind == "reopened");
    let of_merge = |i: usize, e: &Event| {
        let near = |at: i64| merges.iter().any(|m| at.abs_diff(*m) <= MERGE_CLOSE_MS);
        e.kind == "closed" && e.at.is_some_and(near) && reopened.is_none_or(|r| r < i)
    };
    let shown: Vec<bool> = events.iter().enumerate().map(|(i, e)| !of_merge(i, e)).collect();
    let shown = events.into_iter().zip(shown).filter(|(_, shown)| *shown);
    shown.map(|(e, _)| e.json).collect()
}
