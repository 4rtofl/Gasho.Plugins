// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! GitHub for github-review: one GraphQL query (gh api graphql, about 3 points of the hourly 5000) reads the page of a
//! working server: the open pull requests I am asked to review, those I opened in the watched repositories, those of the
//! watched repositories, and those that have a review worktree, each with the marks of the latest comments (verdict.rs).
//! The search words go into variables of the query, never into the query itself; GitHub's search takes them as its list
//! of pull requests does (author:, label:, …). Everything here only builds arguments and reads output.

use std::collections::HashSet;

use gasho_plugin::gh::{
    Decision, Failure, Numbers, State, Tell, context_checks, failure, filled, github_url, json_num, list, login, num,
    rollup_state, text,
};
use gasho_plugin::text::{from_json, js_head, js_len};
use gasho_plugin::{ExecError, PluginError, js};
use serde::Serialize;
use serde_json::Value;

use crate::daemon::git::{PrRef, PrWorktree};
use crate::daemon::verdict::{Mark, latest_mark};
use crate::search::{Dated, direction, open_words, split_words, time_of};

/// How many pull requests one search reads, at most: each part of the page shows no more.
pub const SEARCH_LIMIT: usize = 50;
/// GitHub's search takes a query of up to 256 characters: the watched repositories go into as many searches as need be.
const QUERY_MAX: usize = 256;

/// The latest 10 comments, few to keep the query cheap, are read for the mark of a review; the latest 5 reviews that
/// request changes for when "差し戻す" is done.
const PR_FIELDS: &str = "number title url state isDraft createdAt updatedAt headRefName headRefOid isCrossRepository \
    headRepositoryOwner { login } repository { nameWithOwner } author { login } \
    labels(first: 10) { nodes { name color } } reviewDecision totalCommentsCount statusCheckRollup { state } \
    viewerDidAuthor mergeable maintainerCanModify \
    recent: comments(last: 10) { nodes { viewerDidAuthor body url createdAt } } \
    changes: reviews(last: 5, states: [CHANGES_REQUESTED]) { nodes { viewerDidAuthor submittedAt } }";
/// What the side panel reads besides: the body, the latest 30 comments and the first 50 checks.
const DETAIL_FIELDS: &str = "body \
    comments(last: 30) { totalCount nodes { author { login } viewerDidAuthor body url createdAt } } \
    commits(last: 1) { nodes { commit { statusCheckRollup { contexts(first: 50) { nodes { __typename \
    ... on CheckRun { name status conclusion detailsUrl startedAt checkSuite { workflowRun { workflow { name } } } } \
    ... on StatusContext { context state targetUrl description } } } } } } }";

// ---- the searches ----

/// GitHub sorts a search by best match: the list of pull requests puts the newest first.
fn sorted(words: &str) -> String {
    let sorts = words.split(js::is_space).any(|w| w.starts_with("sort:"));
    if sorts {
        return words.into();
    }
    js::trim(&format!("{words} sort:created-desc")).into()
}

/// The search of the open pull requests I am asked to review, in all of GitHub; None when the words find no open one
/// (is:merged…).
fn requested_query(words: &str) -> Option<String> {
    let query = format!(
        "is:pr is:open review-requested:@me archived:false {}",
        open_words(words)?
    );
    Some(sorted(js::trim(&query)))
}

/// What `word` has after `key` and ":", without quotes, in lower case. GitHub takes these keys only in lower case.
fn value_of(word: &str, key: &str) -> Option<String> {
    let value = word.strip_prefix(key)?.strip_prefix(':').filter(|v| !v.is_empty())?;
    Some(value.replace('"', "").to_lowercase())
}

/// The search words about who opened a pull request, apart from the others.
struct AuthorWords {
    rest: String,
    only: Vec<String>,
    not: Vec<String>,
}

fn author_words(words: &str) -> AuthorWords {
    let (mut rest, mut only, mut not) = (Vec::new(), Vec::new(), Vec::new());
    for word in split_words(words) {
        if let Some(who) = value_of(word, "author") {
            only.push(who);
        } else if let Some(who) = word.strip_prefix('-').and_then(|w| value_of(w, "author")) {
            not.push(who);
        } else {
            rest.push(word);
        }
    }
    let rest = rest.join(" ");
    AuthorWords { rest, only, not }
}

