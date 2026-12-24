// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Open issues and pull requests of a GitHub repository, read with the GitHub CLI (`gh`) of the working server. It uses
//! the login of whoever runs gasho-daemon, so Gasho never handles a GitHub token itself. gasho-daemon runs gh for the
//! plugins, and answers a read from what gh said for the same arguments recently: the home screen's tile and the panels
//! of every browser share one gh.

use std::cell::Cell;

use gasho_plugin::ExecError;
use gasho_plugin::daemon::github::{self, ReadOptions};
use gasho_plugin::gh::{self, CheckState, CloseReason, Decision, Numbers, State, Tell};
use gasho_plugin::text::from_json;
use gasho_plugin::time;
use serde_json::{Map, Value, json};

/// Items sent per list.
const LIST_LIMIT: usize = 50;
const ISSUE_FIELDS: &str = "number,title,url,author,createdAt,updatedAt,labels";
const PULL_FIELDS: &str =
    "number,title,url,author,createdAt,updatedAt,labels,isDraft,headRefName,baseRefName,reviewDecision";
const ISSUE_DETAIL_FIELDS: &str =
    "number,title,url,state,stateReason,author,createdAt,updatedAt,closedAt,labels,assignees,body,comments";
const PULL_DETAIL_FIELDS: &str = "number,title,url,state,author,createdAt,updatedAt,closedAt,mergedAt,labels,assignees,body,comments,reviews,isDraft,\
     headRefName,baseRefName,reviewDecision,additions,deletions,changedFiles,files,commits,statusCheckRollup";
/// The commits `gh pr view --json commits` gives at most; a pull request of more is counted with the REST API.
const COMMITS_LISTED: usize = 100;
/// What reading one item may take in all, within the item read's 25 seconds (gasho-plugin.json).
const ITEM_MS: u64 = 23_000;
/// Comments per item, and files per pull request.
const COMMENTS_MAX: usize = 200;
const FILES_MAX: usize = 300;

gasho_plugin::part_static! {
    /// Whether gh knows the field `stateReason` of `gh issue view --json`; false once it said it does not.
    static KNOWS_STATE_REASON: Cell<bool> = Cell::new(true);
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Issues,
    Pulls,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Issues => "issues",
            Self::Pulls => "pulls",
        }
    }

    /// gh's command.
    fn command(self) -> &'static str {
        match self {
            Self::Issues => "issue",
            Self::Pulls => "pr",
        }
    }
}

/// A repository of GitHub.
pub struct Repo {
    pub owner: String,
    pub name: String,
}

impl Repo {
    /// owner/name.
    pub fn path(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }

    fn json(&self) -> Value {
        json!({ "owner": self.owner, "name": self.name, "url": format!("https://github.com/{}", self.path()) })
    }
}

/// Why a `gh` call failed, for the person looking at the list.
pub fn words(e: &ExecError) -> String {
    let tell = Tell {
        too_large: true,
        numbers: Numbers::IssuesAndPullRequests,
        ..Tell::default()
    };
    gh::failure(e, tell).message("GitHub から読み込めませんでした")
}

/// The failure of a read whose answer was not what was asked for.
fn odd(message: String) -> ExecError {
    ExecError {
        message,
        ..ExecError::exited(0, "", "")
    }
}

fn read_json(text: &str) -> Result<Value, ExecError> {
    from_json(text).map_err(|e| odd(format!("gh's answer is no JSON: {e}")))
}

/// Puts what is there of `fields` in `o`.
fn put<const N: usize>(o: &mut Map<String, Value>, fields: [(&str, Option<Value>); N]) {
    o.extend(fields.into_iter().filter_map(|(key, v)| Some((key.to_owned(), v?))));
}

/// The object of what is there of `fields`.
fn object<const N: usize>(fields: [(&str, Option<Value>); N]) -> Value {
    let mut o = Map::new();
    put(&mut o, fields);
    o.into()
}

