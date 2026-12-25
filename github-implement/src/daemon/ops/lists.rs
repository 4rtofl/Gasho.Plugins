// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The lists the pickers of an item's screen offer: branches, people, labels, milestones and repositories.

use gasho_plugin::daemon::github::ReadOptions;
use gasho_plugin::futures::future::join3;
use gasho_plugin::gh::{list, login, num, repo_arg, text};
use gasho_plugin::js;
use serde_json::{Value, json};

use super::Answer;
use crate::args;
use crate::core::{KEEP_MAX_SECONDS, aged, failed, keep_seconds, max_age, read_json};
use crate::detail;
use crate::gh::{self, graphql, is_any, map, nodes, text_arg};

/// GitHub's answer to `query`, whose variable `$filter` is what is typed.
async fn search(repo: &str, query: &str, filter: &str, what: &str) -> Answer {
    let mut args = graphql(repo, query);
    args.extend(args!["-f", format!("filter={}", js::trim(filter))]);
    let answer = read_json(args, aged(repo, keep_seconds()))
        .await
        .map_err(failed(what))?;
    Ok(answer["data"]["repository"].clone())
}

const BRANCHES: &str = "query($owner: String!, $name: String!, $filter: String!) { repository(owner: $owner, name: $name) { refs(refPrefix: \"refs/heads/\", query: $filter, first: 30, orderBy: {field: ALPHABETICAL, direction: ASC}) { nodes { name } pageInfo { hasNextPage } } } }";

/// The repository's branches whose names have `query` in them, by name, for picking a pull request's base:
/// { repo, query? } → { names: string[], more: boolean }. GitHub narrows them, so a repository with many branches finds
/// any of them.
pub async fn branches(p: &Value) -> Answer {
    let repo = repo_arg(&p["repo"])?;
    let query = match p.get("query") {
        Some(query) => text_arg(query, "ブランチの名前", 250)?,
        None => "",
    };
    let found = &search(repo, BRANCHES, query, "read the branches").await?["refs"];
    let names: Vec<&str> = nodes(found).iter().filter_map(|n| text(&n["name"])).collect();
    Ok(json!({ "names": names, "more": found["pageInfo"]["hasNextPage"] == true }))
}

const ASSIGNABLE: &str = "query($owner: String!, $name: String!, $filter: String!) { repository(owner: $owner, name: $name) { assignableUsers(query: $filter, first: 50) { totalCount nodes { login } } } }";

/// The people who can be assigned (and asked for reviews) found by `query`, for the pickers when the repository has more
/// of them than "meta" reads: { repo, query } → FoundAssignable. GitHub finds those whose login or name starts with it, so
/// the pickers also narrow what "meta" read. One GraphQL query (1 point).
pub async fn assignable(p: &Value) -> Answer {
    let repo = repo_arg(&p["repo"])?;
    let query = text_arg(&p["query"], "名前", 100)?;
    let found = &search(repo, ASSIGNABLE, query, "search the people who can be assigned").await?["assignableUsers"];
    let logins: Vec<&str> = nodes(found).iter().filter_map(login).collect();
    Ok(json!({ "logins": logins, "more": has_more(found, logins.len()) }))
}

const LABELS: &str = "query($owner: String!, $name: String!, $filter: String!) { repository(owner: $owner, name: $name) { labels(query: $filter, first: 50, orderBy: {field: NAME, direction: ASC}) { totalCount nodes { name color } } } }";

/// The repository's labels found by `query`, for the pickers when the repository has more labels than "meta" reads:
/// { repo, query } → FoundLabels. GitHub finds those with a word that starts with it ("en" finds "enhancement", "e" and
/// "ment" nothing), so the pickers also narrow what "meta" read. One GraphQL query (1 point).
pub async fn labels(p: &Value) -> Answer {
    let repo = repo_arg(&p["repo"])?;
    let query = text_arg(&p["query"], "ラベルの名前", 100)?;
    let found = &search(repo, LABELS, query, "search the labels").await?["labels"];
    let labels = gh::labels(&found["nodes"]);
    let more = has_more(found, list(&labels).len());
    Ok(json!({ "labels": labels, "more": more }))
}

/// GitHub found more than the `n` it gave.
fn has_more(found: &Value, n: usize) -> bool {
    num(&found["totalCount"]).unwrap_or(0.0) > n as f64
}