/// The search words that say where to search, apart from the others. GitHub takes any of them as one more place to look
/// (`repo:a org:b` finds those of both); `-repo:` and the like only ever narrow, and stay.
pub struct Scope {
    pub rest: String,
    repos: Vec<String>,
    owners: Vec<String>,
}

impl Scope {
    pub fn of(words: &str) -> Self {
        let (mut rest, mut repos, mut owners) = (Vec::new(), Vec::new(), Vec::new());
        for word in split_words(words) {
            if let Some(repo) = value_of(word, "repo") {
                repos.push(repo);
            } else if let Some(owner) = ["org", "user", "owner"].iter().find_map(|key| value_of(word, key)) {
                owners.push(owner);
            } else {
                rest.push(word);
            }
        }
        let rest = rest.join(" ");
        Self { rest, repos, owners }
    }

    /// Whether they leave `repo`: any one does when they say nothing about it.
    pub fn has(&self, repo: &str) -> bool {
        if self.repos.is_empty() && self.owners.is_empty() {
            return true;
        }
        let name = repo.to_lowercase();
        let owner = name.split('/').next().unwrap_or_default();
        self.owners.iter().any(|o| o == owner) || self.repos.contains(&name)
    }
}

/// Whether the search words leave the pull requests opened by `login` (me) in the list.
fn own_wanted(words: &str, login: Option<&str>) -> bool {
    let AuthorWords { only, not, .. } = author_words(words);
    let login = login.map(str::to_lowercase);
    let me = |author: &String| author == "@me" || Some(author) == login.as_ref();
    !not.iter().any(me) && (only.is_empty() || only.iter().any(me))
}

/// The searches `query` makes of the repositories (as `repo:` words): as few as fit GitHub's limit on a query.
fn repo_searches(repos: &[String], query: impl Fn(&str) -> String) -> Vec<String> {
    let of = |repos: &[String]| {
        let words: Vec<String> = repos.iter().map(|r| format!("repo:{r}")).collect();
        query(&words.join(" "))
    };
    let mut searches = Vec::new();
    let mut from = 0;
    for to in 1..=repos.len() {
        if to - from > 1 && js_len(&of(&repos[from..to])) > QUERY_MAX {
            searches.push(of(&repos[from..to - 1]));
            from = to - 1;
        }
    }
    if from < repos.len() {
        searches.push(of(&repos[from..]));
    }
    searches
}

/// The searches of the watched repositories' pull requests.
pub fn watched_queries(repos: &[String], words: &str) -> Vec<String> {
    repo_searches(repos, |repos| sorted(js::trim(&format!("is:pr {repos} {words}"))))
}

/// The search of how many pull requests one repository has for `words` (which name no repository).
pub fn count_query(repo: &str, words: &str) -> String {
    js::trim(&format!("is:pr repo:{repo} {words}")).into()
}

/// The pull requests read by number: those with a review worktree.
pub struct Lookup {
    pub repo: String,
    /// Each once.
    pub numbers: Vec<u32>,
}

/// What the page's query asks: the upper part's searches, and those of the lower part.
#[derive(Default)]
pub struct Ask {
    /// None: the words find no open pull request, so the upper part is not read.
    pub requested: Option<String>,
    pub own: Vec<String>,
    /// How many are both mine and asked of me.
    pub both: Vec<String>,
    /// The repositories the searches of mine look in.
    pub own_repos: Vec<String>,
    pub watched: Vec<String>,
    /// How many each watched repository has, when the watched searches hold several (a search counts them all at once).
    pub counts: Vec<String>,
    /// The searches of the open pull requests with a review worktree in repositories that are not watched (their URLs only).
    pub kept: Vec<String>,
    pub lookups: Vec<Lookup>,
}

