// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What github-implement asks gh for of a worktree and what it reads of the answers, over `gasho_plugin::gh`: the checks
//! of what comes from the browser, the one query that reads a worktree's issues and pull requests, and the message for a
//! failure. gasho-daemon runs gh for every plugin, with the login of whoever runs it, and answers a read from what it
//! kept when the same arguments were read recently.

use gasho_plugin::gh::{self, CloseReason, Numbers, State, Tell, filled, github_url, json_num, list, num, text};
use gasho_plugin::text::{from_json, js_len};
use gasho_plugin::{ExecError, PluginError};
use serde_json::{Map, Value, json};

// ---- what comes from the browser ----

/// An issue or a pull request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Issues,
    Pulls,
}

impl Kind {
    pub fn arg(v: &Value) -> Result<Self, PluginError> {
        match text(v) {
            Some("issues") => Ok(Self::Issues),
            Some("pulls") => Ok(Self::Pulls),
            _ => Err(PluginError::user("Issue か Pull request かの指定が正しくありません。")),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Issues => "issues",
            Self::Pulls => "pulls",
        }
    }

    /// gh's command for it.
    pub fn cmd(self) -> &'static str {
        match self {
            Self::Issues => "issue",
            Self::Pulls => "pr",
        }
    }
}

/// The worktree's top folder: used only as the key of what is kept for it, never as a path to read.
pub fn worktree_arg(v: &Value) -> Result<&str, PluginError> {
    text(v)
        .filter(|w| w.starts_with('/') && js_len(w) <= 1000)
        .ok_or_else(|| PluginError::user("worktree の指定が正しくありません。"))
}

/// Text for a title, a body, a comment or a search, at most `max` UTF-16 units long; `what` is what it is, for the
/// message.
pub fn text_arg<'a>(v: &'a Value, what: &str, max: usize) -> Result<&'a str, PluginError> {
    let text = text(v).ok_or_else(|| PluginError::user(format!("{what}が正しくありません。")))?;
    if js_len(text) > max {
        let max = match max {
            0..1000 => max.to_string(),
            _ => format!("{},{:03}", max / 1000, max % 1000),
        };
        return Err(PluginError::user(format!("{what}が長すぎます（{max} 文字まで）。")));
    }
    Ok(text)
}

/// A name of up to `max` letters, digits and characters of `more`, which it does not start with: never a flag of gh.
pub fn is_name(text: &str, max: usize, more: &str) -> bool {
    text.len() <= max
        && text.starts_with(|c: char| c.is_ascii_alphanumeric())
        && text.chars().all(|c| c.is_ascii_alphanumeric() || more.contains(c))
}

/// Whether `text` has the form of a node id of GitHub.
pub fn is_node_id(text: &str) -> bool {
    let is_one = |b: u8| b.is_ascii_alphanumeric() || b"_=+/-".contains(&b);
    (1..=200).contains(&text.len()) && text.bytes().all(is_one)
}

/// The id of a run or a job of GitHub Actions: they are past 10^9, which the number of an item is not.
pub fn actions_id_arg(v: &Value) -> Result<u64, PluginError> {
    num(v)
        .filter(|n| n.fract() == 0.0 && (1.0..=9_007_199_254_740_991.0).contains(n))
        .map(|n| n as u64)
        .ok_or_else(|| PluginError::user("GitHub Actions の実行の指定が正しくありません。"))
}

// ---- arguments and answers ----

/// Arguments of gh, of texts of any kind.
#[macro_export]
macro_rules! args {
    ($($arg:expr),* $(,)?) => { vec![$(::std::string::ToString::to_string(&$arg)),*] };
}

/// `gh api graphql` of `query`, whose variables `$owner` and `$name` are the repository's.
pub fn graphql(repo: &str, query: &str) -> Vec<String> {
    let (owner, name) = repo.split_once('/').unwrap_or((repo, ""));
    args![
        "api",
        "graphql",
        "-f",
        format!("query={query}"),
        "-f",
        format!("owner={owner}"),
        "-f",
        format!("name={name}"),
    ]
}

/// The same with `$number`, an Int.
pub fn graphql_of(repo: &str, query: &str, number: u32) -> Vec<String> {
    let mut args = graphql(repo, query);
    args.extend(args!["-F", format!("number={number}")]);
    args
}

/// `gh api graphql` of a mutation (or a query of a node), with its variables, texts all.
pub fn mutation(query: &str, variables: &[(&str, &str)]) -> Vec<String> {
    let mut args = args!["api", "graphql", "-f", format!("query={query}")];
    for (key, v) in variables {
        args.extend(args!["-f", format!("{key}={v}")]);
    }
    args
}

/// What gh printed, as JSON.
pub fn parse(json: &str) -> Result<Value, ExecError> {
    from_json(json).map_err(|e| ExecError {
        message: format!("the answer of gh is not JSON: {e}"),
        ..ExecError::exited(0, "", "")
    })
}

