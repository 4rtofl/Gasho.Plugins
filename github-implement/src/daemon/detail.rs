// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! One issue or pull request: what `gh issue view` and `gh pr view --json` are asked for and what the screen takes of
//! their answers.

use std::collections::BTreeMap;

use gasho_plugin::gh::{
    self, CheckState, CloseReason, Decision, ReviewState, State, filled, github_url, json_num, latest, list, login,
    num, text,
};
use serde_json::{Map, Value, json};

use crate::gh::{Kind, graphql_of, labels, map};

const CORE_ISSUES: [&str; 12] = [
    "number",
    "title",
    "url",
    "state",
    "stateReason",
    "author",
    "createdAt",
    "updatedAt",
    "closedAt",
    "labels",
    "assignees",
    "body",
];
const CORE_PULLS: [&str; 19] = [
    "number",
    "title",
    "url",
    "state",
    "author",
    "createdAt",
    "updatedAt",
    "closedAt",
    "mergedAt",
    "labels",
    "assignees",
    "body",
    "isDraft",
    "headRefName",
    "baseRefName",
    "reviewDecision",
    "additions",
    "deletions",
    "changedFiles",
];
/// The fields an item can be shown without: what they show is then left out.
const MORE_ISSUES: [&str; 3] = ["comments", "milestone", "isPinned"];
const MORE_PULLS: [&str; 7] = [
    "statusCheckRollup",
    "comments",
    "commits",
    "headRefOid",
    "milestone",
    "reviewRequests",
    "reviews",
];

/// The comments sent, at most: the latest ones.
const COMMENTS_MAX: usize = 200;
/// The commits gh reads of a pull request, the oldest ones.
pub const GH_COMMITS: usize = 100;
/// What the read of one item may come to as JSON. The Gasho server closes the working server's connection on a message
/// past 16 MB, and the screen asks again while it shows: past this, the oldest comments and reviews are left out.
const DETAIL_MAX_BYTES: usize = 8 * 1024 * 1024;

fn fields_of(kind: Kind) -> (&'static [&'static str], &'static [&'static str]) {
    match kind {
        Kind::Issues => (&CORE_ISSUES, &MORE_ISSUES),
        Kind::Pulls => (&CORE_PULLS, &MORE_PULLS),
    }
}

/// The fields of `--json`, without the ones an older gh (Debian 13's 2.46) said it does not know.
pub fn fields(kind: Kind, unknown: &[String]) -> Vec<&'static str> {
    let (core, more) = fields_of(kind);
    let all = core.iter().chain(more).copied();
    all.filter(|f| !unknown.iter().any(|u| u == f)).collect()
}

/// Whether an item can be shown without a field that gh does not know.
pub fn is_droppable(kind: Kind, field: &str) -> bool {
    field == "stateReason" || fields_of(kind).1.contains(&field)
}

/// Whether an item's URL is a pull request's.
pub fn is_pull_url(url: &str) -> bool {
    url.rsplit_once('/').is_some_and(|(page, number)| {
        page.ends_with("/pull") && !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
    })
}

/// The answer of gh as an item; None when it is not one.
pub fn parse(raw: &Value, kind: Kind) -> Option<Map<String, Value>> {
    let number = num(&raw["number"])?;
    let title = text(&raw["title"])?;
    let url = github_url(&raw["url"])?;
    let there = |key: &str| filled(&raw[key]).map(Value::from);
    let or_empty = |key: &str| Some(text(&raw[key]).unwrap_or_default().into());
    let state = State::of(&raw["state"]);
    let author = filled(&raw["author"]["login"]);
    let assignees = list(&raw["assignees"]).iter();
    let mut item = map([
        ("kind", Some(kind.as_str().into())),
        ("number", Some(json_num(number))),
        ("title", Some(title.into())),
        ("url", Some(url.into())),
        ("author", author.map(Into::into)),
        ("createdAt", or_empty("createdAt")),
        ("updatedAt", or_empty("updatedAt")),
        ("labels", Some(labels(&raw["labels"]))),
        ("state", Some(state.as_str().into())),
        (
            "stateReason",
            CloseReason::of(&raw["stateReason"])
                .filter(|_| state == State::Closed)
                .map(|r| r.as_str().into()),
        ),
        ("closedAt", there("closedAt")),
        ("mergedAt", there("mergedAt")),
        (
            "assignees",
            Some(assignees.filter_map(login).filter(|l| !l.is_empty()).collect()),
        ),
        // Never cut: the edit box starts from it, and saving a cut one would overwrite the rest on GitHub.
        ("body", or_empty("body")),
        ("milestone", milestone(&raw["milestone"])),
    ]);
    comments(&raw["comments"], &mut item);
    match kind {
        Kind::Issues => {
            if raw["isPinned"] == true {
                item.insert("pinned".into(), true.into());
            }
        }
        Kind::Pulls => {
            let count = |key: &str| num(&raw[key]).map(json_num);
            item.extend(map([
                ("draft", (raw["isDraft"] == true).then(|| true.into())),
                ("head", there("headRefName")),
                ("base", there("baseRefName")),
                (
                    "review",
                    Decision::of(&raw["reviewDecision"]).map(|d| d.as_str().into()),
                ),
                ("additions", count("additions")),
                ("deletions", count("deletions")),
                ("changedFiles", count("changedFiles")),
                ("checksFinishedAt", Some(checks_finished(&raw["statusCheckRollup"]))),
                ("checks", Some(checks(&raw["statusCheckRollup"]))),
                ("commits", Some(commits(&raw["commits"]))),
                ("headOid", head_oid(&raw["headRefOid"])),
                ("reviewers", Some(reviewers(raw, author, owner_of(url)))),
                ("reviews", Some(reviews(&raw["reviews"]))),
            ]));
        }
    }
    Some(fit(item, DETAIL_MAX_BYTES))
}