impl Ask {
    /// The upper part's searches: those I am asked to review (in all of GitHub), those I opened in the watched
    /// repositories, and how many are both. GitHub widens `author:@me author:octocat` to either one and lets
    /// `-author:@me` undo `author:@me`, so the words about the author stay out of the searches of mine: own_wanted
    /// decides from them whether mine are shown at all. The words about where to search stay out too, or GitHub would
    /// look beyond the watched repositories: they choose among those. The repositories of each search are others', so
    /// that nothing is found twice. Like those I am asked to review, mine are only the open ones.
    pub fn upper(words: &str, watched: &[String]) -> Self {
        let scope = Scope::of(&author_words(words).rest);
        let Some(open) = open_words(&scope.rest) else {
            return Self {
                requested: requested_query(words),
                ..Self::default()
            };
        };
        let own_repos: Vec<String> = watched.iter().filter(|r| scope.has(r)).cloned().collect();
        Self {
            requested: requested_query(words),
            own: repo_searches(&own_repos, |repos| {
                sorted(js::trim(&format!(
                    "is:pr is:open author:@me archived:false {repos} {open}"
                )))
            }),
            both: repo_searches(&own_repos, |repos| {
                let query = format!("is:pr is:open author:@me review-requested:@me archived:false {repos} {open}");
                js::trim(&query).into()
            }),
            own_repos,
            ..Self::default()
        }
    }

    /// Nothing to search for or read (is:merged, nothing watched and no review worktree).
    pub fn is_nothing(&self) -> bool {
        self.requested.is_none()
            && [&self.own, &self.both, &self.watched, &self.counts, &self.kept]
                .iter()
                .all(|q| q.is_empty())
            && self.lookups.is_empty()
    }

    /// The gh arguments of the query.
    pub fn args(&self) -> Vec<String> {
        let full = format!("nodes {{ ... on PullRequest {{ {PR_FIELDS} }} }}");
        // The upper part's searches also read what GitHub can sort by, to put their answers in one order.
        let upper = format!(
            "nodes {{ ... on PullRequest {{ {PR_FIELDS} reactions {{ totalCount }} reactionGroups {{ content reactors {{ totalCount }} }} }} }}"
        );
        let mut q = Query {
            fields: vec!["viewer { login }".into()],
            ..Query::default()
        };
        if let Some(requested) = &self.requested {
            q.search("req".into(), requested, SEARCH_LIMIT, &upper);
        }
        // Only a number where a search reads no nodes: first 0 costs next to nothing.
        for (name, searches, first, nodes) in [
            ("own", &self.own, SEARCH_LIMIT, upper.as_str()),
            ("both", &self.both, 0, ""),
            ("w", &self.watched, SEARCH_LIMIT, &full),
            ("c", &self.counts, 0, ""),
            ("k", &self.kept, SEARCH_LIMIT, "nodes { ... on PullRequest { url } }"),
        ] {
            for (i, words) in searches.iter().enumerate() {
                q.search(format!("{name}{i}"), words, first, nodes);
            }
        }
        for (i, l) in self.lookups.iter().enumerate() {
            // The numbers go into the query itself (aliases p<number>), which only ever holds digits.
            let prs = l
                .numbers
                .iter()
                .map(|n| format!("p{n}: pullRequest(number: {n}) {{ {PR_FIELDS} }}"));
            q.repository(&format!("l{i}"), i, &l.repo, &prs.collect::<Vec<_>>().join(" "));
        }
        q.args()
    }
}

/// A GraphQL query of gh's, whose variables hold whatever is not of this file.
#[derive(Default)]
struct Query {
    decls: Vec<String>,
    fields: Vec<String>,
    vars: Vec<String>,
}

impl Query {
    fn var(&mut self, name: &str, value: &str) {
        self.vars.extend(["-f".into(), format!("{name}={value}")]);
    }

    fn search(&mut self, name: String, words: &str, first: usize, nodes: &str) {
        let nodes = if nodes.is_empty() {
            String::new()
        } else {
            format!(" {nodes}")
        };
        self.decls.push(format!("${name}: String!"));
        self.fields.push(format!(
            "{name}: search(query: ${name}, type: ISSUE, first: {first}) {{ issueCount{nodes} }}"
        ));
        self.var(&name, words);
    }

