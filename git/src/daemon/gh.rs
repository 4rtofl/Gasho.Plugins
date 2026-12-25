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
use gasho_plugin::gh::{self, Check, CloseReason, Comment, Decision, Label, Numbers, Review, State, Tell};
use gasho_plugin::text::from_json;
use gasho_plugin::time;
use gasho_plugin::view::GithubRepo;
use serde_json::{Value, json};

use crate::place::Kind;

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
const COMMITS_LISTED: f64 = 100.0;
/// What reading one item may take in all, within the item read's 25 seconds (gasho-plugin.json).
const ITEM_MS: u64 = 23_000;
/// Comments per item, and files per pull request.
const COMMENTS_MAX: usize = 200;
const FILES_MAX: usize = 300;

gasho_plugin::part_static! {
    /// Whether gh knows the field `stateReason` of `gh issue view --json`; false once it said it does not.
    static KNOWS_STATE_REASON: Cell<bool> = Cell::new(true);
}

impl Kind {
    /// gh's command.
    fn command(self) -> &'static str {
        match self {
            Self::Issues => "issue",
            Self::Pulls => "pr",
        }
    }
}

/// A repository of GitHub.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Repo {
    pub owner: String,
    pub name: String,
}

impl From<&GithubRepo> for Repo {
    fn from(r: &GithubRepo) -> Self {
        Self {
            owner: r.owner.clone(),
            name: r.name.clone(),
        }
    }
}

impl Repo {
    /// owner/name.
    pub fn path(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }

    pub fn url(&self) -> String {
        format!("https://github.com/{}", self.path())
    }

    pub fn json(&self) -> Value {
        json!({ "owner": self.owner, "name": self.name, "url": self.url() })
    }
}

/// The open issues or pull requests of a repository, newest first.
#[derive(Clone, Debug, PartialEq)]
pub struct List {
    pub items: Vec<Item>,
    /// More are open than are here.
    pub truncated: bool,
    /// Issues are turned off in the repository (as in a fork, by default): there is no list.
    pub disabled: bool,
}

/// An issue or a pull request, as a list has it.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub number: f64,
    pub title: String,
    pub url: String,
    pub author: Option<String>,
    /// As GitHub writes a time ("2026-12-22T16:47:39Z").
    pub created_at: String,
    pub updated_at: String,
    pub labels: Vec<Label>,
    // Of a pull request:
    pub draft: bool,
    pub head: Option<String>,
    pub base: Option<String>,
    pub review: Option<Decision>,
}

/// One issue or pull request with its text and conversation.
#[derive(Clone, Debug, PartialEq)]
pub struct Detail {
    pub item: Item,
    pub kind: Kind,
    pub state: State,
    pub reason: Option<CloseReason>,
    pub closed_at: Option<String>,
    pub merged_at: Option<String>,
    pub assignees: Vec<String>,
    pub body: String,
    /// The last ones, oldest first.
    pub comments: Vec<Comment>,
    /// How many older comments are not here.
    pub comments_left_out: usize,
    pub pull: Option<Pull>,
}

/// What only a pull request has.
#[derive(Clone, Debug, PartialEq)]
pub struct Pull {
    /// Those that say something.
    pub reviews: Vec<Review>,
    pub files: Vec<File>,
    pub additions: Option<f64>,
    pub deletions: Option<f64>,
    pub changed_files: Option<f64>,
    pub commits: Option<f64>,
    pub checks: Vec<Check>,
}

/// A file that a pull request changes.
#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub path: String,
    pub additions: f64,
    pub deletions: f64,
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

/// An item of `gh issue list` / `gh pr list --json …`; none when it is malformed.
fn item(raw: &Value, kind: Kind) -> Option<Item> {
    let owned = |v: &Value| gh::text(v).map(str::to_owned);
    let of_pull = |v: &Value| owned(v).filter(|_| kind == Kind::Pulls);
    Some(Item {
        number: gh::num(&raw["number"])?,
        title: owned(&raw["title"])?,
        // Shown as links in browsers: only pages on github.com.
        url: gh::github_url(&raw["url"])?.to_owned(),
        author: gh::login(&raw["author"]).map(str::to_owned),
        created_at: owned(&raw["createdAt"]).unwrap_or_default(),
        updated_at: owned(&raw["updatedAt"]).unwrap_or_default(),
        labels: gh::labels(&raw["labels"]),
        draft: kind == Kind::Pulls && raw["isDraft"] == true,
        head: of_pull(&raw["headRefName"]),
        base: of_pull(&raw["baseRefName"]),
        review: Decision::of(&raw["reviewDecision"]).filter(|_| kind == Kind::Pulls),
    })
}