fn owner_of(url: &str) -> &str {
    let path = url.strip_prefix("https://github.com/");
    path.and_then(|p| p.split_once('/')).map_or("", |(owner, _)| owner)
}

// ---- what its conversation, checks and side are made of ----

/// The comments, oldest first; when there are many, the latest ones and how many older ones there are.
fn comments(raw: &Value, item: &mut Map<String, Value>) {
    let (sent, left_out) = latest(gh::comments(raw), COMMENTS_MAX);
    let sent = sent.into_iter().map(|c| {
        Value::from(map([
            ("author", c.author.map(Into::into)),
            ("createdAt", Some(c.created_at.into())),
            ("body", Some(c.body.into())),
            ("url", c.url.map(Into::into)),
            ("minimized", c.minimized.then(|| true.into())),
        ]))
    });
    item.insert("comments".into(), sent.collect());
    if left_out > 0 {
        item.insert("commentsLeftOut".into(), left_out.into());
    }
}

/// The reviews, also those that only hold comments on lines of the code.
fn reviews(raw: &Value) -> Value {
    let reviews = gh::reviews(raw).into_iter().map(|r| {
        Value::from(map([
            ("id", r.id.map(Into::into)),
            ("author", r.author.map(Into::into)),
            ("submittedAt", Some(r.submitted_at.into())),
            ("state", Some(r.state.as_str().into())),
            ("body", Some(r.body.into())),
        ]))
    });
    reviews.collect()
}

/// A milestone as gh (dueOn) or GitHub's REST API (due_on) gives it.
pub fn milestone(raw: &Value) -> Option<Value> {
    let due_on = text(&raw["dueOn"]).or_else(|| text(&raw["due_on"]));
    Some(
        map([
            ("number", Some(json_num(num(&raw["number"])?))),
            ("title", Some(filled(&raw["title"])?.into())),
            ("dueOn", due_on.filter(|d| !d.is_empty()).map(Into::into)),
        ])
        .into(),
    )
}

/// The commit at the head of a pull request: what the removal of a merged worktree takes as pushed.
fn head_oid(raw: &Value) -> Option<Value> {
    let is_oid = |o: &&str| (40..=64).contains(&o.len()) && o.bytes().all(|b| b.is_ascii_hexdigit());
    text(raw).filter(is_oid).map(|o| o.to_ascii_lowercase().into())
}

/// The commits, oldest first: at most [`GH_COMMITS`], as gh gives them.
fn commits(raw: &Value) -> Value {
    let is_oid = |o: &&str| o.len() == 40 && o.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    let commits = list(raw).iter().filter_map(|c| {
        let first = &c["authors"][0];
        let author = filled(&first["login"]).or_else(|| filled(&first["name"]));
        Some(Value::from(map([
            ("oid", Some(text(&c["oid"]).filter(is_oid)?.into())),
            ("headline", Some(text(&c["messageHeadline"]).unwrap_or_default().into())),
            ("author", author.map(Into::into)),
            (
                "committedAt",
                Some(text(&c["committedDate"]).unwrap_or_default().into()),
            ),
        ])))
    });
    commits.collect()
}

/// The gh arguments that read how many commits the pull request has (1 point).
pub fn commits_count_args(repo: &str, number: u32) -> Vec<String> {
    graphql_of(
        repo,
        "query($owner: String!, $name: String!, $number: Int!) { repository(owner: $owner, name: $name) { pullRequest(number: $number) { commits { totalCount } } } }",
        number,
    )
}