    fn repository(&mut self, name: &str, i: usize, repo: &str, fields: &str) {
        let (owner, repo) = owner_name(repo);
        self.decls.push(format!("$o{i}: String!, $n{i}: String!"));
        self.fields
            .push(format!("{name}: repository(owner: $o{i}, name: $n{i}) {{ {fields} }}"));
        self.var(&format!("o{i}"), owner);
        self.var(&format!("n{i}"), repo);
    }

    fn args(self) -> Vec<String> {
        let query = format!("query({}) {{ {} }}", self.decls.join(", "), self.fields.join(" "));
        graphql(&query, self.vars)
    }
}

fn owner_name(repo: &str) -> (&str, &str) {
    let mut parts = repo.split('/');
    (parts.next().unwrap_or_default(), parts.next().unwrap_or_default())
}

fn graphql(query: &str, vars: Vec<String>) -> Vec<String> {
    let mut args = ["api", "graphql", "-f"].map(String::from).to_vec();
    args.push(format!("query={query}"));
    args.extend(vars);
    args
}

// ---- the answers ----

/// A comment as GitHub gives it.
#[derive(Serialize)]
pub struct Comment {
    #[serde(skip_serializing_if = "Option::is_none")]
    author: Option<String>,
    pub body: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    pub url: String,
    pub mine: bool,
}

#[derive(Clone, Serialize)]
struct Label {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<String>,
}

/// Where a pull request is on this working server.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    /// The primary checkout of its repository's clone.
    pub primary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree: Option<PrWorktree>,
    /// Its worktree is to be removed once what was asked is done.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cleanup: Option<PlaceCleanup>,
    /// The sessions sent its review.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub review_sessions: Vec<String>,
}

#[derive(Clone, Serialize)]
pub struct PlaceCleanup {
    pub kind: crate::daemon::cleanups::Kind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha: Option<String>,
    pub at: u64,
    pub done: bool,
    /// It is done, and what uses the worktree still: it is removed once nothing does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

fn is_false(b: &bool) -> bool {
    !b
}

/// A pull request, as the page gets it.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pr {
    pub repo: String,
    pub number: u32,
    pub title: String,
    pub url: String,
    pub state: &'static str,
    #[serde(skip_serializing_if = "is_false")]
    draft: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    labels: Vec<Label>,
    #[serde(skip_serializing_if = "Option::is_none")]
    checks: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    review: Option<&'static str>,
    comments: Value,
    pub branch: String,
    #[serde(skip_serializing_if = "is_false")]
    pub fork: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head_owner: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    /// I opened it.
    #[serde(skip_serializing_if = "is_false")]
    pub own: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub conflict: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub can_modify: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark: Option<Mark>,
    /// When I last requested changes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changes_requested_at: Option<String>,
    /// Its place among those of the upper part, the smaller first.
    #[serde(skip_serializing_if = "Option::is_none")]
    order: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
}

impl Pr {
    pub fn as_ref(&self) -> PrRef<'_> {
        PrRef {
            number: self.number,
            branch: &self.branch,
            fork: self.fork,
        }
    }

    /// The same, with where it is here.
    pub fn at(&self, place: Option<Place>) -> Self {
        Self { place, ..self.clone() }
    }
}

impl Dated for Pr {
    fn created_at(&self) -> Option<&str> {
        self.created_at.as_deref()
    }

    fn updated_at(&self) -> Option<&str> {
        self.updated_at.as_deref()
    }
}

fn owned(v: Option<&str>) -> Option<String> {
    v.map(Into::into)
}

/// Comments as GitHub gives them (nodes of a connection), oldest first.
fn parse_comments(connection: &Value) -> Vec<Comment> {
    let read = |n: &Value| {
        Some(Comment {
            author: owned(login(&n["author"]).filter(|l| !l.is_empty())),
            body: text(&n["body"])?.into(),
            at: owned(filled(&n["createdAt"])),
            url: filled(&n["url"])?.into(),
            mine: n["viewerDidAuthor"] == true,
        })
    };
    list(&connection["nodes"]).iter().filter_map(read).collect()
}