/// The open issues or pull requests of `repo`, newest first, from what gh said up to `max_age` seconds ago.
pub async fn list(repo: &Repo, kind: Kind, max_age: u32) -> Result<List, ExecError> {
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
            return Ok(List {
                items: Vec::new(),
                truncated: false,
                disabled: true,
            });
        }
        Err(e) => return Err(e),
    };
    let mut items: Vec<Item> = gh::list(&read_json(&out.stdout)?)
        .iter()
        .filter_map(|raw| item(raw, kind))
        .collect();
    let truncated = items.len() > LIST_LIMIT;
    items.truncate(LIST_LIMIT);
    Ok(List {
        items,
        truncated,
        disabled: false,
    })
}

// ---- one issue or pull request ----

/// `gh issue view` / `gh pr view --json …` output as an item; none when it is not one.
fn detail(raw: &Value, kind: Kind) -> Option<Detail> {
    let state = State::of(&raw["state"]);
    let filled = |v: &Value| gh::filled(v).map(str::to_owned);
    let (comments, comments_left_out) = gh::latest(gh::comments(&raw["comments"]), COMMENTS_MAX);
    Some(Detail {
        item: item(raw, kind)?,
        kind,
        state,
        reason: CloseReason::of(&raw["stateReason"]).filter(|_| state == State::Closed),
        closed_at: filled(&raw["closedAt"]),
        merged_at: filled(&raw["mergedAt"]),
        assignees: gh::list(&raw["assignees"])
            .iter()
            .filter_map(|a| filled(&a["login"]))
            .collect(),
        body: gh::clip(gh::text(&raw["body"]).unwrap_or_default()),
        comments,
        comments_left_out,
        pull: (kind == Kind::Pulls).then(|| pull(raw)),
    })
}

fn pull(raw: &Value) -> Pull {
    let file = |f: &Value| {
        Some(File {
            path: gh::filled(&f["path"])?.to_owned(),
            additions: gh::num(&f["additions"]).unwrap_or(0.0),
            deletions: gh::num(&f["deletions"]).unwrap_or(0.0),
        })
    };
    Pull {
        reviews: gh::reviews(&raw["reviews"]).into_iter().filter(|r| !r.bare).collect(),
        files: gh::list(&raw["files"])
            .iter()
            .filter_map(file)
            .take(FILES_MAX)
            .collect(),
        additions: gh::num(&raw["additions"]),
        deletions: gh::num(&raw["deletions"]),
        changed_files: gh::num(&raw["changedFiles"]),
        #[expect(clippy::cast_precision_loss, reason = "gh lists 100 at most")]
        commits: raw["commits"].as_array().map(|c| c.len() as f64),
        checks: gh::checks(&raw["statusCheckRollup"]),
    }
}

/// One issue or pull request of `repo` with its text, comments and (pull requests) reviews, changes and checks, from
/// what gh said up to `max_age` seconds ago.
pub async fn view(repo: &Repo, kind: Kind, number: u32, max_age: u32) -> Result<Detail, ExecError> {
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
    let left = ITEM_MS.saturating_sub(time::now().saturating_sub(began));
    // The count is all it adds: when it cannot be read, the pull request is shown with the commits gh listed.
    if let Some(pull) = &mut item.pull
        && pull.commits.is_some_and(|n| n >= COMMITS_LISTED)
        && left >= 1_000
        && let Some(commits) = count_commits(repo, number, max_age, left).await
    {
        pull.commits = Some(commits);
    }
    Ok(item)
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
async fn count_commits(repo: &Repo, number: u32, max_age: u32, timeout_ms: u64) -> Option<f64> {
    let args = ["api".to_owned(), format!("repos/{}/pulls/{number}", repo.path())];
    let options = ReadOptions {
        max_age_seconds: Some(max_age),
        timeout_ms: u32::try_from(timeout_ms).ok(),
        ..ReadOptions::default()
    };
    let out = github::read(args, options).await.ok()?;
    let pull: Value = from_json(&out.stdout).ok()?;
    gh::num(&pull["commits"])
}