/// The object of what is there of `fields`.
pub fn map<const N: usize>(fields: [(&str, Option<Value>); N]) -> Map<String, Value> {
    let there = fields.into_iter().filter_map(|(key, v)| Some((key.to_owned(), v?)));
    there.collect()
}

/// Whether `v` is one of `words`, with the letters of ASCII in any case.
pub fn is_any(v: &Value, words: &[&str]) -> bool {
    text(v).is_some_and(|t| words.iter().any(|w| t.eq_ignore_ascii_case(w)))
}

/// The nodes of a GraphQL connection.
pub fn nodes(connection: &Value) -> &[Value] {
    list(&connection["nodes"])
}

/// A commit's id of 40 hex digits in lower case, as GitHub gives it.
pub fn sha(v: &Value) -> Option<&str> {
    let is_hex = |b: u8| matches!(b, b'0'..=b'9' | b'a'..=b'f');
    text(v).filter(|o| o.len() == 40 && o.bytes().all(is_hex))
}

/// How an issue stands: one is never merged.
pub fn issue_state(v: &Value) -> State {
    match State::of(v) {
        State::Closed => State::Closed,
        _ => State::Open,
    }
}

/// The labels of `--json labels` or of GraphQL's nodes, as the screen takes them.
pub fn labels(v: &Value) -> Value {
    let named = gh::labels(v).into_iter().filter(|l| !l.name.is_empty());
    named
        .map(|l| Value::from(map([("name", Some(l.name.into())), ("color", l.color.map(Into::into))])))
        .collect()
}

// ---- a worktree's issues and pull requests: one GraphQL query (1 point of the hourly 5000) ----

/// The issue or pull request a branch is named after: feat/17-… and fix/17-… are #17.
pub fn branch_number(branch: &str) -> Option<u32> {
    let (kind, rest) = branch.split_once('/')?;
    let (digits, _) = rest.split_once('-')?;
    let named = !kind.is_empty() && kind.bytes().all(|b| b.is_ascii_lowercase());
    let digits = Some(digits).filter(|d| named && d.bytes().all(|b| b.is_ascii_digit()))?;
    digits.parse().ok().filter(|n| (1..=1_000_000_000).contains(n))
}

/// What tells that an item changed since it was read ([`versions`]). GitHub moves updatedAt for a comment, a review, a
/// push, a label, …, but not when a check ends or the base branch moves on, which change an open pull request's screen.
/// The query still costs 1 point with them.
macro_rules! pull_version {
    () => {
        "updatedAt headRefOid baseRefOid mergeable commits(last: 1) { nodes { commit { statusCheckRollup { contexts(first: 0) { checkRunCountsByState { state count } statusContextCountsByState { state count } } } } } }"
    };
}
const ITEM: &str = concat!(
    "__typename ... on Issue { number title state stateReason url updatedAt } ... on PullRequest { number title state isDraft url ",
    pull_version!(),
    " }"
);
const PULL: &str = concat!(
    "__typename number title state isDraft url ",
    pull_version!(),
    " isCrossRepository"
);

/// The gh arguments that read a worktree's issues and pull requests at once: the pull requests whose head has the name
/// `branch` (forks' too: [`Items::parse`] leaves them out) and the number the branch is named after. The number goes
/// into the query itself (alias n<number>).
pub fn items_args(repo: &str, branch: Option<&str>, named: Option<u32>) -> Vec<String> {
    let mut fields = Vec::new();
    if branch.is_some() {
        fields.push(format!("pulls: pullRequests(headRefName: $branch, first: 10, orderBy: {{field: CREATED_AT, direction: DESC}}) {{ nodes {{ {PULL} }} }}"));
    }
    if let Some(n) = named {
        fields.push(format!("n{n}: issueOrPullRequest(number: {n}) {{ {ITEM} }}"));
    }
    if fields.is_empty() {
        // A query needs a field.
        fields.push("__typename".into());
    }
    let variable = if branch.is_some() { ", $branch: String!" } else { "" };
    let query = format!(
        "query($owner: String!, $name: String!{variable}) {{ repository(owner: $owner, name: $name) {{ {} }} }}",
        fields.join(" ")
    );
    let mut args = graphql(repo, &query);
    if let Some(branch) = branch {
        args.extend(args!["-f", format!("branch={branch}")]);
    }
    args
}

/// An issue or a pull request, as a worktree's tab names it.
#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    pub kind: Kind,
    pub number: f64,
    pub title: String,
    pub state: State,
    pub draft: bool,
    /// How an issue was closed.
    pub reason: Option<CloseReason>,
    pub url: String,
}

impl Summary {
    /// None for what is not one, and for one whose page is not on github.com: it is shown as a link.
    pub fn of(raw: &Value) -> Option<Self> {
        let kind = match text(&raw["__typename"]) {
            Some("PullRequest") => Kind::Pulls,
            _ => Kind::Issues,
        };
        let state = State::of(&raw["state"]);
        let closed = kind == Kind::Issues && state == State::Closed;
        Some(Self {
            kind,
            number: num(&raw["number"])?,
            title: text(&raw["title"])?.into(),
            state,
            draft: kind == Kind::Pulls && raw["isDraft"] == true,
            reason: CloseReason::of(&raw["stateReason"]).filter(|_| closed),
            url: github_url(&raw["url"])?.into(),
        })
    }