/// When I last requested changes, of the reviews that request changes (nodes of a connection).
fn my_changes(connection: &Value) -> Option<String> {
    let mut latest: Option<(i64, &str)> = None;
    for n in list(&connection["nodes"]) {
        if n["viewerDidAuthor"] == true
            && let Some(at) = text(&n["submittedAt"])
            && let Some(time) = js::time(at)
            && latest.is_none_or(|(before, _)| time > before)
        {
            latest = Some((time, at));
        }
    }
    owned(latest.map(|(_, at)| at))
}

/// A pull request as the query reads it; None for anything else (an issue, a missing one).
fn parse_pr(raw: &Value) -> Option<Pr> {
    let fork = raw["isCrossRepository"] == true;
    let labels = list(&raw["labels"]["nodes"]).iter().filter_map(|l| {
        Some(Label {
            name: filled(&l["name"])?.into(),
            color: owned(gasho_plugin::gh::label_color(&l["color"])),
        })
    });
    Some(Pr {
        repo: filled(&raw["repository"]["nameWithOwner"])?.into(),
        number: raw["number"].as_u64()?.try_into().ok()?,
        title: text(&raw["title"])?.into(),
        url: github_url(&raw["url"])?.into(),
        state: State::exact(&raw["state"])?.as_str(),
        draft: raw["isDraft"] == true,
        author: owned(login(&raw["author"]).filter(|l| !l.is_empty())),
        created_at: owned(text(&raw["createdAt"])),
        updated_at: owned(text(&raw["updatedAt"])),
        labels: labels.collect(),
        checks: rollup_state(&raw["statusCheckRollup"]["state"]).map(|s| s.as_str()),
        review: Decision::of(&raw["reviewDecision"]).map(Decision::as_str),
        comments: json_num(num(&raw["totalCommentsCount"]).unwrap_or(0.0)),
        branch: text(&raw["headRefName"])?.into(),
        fork,
        head_owner: owned(login(&raw["headRepositoryOwner"]).filter(|l| fork && !l.is_empty())),
        head: filled(&raw["headRefOid"]).map(str::to_lowercase),
        own: raw["viewerDidAuthor"] == true,
        conflict: raw["mergeable"] == "CONFLICTING",
        can_modify: raw["maintainerCanModify"] == true,
        mark: latest_mark(&parse_comments(&raw["recent"])),
        changes_requested_at: my_changes(&raw["changes"]),
        order: None,
        place: None,
    })
}

fn parse(json: &str) -> Result<Value, PluginError> {
    from_json(json).map_err(|e| PluginError::internal(format!("gh gave no JSON: {e}")))
}

/// A count of GitHub's; 0 when it is none.
fn count(v: &Value) -> i64 {
    num(v).unwrap_or(0.0) as i64
}

/// What a search found: the pull requests it read, and how many it found in all.
pub struct Found {
    pub prs: Vec<Pr>,
    pub total: i64,
}

fn search_result(v: &Value) -> Found {
    let nodes = list(&v["nodes"]);
    Found {
        prs: nodes.iter().filter_map(parse_pr).collect(),
        total: count(&v["issueCount"]).max(nodes.len() as i64),
    }
}

/// Where the search words put a pull request as GitHub answers it, the smaller first: by the first `sort:`, in any case.
/// One GitHub does not know, like none, is the newest first.
fn rank_of(words: &str) -> impl Fn(&Value) -> i64 {
    let asked = split_words(words).into_iter().find_map(|w| w.strip_prefix("sort:"));
    let asked = asked.unwrap_or_default().to_lowercase();
    let (by, desc) = direction(&asked);
    // The names GitHub's answers have for the reactions.
    let reaction = by.strip_prefix("reactions-").and_then(|name| match name {
        "+1" => Some("THUMBS_UP"),
        "-1" => Some("THUMBS_DOWN"),
        "smile" => Some("LAUGH"),
        "tada" => Some("HOORAY"),
        "thinking_face" => Some("CONFUSED"),
        "heart" => Some("HEART"),
        "rocket" => Some("ROCKET"),
        "eyes" => Some("EYES"),
        _ => None,
    });
    let known = ["created", "updated", "comments", "interactions", "reactions"].contains(&by) || reaction.is_some();
    let (by, desc) = if known {
        (by.to_owned(), desc)
    } else {
        ("created".into(), true)
    };
    move |raw| {
        let key = match by.as_str() {
            "created" => time_of(text(&raw["createdAt"])),
            "updated" => time_of(text(&raw["updatedAt"])),
            "comments" => count(&raw["totalCommentsCount"]),
            "interactions" => count(&raw["totalCommentsCount"]) + count(&raw["reactions"]["totalCount"]),
            "reactions" => count(&raw["reactions"]["totalCount"]),
            _ => {
                let groups = list(&raw["reactionGroups"]);
                let group = groups.iter().find(|g| text(&g["content"]) == reaction);
                group.map_or(0, |g| count(&g["reactors"]["totalCount"]))
            }
        };
        if desc { -key } else { key }
    }
}