pub fn commits_count(answer: &Value) -> Option<Value> {
    num(&answer["data"]["repository"]["pullRequest"]["commits"]["totalCount"]).map(json_num)
}

/// When the checks and statuses of the latest commit finished: a status's time once it has a result (a new status takes
/// the place of the old one), or a check run's end.
fn checks_finished(rollup: &Value) -> Value {
    let is = |v: &Value, words: &[&str]| text(v).is_some_and(|s| words.iter().any(|w| s.eq_ignore_ascii_case(w)));
    let finished = list(rollup).iter().filter_map(|c| {
        let (done, at) = if filled(&c["state"]).is_some() {
            (is(&c["state"], &["SUCCESS", "FAILURE", "ERROR"]), &c["startedAt"])
        } else {
            // One that has not finished has completedAt "0001-01-01T00:00:00Z".
            (is(&c["status"], &["COMPLETED"]), &c["completedAt"])
        };
        filled(at).filter(|_| done)
    });
    finished.collect()
}

/// The checks and statuses of the latest commit, those of GitHub Actions with their run and job, whose log the screen
/// reads and whose run it runs again.
fn checks(rollup: &Value) -> Value {
    let checks = gh::checks(rollup).into_iter().map(|c| {
        let of = c.url.as_deref().and_then(actions_job);
        Value::from(map([
            ("name", Some(c.name.into())),
            ("state", Some(CheckState::as_str(c.state).into())),
            ("run", of.map(|(run, _)| run.into())),
            ("job", of.map(|(_, job)| job.into())),
            ("url", c.url.map(Into::into)),
        ]))
    });
    checks.collect()
}

/// The run and the job of a check of GitHub Actions, from its link
/// (https://github.com/<owner>/<name>/actions/runs/<run>/job/<job>); other checks have none.
fn actions_job(url: &str) -> Option<(u64, u64)> {
    let mut parts = url.strip_prefix("https://github.com/")?.splitn(7, '/');
    let mut next = || parts.next().filter(|p| !p.is_empty());
    let (_owner, _name) = (next()?, next()?);
    if (next()?, next()?) != ("actions", "runs") {
        return None;
    }
    let id = |digits: &str| {
        let right = (1..=15).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit());
        right.then(|| digits.parse().ok())?
    };
    let run = id(next()?)?;
    let job = next().filter(|word| *word == "job").and_then(|_| parts.next())?;
    Some((run, id(job.split(['/', '?', '#']).next()?)?))
}

/// The reviewers and where each stands, as GitHub's sidebar shows it: the ones asked for a review and not yet answered
/// (GitHub drops a request when they review, and has it again when they are asked again), then the ones who reviewed,
/// with what they decided last: a review that only comments does not take back an approval or a request for changes. The
/// author's own reviews are left out; pending ones are not sent yet.
fn reviewers(raw: &Value, author: Option<&str>, owner: &str) -> Value {
    let mut all: Vec<Value> = Vec::new();
    let mut asked: Vec<String> = Vec::new();
    for r in list(&raw["reviewRequests"]) {
        if text(&r["__typename"]) == Some("Team") {
            // gh gives a team's slug as org/slug; the team is always of the repository's owner.
            if let Some(slug) = filled(&r["slug"]) {
                let name = if slug.contains('/') {
                    slug.to_owned()
                } else {
                    format!("{owner}/{slug}")
                };
                all.push(json!({ "name": name, "team": true, "state": "requested" }));
                asked.push(name);
            }
        } else if let Some(name) = filled(&r["login"]) {
            all.push(json!({ "name": name, "state": "requested" }));
            asked.push(name.into());
        }
    }
    let mut reviews: Vec<&Value> = list(&raw["reviews"]).iter().collect();
    reviews.retain(|r| filled(&r["submittedAt"]).is_some());
    reviews.sort_by_key(|r| text(&r["submittedAt"]));
    // By login: their place among the reviewers, and what they decided.
    let mut last: BTreeMap<&str, (usize, Option<ReviewState>)> = BTreeMap::new();
    for r in reviews {
        let Some(who) = filled(&r["author"]["login"]) else {
            continue;
        };
        if Some(who) == author || asked.iter().any(|a| a == who) {
            continue;
        }
        let state = match ReviewState::of(&r["state"]) {
            Some(ReviewState::Pending) | None => continue,
            Some(ReviewState::Commented) => None,
            decided => decided,
        };
        let place = last.len();
        let (_, decided) = last.entry(who).or_insert((place, None));
        *decided = state.or(*decided);
    }
    let mut reviewed: Vec<_> = last.into_iter().collect();
    reviewed.sort_by_key(|(_, (place, _))| *place);
    all.extend(reviewed.into_iter().map(|(name, (_, decided))| {
        let state = decided.unwrap_or(ReviewState::Commented);
        json!({ "name": name, "state": state.as_str() })
    }));
    all.into()
}