/// An item of `gh issue list` / `gh pr list --json …`; none when it is malformed.
fn item(raw: &Value, kind: Kind) -> Option<Map<String, Value>> {
    let labels: Vec<Value> = gh::labels(&raw["labels"])
        .into_iter()
        .map(|l| object([("name", Some(l.name.into())), ("color", l.color.map(Into::into))]))
        .collect();
    let mut item = Map::new();
    put(
        &mut item,
        [
            ("number", Some(gh::json_num(gh::num(&raw["number"])?))),
            ("title", Some(gh::text(&raw["title"])?.into())),
            // Shown as links in browsers: only pages on github.com.
            ("url", Some(gh::github_url(&raw["url"])?.into())),
            ("author", gh::login(&raw["author"]).map(Into::into)),
            (
                "createdAt",
                Some(gh::text(&raw["createdAt"]).unwrap_or_default().into()),
            ),
            (
                "updatedAt",
                Some(gh::text(&raw["updatedAt"]).unwrap_or_default().into()),
            ),
            ("labels", Some(labels.into())),
        ],
    );
    if kind == Kind::Pulls {
        put(
            &mut item,
            [
                ("draft", (raw["isDraft"] == true).then_some(Value::Bool(true))),
                ("head", gh::text(&raw["headRefName"]).map(Into::into)),
                ("base", gh::text(&raw["baseRefName"]).map(Into::into)),
                (
                    "review",
                    Decision::of(&raw["reviewDecision"]).map(|d| d.as_str().into()),
                ),
            ],
        );
    }
    Some(item)
}

/// The open issues or pull requests of `repo`, newest first, from what gh said up to `max_age` seconds ago.
pub async fn list(repo: &Repo, kind: Kind, max_age: u32) -> Result<Value, ExecError> {
    let limit = (LIST_LIMIT + 1).to_string();
    let path = repo.path();
    let fields = match kind {
        Kind::Issues => ISSUE_FIELDS,
        Kind::Pulls => PULL_FIELDS,
    };
    let args = [
        kind.command(),
        "list",
        "--repo",
        &path,
        "--state",
        "open",
        "--limit",
        &limit,
        "--json",
        fields,
    ];
    let options = ReadOptions {
        max_age_seconds: Some(max_age),
        timeout_ms: Some(20_000),
        max_output: Some(8 * 1024 * 1024),
        ..ReadOptions::default()
    };
    let out = match github::read(args, options).await {
        Ok(out) => out,
        // gh: "the 'owner/name' repository has disabled issues"
        Err(e) if kind == Kind::Issues && gh::says(&e.stderr, "repository has disabled issues") => {
            return Ok(
                json!({ "repo": repo.json(), "kind": kind.as_str(), "items": [], "truncated": false, "disabled": true }),
            );
        }
        Err(e) => return Err(e),
    };
    let mut items: Vec<Value> = gh::list(&read_json(&out.stdout)?)
        .iter()
        .filter_map(|raw| Some(item(raw, kind)?.into()))
        .collect();
    let truncated = items.len() > LIST_LIMIT;
    items.truncate(LIST_LIMIT);
    Ok(json!({ "repo": repo.json(), "kind": kind.as_str(), "items": items, "truncated": truncated }))
}

// ---- one issue or pull request ----

/// `gh issue view` / `gh pr view --json …` output as an item; none when it is not one.
fn detail(raw: &Value, kind: Kind) -> Option<Map<String, Value>> {
    let mut item = item(raw, kind)?;
    let state = State::of(&raw["state"]);
    let reason = CloseReason::of(&raw["stateReason"])
        .filter(|r| state == State::Closed && matches!(r, CloseReason::Completed | CloseReason::NotPlanned));
    let assignees: Vec<&str> = gh::list(&raw["assignees"])
        .iter()
        .filter_map(|a| gh::filled(&a["login"]))
        .collect();
    let (comments, left_out) = gh::latest(gh::comments(&raw["comments"]), COMMENTS_MAX);
    let comments: Vec<Value> = comments
        .into_iter()
        .map(|c| {
            object([
                ("author", c.author.map(Into::into)),
                ("createdAt", Some(c.created_at.into())),
                ("body", Some(c.body.into())),
                ("url", c.url.map(Into::into)),
                ("minimized", c.minimized.then_some(Value::Bool(true))),
            ])
        })
        .collect();
    put(
        &mut item,
        [
            ("kind", Some(kind.as_str().into())),
            ("state", Some(state.as_str().into())),
            ("stateReason", reason.map(|r| r.as_str().into())),
            ("closedAt", gh::filled(&raw["closedAt"]).map(Into::into)),
            ("mergedAt", gh::filled(&raw["mergedAt"]).map(Into::into)),
            ("assignees", Some(assignees.into())),
            (
                "body",
                Some(gh::clip(gh::text(&raw["body"]).unwrap_or_default()).into()),
            ),
            ("comments", Some(comments.into())),
            ("commentsLeftOut", (left_out > 0).then(|| left_out.into())),
        ],
    );
    if kind == Kind::Pulls {
        put(&mut item, pull_detail(raw));
    }
    Some(item)
}