/// One of the upper part's searches: what it found with where each goes, and how many more GitHub counted.
struct Upper {
    list: Vec<(i64, Pr)>,
    /// Without the nodes that are not to be shown.
    count: i64,
}

impl Upper {
    fn of(v: &Value, rank: impl Fn(&Value) -> i64, keep: impl Fn(&Pr) -> bool) -> Self {
        let nodes = list(&v["nodes"]);
        let read = nodes.iter().filter_map(|raw| Some((rank(raw), parse_pr(raw)?)));
        let list: Vec<(i64, Pr)> = read.filter(|(_, pr)| keep(pr)).collect();
        let skipped = (nodes.len() - list.len()) as i64;
        Self {
            count: count(&v["issueCount"]) - skipped,
            list,
        }
    }
}

/// Lists each in order, as one list in that order: of those ranked the same, the earlier list's comes first.
fn merge_ordered(lists: Vec<Vec<(i64, Pr)>>) -> Vec<(i64, Pr)> {
    let mut lists: Vec<_> = lists.into_iter().map(|l| l.into_iter().peekable()).collect();
    let mut all = Vec::new();
    loop {
        let heads = lists.iter_mut().enumerate();
        let first = heads.filter_map(|(k, l)| Some((l.peek()?.0, k))).min();
        let Some((_, k)) = first else { return all };
        all.extend(lists[k].next());
    }
}

/// The upper part of the page.
#[derive(Default)]
pub struct Requested {
    /// At most [`SEARCH_LIMIT`].
    pub prs: Vec<Pr>,
    /// How many more GitHub found (each once).
    pub more: i64,
}

/// The upper part from its searches: each pull request once, in the order of the search words, up to the limit of one
/// search. Each search is in that order and holds its first [`SEARCH_LIMIT`], so the first of them all are there. Mine
/// are only ever of the repositories searched, whatever else the search words could make GitHub find.
fn upper_answer(data: &Value, words: &str, ask: &Ask) -> Requested {
    let wanted = own_wanted(words, login(&data["viewer"]));
    let rank = rank_of(words);
    let repos: HashSet<String> = ask.own_repos.iter().map(|r| r.to_lowercase()).collect();
    let asked = Upper::of(&data["req"], &rank, |_| true);
    let own = (0..ask.own.len()).filter(|_| wanted);
    let mine: Vec<Upper> = own
        .map(|i| {
            Upper::of(&data[format!("own{i}")], &rank, |pr| {
                repos.contains(&pr.repo.to_lowercase())
            })
        })
        .collect();

    // Those found as both count once; GitHub's count of them may be missing when it could not answer that search.
    let both = if wanted {
        let urls: HashSet<&str> = asked.list.iter().map(|(_, p)| p.url.as_str()).collect();
        let read = mine
            .iter()
            .flat_map(|m| &m.list)
            .filter(|(_, p)| urls.contains(p.url.as_str()));
        let counted = (0..ask.both.len()).map(|i| count(&data[format!("both{i}")]["issueCount"]));
        counted.sum::<i64>().max(read.count() as i64)
    } else {
        0
    };
    let found: i64 = asked.count + mine.iter().map(|m| m.count).sum::<i64>();

    let lists = std::iter::once(asked).chain(mine).map(|u| u.list).collect();
    let mut seen = HashSet::new();
    let prs: Vec<Pr> = merge_ordered(lists)
        .into_iter()
        .filter(|(_, pr)| seen.insert(pr.url.clone()))
        .take(SEARCH_LIMIT)
        .map(|(rank, pr)| Pr {
            order: Some(rank.into()),
            ..pr
        })
        .collect();
    let more = (found - both - prs.len() as i64).max(0);
    Requested { prs, more }
}

