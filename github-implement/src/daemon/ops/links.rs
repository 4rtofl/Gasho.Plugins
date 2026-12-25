// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What a pull request closes when it is merged, and what closes an issue (GitHub's "Development").

use gasho_plugin::gh::{CloseReason, State, filled, github_url, json_num, num, repo_arg, text};
use gasho_plugin::js;
use serde_json::{Map, Value, json};

use super::Answer;
use crate::core::{ItemRead, failed};
use crate::gh::{Kind, graphql_of, issue_state, map, nodes};

macro_rules! query {
    ($($item:expr),*) => {
        concat!(
            "query($owner: String!, $name: String!, $number: Int!) { repository(owner: $owner, name: $name) { issueOrPullRequest(number: $number) { ",
            $($item),*,
            " } } }"
        )
    };
}
macro_rules! issue {
    () => {
        "number title state stateReason url repository { nameWithOwner }"
    };
}
/// The issues a pull request closes are read twice, those linked by hand and those by its words, to tell them apart.
const OF_PULL: &str = query!(
    "... on PullRequest { manual: closingIssuesReferences(first: 25, userLinkedOnly: true) { nodes { ",
    issue!(),
    " } } keyword: closingIssuesReferences(first: 25, excludeUserLinked: true) { nodes { ",
    issue!(),
    " } } } } open: issues(first: 100, states: OPEN, orderBy: {field: UPDATED_AT, direction: DESC}) { nodes { number title }"
);
const OF_ISSUE: &str = query!(
    "... on Issue { closedByPullRequestsReferences(first: 25, includeClosedPrs: true) { nodes { number title state isDraft url repository { nameWithOwner } } } }"
);

/// { repo, kind, number, fresh? } → ItemLinks: `closes` of a pull request, with the repository's open issues it could be
/// linked to (`open`), or `closedBy` of an issue, closed ones too. One GraphQL query (1 or 2 points), read when the screen
/// shows, not in the background.
pub async fn links(p: &Value) -> Answer {
    repo_arg(&p["repo"])?;
    let kind = Kind::arg(&p["kind"])?;
    let item = ItemRead::of(p)?;
    let query = match kind {
        Kind::Pulls => OF_PULL,
        Kind::Issues => OF_ISSUE,
    };
    let answer = item.json(graphql_of(item.repo, query, item.number)).await;
    let answer = answer.map_err(failed(&format!("read the links of #{}", item.number)))?;
    let repository = &answer["data"]["repository"];
    let linked = &repository["issueOrPullRequest"];
    Ok(match kind {
        Kind::Issues => {
            let pulls = nodes(&linked["closedByPullRequestsReferences"]).iter();
            json!({ "closedBy": pulls.filter_map(|n| pull(n, item.repo)).collect::<Value>() })
        }
        Kind::Pulls => json!({ "closes": closes(linked, item.repo), "open": open(&repository["open"]) }),
    })
}

/// What tells a link: its repository, when it is another than `repo`, and its number.
fn key<'a>(n: &'a Value, repo: &str) -> Option<(Option<&'a str>, f64)> {
    let of = filled(&n["repository"]["nameWithOwner"]);
    Some((of.filter(|of| !of.eq_ignore_ascii_case(repo)), num(&n["number"])?))
}

/// The fields every link has; None when it is not one.
fn link(n: &Value, repo: &str) -> Option<Map<String, Value>> {
    let (of, number) = key(n, repo)?;
    Some(map([
        ("number", Some(json_num(number))),
        ("title", Some(text(&n["title"])?.into())),
        ("url", Some(github_url(&n["url"])?.into())),
        ("repo", of.map(Into::into)),
    ]))
}

fn pull(n: &Value, repo: &str) -> Option<Value> {
    let mut link = link(n, repo)?;
    link.insert("state".into(), State::of(&n["state"]).as_str().into());
    if n["isDraft"] == true {
        link.insert("draft".into(), true.into());
    }
    Some(link.into())
}

/// The issues a pull request closes, this repository's first. `manual`: linked by hand, so it can be taken off;
/// `keyword`: by the body or a commit ("Closes #12"), so it comes off only by changing them.
fn closes(linked: &Value, repo: &str) -> Value {
    // By the repository, when it is another, and the number.
    let mut closes: Vec<(_, Map<String, Value>)> = Vec::new();
    for how in ["manual", "keyword"] {
        for n in nodes(&linked[how]) {
            let (Some((of, number)), Some(mut link)) = (key(n, repo), link(n, repo)) else {
                continue;
            };
            let key = (of.unwrap_or_default(), number);
            let i = closes.iter().position(|(k, _)| *k == key).unwrap_or_else(|| {
                link.insert("state".into(), issue_state(&n["state"]).as_str().into());
                if let Some(reason) = CloseReason::of(&n["stateReason"]) {
                    link.insert("stateReason".into(), reason.as_str().into());
                }
                link.insert("manual".into(), false.into());
                link.insert("keyword".into(), false.into());
                closes.push((key, link));
                closes.len() - 1
            });
            closes[i].1.insert(how.into(), true.into());
        }
    }
    closes.sort_by(|((a, m), _), ((b, n), _)| js::locale_compare(a, b).then(m.total_cmp(n)));
    closes.into_iter().map(|(_, link)| Value::from(link)).collect()
}

fn open(issues: &Value) -> Value {
    let issues = nodes(issues).iter();
    let issues =
        issues.filter_map(|n| Some(json!({ "number": json_num(num(&n["number"])?), "title": text(&n["title"])? })));
    issues.collect()
}