/// The repository's open milestones, the nearest due first and those without a due date last: { repo, fresh? } →
/// GitHubMilestone[].
pub async fn milestones(p: &Value) -> Answer {
    let repo = repo_arg(&p["repo"])?;
    let args = args![
        "api",
        format!("repos/{repo}/milestones?state=open&sort=due_on&direction=asc&per_page=100"),
    ];
    let read = read_json(args, aged(repo, max_age(p))).await;
    let read = read.map_err(failed("read the milestones"))?;
    let mut milestones: Vec<Value> = list(&read).iter().filter_map(detail::milestone).collect();
    // GitHub puts the ones without a due date first.
    milestones.sort_by_key(|m| m.get("dueOn").is_none());
    Ok(milestones.into())
}

/// The options of a read that changes seldom.
fn kept_longest() -> ReadOptions {
    ReadOptions {
        max_age_seconds: Some(KEEP_MAX_SECONDS as u32),
        ..ReadOptions::default()
    }
}

/// What "meta" reads, at most: a repository with as many may have more, which the pickers find by name.
const LABELS_MAX: usize = 200;
const ASSIGNABLE_MAX: usize = 100;

/// The repository's labels and the people who can be assigned, and gh's own login: { repo } → RepoMeta.
pub async fn meta(p: &Value) -> Answer {
    let repo = repo_arg(&p["repo"])?;
    let read = |args: Vec<String>| read_json(args, kept_longest());
    let (labels, people, me) = join3(
        read(args![
            "label",
            "list",
            "--repo",
            repo,
            "--limit",
            LABELS_MAX,
            "--json",
            "name,color"
        ]),
        read(args![
            "api",
            format!("repos/{repo}/assignees?per_page={ASSIGNABLE_MAX}")
        ]),
        read(args!["api", "user"]),
    )
    .await;
    let failed = failed("read labels and assignees");
    let labels = gh::labels(&labels.map_err(&failed)?);
    let people = people.map_err(&failed)?;
    let people: Vec<&str> = list(&people)
        .iter()
        .filter_map(login)
        .filter(|l| !l.is_empty())
        .collect();
    // The screen does without who gh's login is.
    let me = me.unwrap_or_default();
    let more = |n: usize, max: usize| (n >= max).then(|| true.into());
    let meta = map([
        ("labelsMore", more(list(&labels).len(), LABELS_MAX)),
        ("labels", Some(labels)),
        ("assignableMore", more(people.len(), ASSIGNABLE_MAX)),
        ("assignable", Some(people.into())),
        ("me", login(&me).filter(|l| !l.is_empty()).map(Into::into)),
    ]);
    Ok(meta.into())
}

/// The repositories an issue of `repo` can be moved to: { repo } → string[] (owner/name, by name). GitHub moves issues
/// only between repositories of the same owner that have issues and that the login can write to, and never from a
/// repository that is not public into a public one. gh reads at most 200 of the owner's repositories.
pub async fn transfer_targets(p: &Value) -> Answer {
    let repo = repo_arg(&p["repo"])?;
    let owner = repo.split('/').next().unwrap_or_default();
    let fields = "nameWithOwner,hasIssuesEnabled,isArchived,viewerPermission,visibility";
    let args = args!["repo", "list", owner, "--limit", "200", "--json", fields];
    let read = read_json(args, kept_longest()).await;
    let repos = read.map_err(failed(&format!("list the repositories of {owner}")))?;
    let name = |r: &'_ Value| text(&r["nameWithOwner"]).map(str::to_owned);
    let is_own = |r: &&Value| name(r).is_some_and(|n| n.eq_ignore_ascii_case(repo));
    let is_public = |r: &Value| is_any(&r["visibility"], &["PUBLIC"]);
    // Unknown when the repository itself is not among those read: GitHub refuses the ones it does not allow.
    let into_public = list(&repos).iter().find(is_own).is_none_or(is_public);
    let targets = list(&repos).iter().filter(|r| {
        !is_own(r)
            && r["hasIssuesEnabled"] == true
            && r["isArchived"] != true
            && is_any(&r["viewerPermission"], &["ADMIN", "MAINTAIN", "WRITE"])
            && (into_public || !is_public(r))
    });
    let mut targets: Vec<String> = targets.filter_map(name).collect();
    targets.sort_by(|a, b| js::locale_compare(a, b));
    Ok(targets.into())
}