/// The search of the open pull requests kept for their review worktree: the URLs found, and whether that is all.
pub struct KeptUrls {
    pub urls: Vec<String>,
    pub all: bool,
}

/// The answer of [`Ask::args`]' query.
pub struct Answer {
    pub requested: Requested,
    pub watched: Vec<Found>,
    /// By count search, how many.
    pub counts: Vec<i64>,
    pub kept: Vec<KeptUrls>,
    /// The pull requests found by number.
    pub lookups: Vec<Pr>,
    /// GitHub's words for what it could not answer (the rest is answered), each once.
    pub errors: Vec<String>,
}

impl Answer {
    /// GitHub answers what it can and lists the rest in `errors` (a review worktree whose number is no pull request, say);
    /// gh then fails, with the answer on its output. `words` are the search words.
    pub fn parse(json: &str, words: &str, ask: &Ask) -> Result<Self, PluginError> {
        let body = parse(json)?;
        let data = &body["data"];
        let mut errors: Vec<String> = Vec::new();
        for m in list(&body["errors"]).iter().filter_map(|e| filled(&e["message"])) {
            let m = js_head(m, 300);
            if !errors.contains(&m) {
                errors.push(m);
            }
        }
        let kept = |i| {
            let v = &data[format!("k{i}")];
            let urls: Vec<String> = list(&v["nodes"])
                .iter()
                .filter_map(|n| owned(text(&n["url"])))
                .collect();
            // A search GitHub did not answer says nothing for sure.
            let all = num(&v["issueCount"]).is_some_and(|n| n <= urls.len() as f64);
            KeptUrls { urls, all }
        };
        let lookups = ask.lookups.iter().enumerate().flat_map(|(i, l)| {
            let repo = &data[format!("l{i}")];
            l.numbers.iter().filter_map(move |n| parse_pr(&repo[format!("p{n}")]))
        });
        Ok(Self {
            requested: upper_answer(data, words, ask),
            watched: (0..ask.watched.len())
                .map(|i| search_result(&data[format!("w{i}")]))
                .collect(),
            counts: (0..ask.counts.len())
                .map(|i| count(&data[format!("c{i}")]["issueCount"]))
                .collect(),
            kept: (0..ask.kept.len()).map(kept).collect(),
            lookups: lookups.collect(),
            errors,
        })
    }
}

/// Why a call of gh failed, for the person looking at the page.
pub fn words(e: &ExecError) -> String {
    let tell = Tell {
        bad_credentials: true,
        numbers: Numbers::PullRequests,
        ..Tell::default()
    };
    match failure(e, tell) {
        Failure::NoSuchNumber => "この番号の Pull request は見つかりません。".into(),
        f => f.message("GitHub から読み込めませんでした"),
    }
}

/// The query that reads the names GitHub has now for repositories named as their clones' origin says. A repository whose
/// owner or name changed since (an organization renamed, say) still answers to the old name, but GitHub's search takes
/// only the new one, and the pull requests it gives say only the new one.
pub fn names_args(repos: &[String]) -> Vec<String> {
    let mut q = Query::default();
    for (i, repo) in repos.iter().enumerate() {
        q.repository(&format!("r{i}"), i, repo, "nameWithOwner");
    }
    q.args()
}

/// The answer of [`names_args`]' query: by the repositories asked, the name of each GitHub found.
pub fn parse_names(json: &str, asked: usize) -> Result<Vec<Option<String>>, PluginError> {
    let body = parse(json)?;
    let name = |i| {
        let name = text(&body["data"][format!("r{i}")]["nameWithOwner"])?;
        let (owner, repo) = name.split_once('/')?;
        let is_name = |s: &str| !s.is_empty() && !s.contains(|c| c == '/' || js::is_space(c));
        (is_name(owner) && is_name(repo)).then(|| name.to_owned())
    };
    Ok((0..asked).map(name).collect())
}

