// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The card over a #number in the conversation, as GitHub's hovercard.

use gasho_plugin::daemon::github;
use gasho_plugin::gh::{list, login, number_or_text_arg, repo_arg, text};
use gasho_plugin::js;
use serde_json::{Value, json};

use super::Answer;
use crate::core::{aged, allowing_not_found, failed, max_age};
use crate::gh::{Summary, graphql_of, labels};

/// The start of the body, in characters: more than a card shows in its 3 lines.
const EXCERPT_MAX: usize = 300;

macro_rules! fields {
    () => {
        "number title state url createdAt bodyText viewerDidAuthor labels(first: 20) { nodes { name color } } assignees(first: 20) { nodes { login } } comments(last: 100) { nodes { viewerDidAuthor } }"
    };
}
const QUERY: &str = concat!(
    "query($owner: String!, $name: String!, $number: Int!) { viewer { login } repository(owner: $owner, name: $name) { issueOrPullRequest(number: $number) { __typename ... on Issue { ",
    fields!(),
    " stateReason } ... on PullRequest { ",
    fields!(),
    " isDraft } } } }"
);

/// { repo, number, fresh? } → ItemCard, or null when GitHub does not have it. One GraphQL query (1 point).
pub async fn card(p: &Value) -> Answer {
    let repo = repo_arg(&p["repo"])?;
    let number = number_or_text_arg(&p["number"])?;
    let read = github::read(graphql_of(repo, QUERY, number), aged(repo, max_age(p))).await;
    let answer = allowing_not_found(read).map_err(failed(&format!("read the card of #{number}")))?;
    Ok(parse(&answer["data"]).unwrap_or_default())
}

/// The start of a body as plain text on one line.
fn excerpt(body: &str) -> String {
    let words: Vec<&str> = body.split(js::is_space).filter(|w| !w.is_empty()).collect();
    let line = words.join(" ");
    match line.char_indices().nth(EXCERPT_MAX) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line,
    }
}

fn parse(data: &Value) -> Option<Value> {
    let raw = &data["repository"]["issueOrPullRequest"];
    let mut card = Value::from(Summary::of(raw)?.json());
    let nodes = |key: &str| list(&raw[key]["nodes"]);
    // By gh's login for the assignees, by GitHub for the rest.
    let me = login(&data["viewer"]);
    let wrote = |v: &Value| v["viewerDidAuthor"] == true;
    card["createdAt"] = text(&raw["createdAt"]).unwrap_or_default().into();
    card["excerpt"] = excerpt(text(&raw["bodyText"]).unwrap_or_default()).into();
    card["labels"] = labels(&raw["labels"]["nodes"]);
    card["assigned"] = json!(me.is_some() && nodes("assignees").iter().any(|a| login(a) == me));
    card["authored"] = wrote(raw).into();
    card["commented"] = nodes("comments").iter().any(wrote).into();
    Some(card)
}