    pub fn json(&self) -> Map<String, Value> {
        map([
            ("kind", Some(self.kind.as_str().into())),
            ("number", Some(json_num(self.number))),
            ("title", Some(self.title.as_str().into())),
            ("state", Some(self.state.as_str().into())),
            ("draft", self.draft.then(|| true.into())),
            ("stateReason", self.reason.map(|r| r.as_str().into())),
            ("url", Some(self.url.as_str().into())),
        ])
    }
}

/// Whether a pull request whose head has the worktree's branch name is the worktree's: never one from a fork, whose
/// branch only has the same name, and a merged one only while `head` (the worktree's HEAD, when it could be read) is its
/// head commit. One merged before from a branch of the same name has another head, even when that head is in the
/// worktree's history (merged with a merge commit into the branch the worktree was made from).
fn is_own_pull(raw: &Value, head: Option<&str>) -> bool {
    let at_head =
        || matches!((text(&raw["headRefOid"]), head), (Some(oid), Some(head)) if oid.eq_ignore_ascii_case(head));
    raw["isCrossRepository"] != true && (State::of(&raw["state"]) != State::Merged || at_head())
}

/// A worktree's issues and pull requests.
#[derive(Clone, Debug)]
pub struct Items {
    /// The one its branch is named after.
    pub named: Option<Summary>,
    /// Those whose head is its branch, newest first.
    pub pulls: Vec<Summary>,
    /// When gh read them.
    pub at: u64,
}

impl Items {
    /// Of the answer to [`items_args`] of `named`. `head`: the worktree's HEAD commit (without it, no merged pull request
    /// is the worktree's).
    pub fn parse(answer: &Value, named: Option<u32>, at: u64, head: Option<&str>) -> Self {
        let repository = &answer["data"]["repository"];
        let pulls = nodes(&repository["pulls"]).iter();
        Self {
            named: named.and_then(|n| Summary::of(&repository[format!("n{n}")])),
            pulls: pulls.filter(|p| is_own_pull(p, head)).filter_map(Summary::of).collect(),
            at,
        }
    }

    pub fn json(&self) -> Map<String, Value> {
        let pulls = self.pulls.iter().map(|p| Value::from(p.json())).collect();
        map([
            ("named", self.named.as_ref().map(|n| n.json().into())),
            ("pulls", Some(pulls)),
            ("at", Some(self.at.into())),
        ])
    }
}

/// The version of each item in the answer to [`items_args`], by number: it changes when what the item's screen reads
/// does.
pub fn versions(answer: &Value) -> Vec<(u64, String)> {
    let repository = &answer["data"]["repository"];
    let is_alias = |key: &str| {
        let digits = key.strip_prefix('n').unwrap_or_default();
        !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
    };
    let asked = repository.as_object().into_iter().flatten();
    let asked = asked.filter(|(key, _)| is_alias(key)).map(|(_, v)| v);
    let all = nodes(&repository["pulls"]).iter().chain(asked);
    all.filter_map(|raw| {
        let updated = filled(&raw["updatedAt"])?;
        // A closed or merged pull request's base and checks moving on do not change it.
        let open = text(&raw["__typename"]) == Some("PullRequest")
            && text(&raw["state"]).is_some_and(|s| s.eq_ignore_ascii_case("OPEN"));
        let version = if open {
            let of = |key: &str| &raw[key];
            json!([
                updated,
                of("headRefOid"),
                of("baseRefOid"),
                of("mergeable"),
                of("commits")
            ])
            .to_string()
        } else {
            updated.into()
        };
        Some((num(&raw["number"])? as u64, version))
    })
    .collect()
}

// ---- errors ----

/// The message for a change whose gh was stopped before it ended: GitHub may have made it. The screen tells such a
/// change from a failed one by this very text, which src/unknown.ts has too.
pub const WRITE_UNKNOWN: &str = "GitHub からの応答が遅く、途中で止めました。GitHub で行われたか分かりません。";

/// Why a gh call failed, for the person looking at the screen.
pub fn words(e: &ExecError) -> String {
    let tell = Tell {
        too_large: true,
        numbers: Numbers::IssuesAndPullRequests,
        names: true,
        ..Tell::default()
    };
    gh::failure(e, tell).message("GitHub での処理に失敗しました")
}

/// A failure in the plugin's own words, which [`words`] gives as they are.
pub fn own_words(message: &str) -> ExecError {
    ExecError {
        message: message.into(),
        for_person: true,
        ..ExecError::exited(1, "", "")
    }
}

/// GitHub answered, and has no issue or pull request of the number.
pub fn no_item() -> ExecError {
    own_words("この番号の Issue や Pull request は見つかりません。")
}