fn pull_args(repo: &str, number: u32, fields: &str) -> Vec<String> {
    let (owner, name) = owner_name(repo);
    let query = format!(
        "query($owner: String!, $name: String!) {{ repository(owner: $owner, name: $name) {{ pullRequest(number: {number}) {{ {fields} }} }} }}"
    );
    let vars = [
        "-f".into(),
        format!("owner={owner}"),
        "-f".into(),
        format!("name={name}"),
    ];
    graphql(&query, vars.to_vec())
}

/// The query that reads one pull request as it is now. The mark of a review is looked for in as many comments as the
/// side panel reads ([`DETAIL_FIELDS`]): what is asked of the verdict it shows is checked against this.
pub fn head_args(repo: &str, number: u32) -> Vec<String> {
    pull_args(
        repo,
        number,
        &PR_FIELDS.replace("comments(last: 10)", "comments(last: 30)"),
    )
}

pub fn parse_head(json: &str) -> Result<Option<Pr>, PluginError> {
    Ok(parse_pr(&parse(json)?["data"]["repository"]["pullRequest"]))
}

/// The query that tells whether GitHub has a commit in a repository. It still has one a force-push left behind (of a
/// fork's pull request too), and gives null for one never pushed.
pub fn commit_args(repo: &str, commit: &str) -> Vec<String> {
    let (owner, name) = owner_name(repo);
    let query = "query($owner: String!, $name: String!, $oid: GitObjectID!) { repository(owner: $owner, name: $name) { object(oid: $oid) { ... on Commit { oid } } } }";
    let vars = [
        format!("owner={owner}"),
        format!("name={name}"),
        format!("oid={commit}"),
    ];
    graphql(query, vars.into_iter().flat_map(|v| ["-f".into(), v]).collect())
}

pub fn parse_commit(json: &str, commit: &str) -> Result<bool, PluginError> {
    Ok(parse(json)?["data"]["repository"]["object"]["oid"] == commit)
}

/// The words for an answer that is none of GitHub's.
pub fn unreadable(e: &PluginError) -> String {
    format!("GitHub から読み込めませんでした：{}", js_head(e.message(), 200))
}

/// The query that reads what the side panel shows of a pull request: its body, its latest comments and its checks.
pub fn detail_args(repo: &str, number: u32) -> Vec<String> {
    pull_args(repo, number, &format!("{PR_FIELDS} {DETAIL_FIELDS}"))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Check {
    name: String,
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    /// As [`gh::Check`](gasho_plugin::gh::Check) has it: the last run of each name shows.
    #[serde(skip_serializing_if = "Option::is_none")]
    started_at: Option<i64>,
}

/// What the side panel shows of a pull request.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    pub pr: Pr,
    body: String,
    comments: Vec<Comment>,
    /// How many older comments there are.
    comments_more: i64,
    checks: Vec<Check>,
}

/// The answer of [`detail_args`]' query, without where the pull request is; None when there is none.
pub fn parse_detail(json: &str) -> Result<Option<Detail>, PluginError> {
    let body = parse(json)?;
    let raw = &body["data"]["repository"]["pullRequest"];
    let Some(mut pr) = parse_pr(raw) else { return Ok(None) };
    let comments = parse_comments(&raw["comments"]);
    let read = comments.len() as i64;
    let total = num(&raw["comments"]["totalCount"]).map_or(read, |n| n as i64);
    // The panel's verdict comes from all the comments it reads, not only the latest few of the list.
    pr.mark = latest_mark(&comments).or(pr.mark);
    let contexts = &raw["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"]["nodes"];
    let checks = context_checks(contexts).into_iter().map(|c| Check {
        name: c.name,
        state: c.state.as_str(),
        url: c.url,
        description: c.description,
        started_at: c.started_at,
    });
    Ok(Some(Detail {
        pr,
        body: text(&raw["body"]).unwrap_or_default().into(),
        comments,
        comments_more: (total - read).max(0),
        checks: checks.collect(),
    }))
}