/// What only a pull request has.
fn pull_detail(raw: &Value) -> [(&'static str, Option<Value>); 7] {
    let reviews: Vec<Value> = gh::reviews(&raw["reviews"])
        .into_iter()
        .filter(|r| !r.bare)
        .map(|r| {
            object([
                ("author", r.author.map(Into::into)),
                ("submittedAt", Some(r.submitted_at.into())),
                ("state", Some(r.state.as_str().into())),
                ("body", Some(r.body.into())),
            ])
        })
        .collect();
    let number = |v: &Value| gh::num(v).map(gh::json_num);
    let files: Vec<Value> = gh::list(&raw["files"])
        .iter()
        .filter_map(|f| {
            Some(json!({
                "path": gh::filled(&f["path"])?,
                "additions": number(&f["additions"]).unwrap_or(0.into()),
                "deletions": number(&f["deletions"]).unwrap_or(0.into()),
            }))
        })
        .take(FILES_MAX)
        .collect();
    let checks: Vec<Value> = gh::checks(&raw["statusCheckRollup"])
        .into_iter()
        .map(|c| {
            object([
                ("name", Some(c.name.into())),
                ("state", Some(CheckState::as_str(c.state).into())),
                ("url", c.url.map(Into::into)),
            ])
        })
        .collect();
    [
        ("reviews", Some(reviews.into())),
        ("files", Some(files.into())),
        ("additions", number(&raw["additions"])),
        ("deletions", number(&raw["deletions"])),
        ("changedFiles", number(&raw["changedFiles"])),
        ("commits", raw["commits"].as_array().map(|c| c.len().into())),
        ("checks", Some(checks.into())),
    ]
}

/// One issue or pull request of `repo` with its text, comments and (pull requests) reviews, changes and checks, from
/// what gh said up to `max_age` seconds ago.
pub async fn view(repo: &Repo, kind: Kind, number: u32, max_age: u32) -> Result<Value, ExecError> {
    let began = time::now();
    let knows = KNOWS_STATE_REASON.with(Cell::get);
    let out = match read_view(repo, kind, number, max_age, knows).await {
        // Older gh (Debian 13's 2.46) does not know the field: issues are then shown without why they were closed.
        Err(e) if kind == Kind::Issues && knows && e.stderr.contains("Unknown JSON field: \"stateReason\"") => {
            KNOWS_STATE_REASON.with(|k| k.set(false));
            read_view(repo, kind, number, max_age, false).await?
        }
        read => read?,
    };
    let mut item = detail(&read_json(&out)?, kind).ok_or_else(|| {
        let what = if kind == Kind::Issues { "issue" } else { "pull request" };
        odd(format!("gh returned no {what} #{number}"))
    })?;
    let listed = item.get("commits").and_then(Value::as_u64).unwrap_or(0);
    let left = ITEM_MS.saturating_sub(time::now().saturating_sub(began));
    // The count is all it adds: when it cannot be read, the pull request is shown with the commits gh listed.
    if listed >= COMMITS_LISTED as u64
        && left >= 1_000
        && let Some(commits) = count_commits(repo, number, max_age, left).await
    {
        item.insert("commits".into(), commits);
    }
    Ok(item.into())
}

/// `gh issue view` / `gh pr view`.
async fn read_view(repo: &Repo, kind: Kind, number: u32, max_age: u32, reason: bool) -> Result<String, ExecError> {
    let fields = match kind {
        Kind::Pulls => PULL_DETAIL_FIELDS.to_owned(),
        Kind::Issues if reason => ISSUE_DETAIL_FIELDS.to_owned(),
        Kind::Issues => ISSUE_DETAIL_FIELDS.replace(",stateReason", ""),
    };
    let args = [
        kind.command(),
        "view",
        &number.to_string(),
        "--repo",
        &repo.path(),
        "--json",
        &fields,
    ]
    .map(str::to_owned);
    let options = ReadOptions {
        max_age_seconds: Some(max_age),
        timeout_ms: Some(20_000),
        max_output: Some(32 * 1024 * 1024),
        ..ReadOptions::default()
    };
    Ok(github::read(args, options).await?.stdout)
}

/// The number of commits of a pull request, by the REST API.
async fn count_commits(repo: &Repo, number: u32, max_age: u32, timeout_ms: u64) -> Option<Value> {
    let args = ["api".to_owned(), format!("repos/{}/pulls/{number}", repo.path())];
    let options = ReadOptions {
        max_age_seconds: Some(max_age),
        timeout_ms: u32::try_from(timeout_ms).ok(),
        ..ReadOptions::default()
    };
    let out = github::read(args, options).await.ok()?;
    let pull: Value = from_json(&out.stdout).ok()?;
    gh::num(&pull["commits"]).map(gh::json_num)
}