// ---- its size ----

fn json_len(v: &impl serde::Serialize) -> usize {
    serde_json::to_string(v).map_or(0, |t| t.len())
}

/// `item` in at most `max` bytes of JSON: without its oldest comments and reviews when it is larger, and with how many
/// were left out.
fn fit(mut item: Map<String, Value>, max: usize) -> Map<String, Value> {
    let size = json_len(&item);
    if size <= max {
        return item;
    }
    const TEXTS: [(&str, &str, &str); 2] = [
        ("comments", "createdAt", "commentsLeftOut"),
        ("reviews", "submittedAt", "reviewsLeftOut"),
    ];
    let mut texts: Vec<(&str, usize, usize, usize)> = Vec::new();
    for (of, (key, at, _)) in TEXTS.iter().enumerate() {
        let all = item.get(*key).map_or(&[][..], list);
        // With the comma between it and the next.
        texts.extend(
            all.iter()
                .enumerate()
                .map(|(i, t)| (text(&t[*at]).unwrap_or_default(), of, i, json_len(t) + 1)),
        );
    }
    texts.sort_by_key(|(at, ..)| *at);
    let mut out: [Vec<usize>; 2] = Default::default();
    let mut left = size;
    for (_, of, i, bytes) in texts {
        if left <= max {
            break;
        }
        out[of].push(i);
        left = left.saturating_sub(bytes);
    }
    for ((key, _, left_out), out) in TEXTS.iter().zip(&out).filter(|(_, out)| !out.is_empty()) {
        if let Some(Value::Array(all)) = item.get_mut(*key) {
            let mut i = 0;
            all.retain(|_| {
                i += 1;
                !out.contains(&(i - 1))
            });
        }
        let before = item.get(*left_out).and_then(Value::as_u64).unwrap_or(0);
        item.insert((*left_out).into(), (before + out.len() as u64).into());
    }
    item
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_too_large_for_one_message_leaves_out_the_oldest_comments_and_reviews() {
        let at = |minute: u32| format!("2026-11-18T00:0{minute}:00Z");
        let comments = [1, 3, 5, 7].map(|m| json!({ "createdAt": at(m), "body": "あ".repeat(100) }));
        let reviews = [2, 6].map(|m| json!({ "submittedAt": at(m), "state": "commented", "body": "い".repeat(100) }));
        let item = json!({
            "number": 1,
            "comments": comments,
            "commentsLeftOut": 2,
            "reviews": reviews,
        });
        let Value::Object(item) = item else { unreachable!() };
        assert_eq!(fit(item.clone(), 1_000_000), item);
        let max = json_len(&item) - 900;
        let fit = fit(item, max);
        assert!(json_len(&fit) <= max);
        // 1, 2 and 3 are the oldest: 2 comments and 1 review, on top of the comments already left out.
        let times = |key: &str, of: &str| list(&fit[key]).iter().map(|t| t[of].clone()).collect::<Vec<_>>();
        assert_eq!(times("comments", "createdAt"), [at(5), at(7)]);
        assert_eq!(times("reviews", "submittedAt"), [at(6)]);
        assert_eq!(
            (&fit["commentsLeftOut"], &fit["reviewsLeftOut"]),
            (&json!(4), &json!(1))
        );
    }

    #[test]
    fn the_run_and_the_job_are_those_of_a_link_to_a_job_of_github_actions() {
        let of = |rest: &str| actions_job(&format!("https://github.com/o/r/actions/runs/{rest}"));
        for rest in ["12/job/34", "12/job/34?pr=1", "12/job/34#step:1", "12/job/34/x"] {
            assert_eq!(of(rest), Some((12, 34)), "{rest}");
        }
        for rest in [
            "12",
            "12/job/",
            "12/job/34x",
            "x/job/34",
            "12/jobs/34",
            "1234567890123456/job/1",
            "/12/job/34",
        ] {
            assert_eq!(of(rest), None, "{rest}");
        }
        assert_eq!(actions_job("https://example.com/o/r/actions/runs/12/job/34"), None);
        assert_eq!(actions_job("https://github.com/o/actions/runs/12/job/34"), None);
    }
}
