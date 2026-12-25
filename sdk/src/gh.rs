// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! gh, for the parts that read GitHub: why a call failed and the words for it ([`failure`]), the fields of its JSON,
//! the checks of what comes from a screen ([`number_arg`], [`repo_arg`], …), long text ([`cut`]), and comments, reviews
//! and checks. What to ask gh for, and the answer of a method, are each plugin's own.
//!
//! What each function takes and gives is what the TypeScript of git, github, github-implement, github-review and kanban
//! did (sdk/tests/gh.rs); where they differ, the caller chooses.
//!
//! A field is read as `gh::text(&raw["title"])`: `raw["title"]` is null for a field that is not there, and for any field
//! of what is not an object, and never panics.

#[path = "gh_parts.rs"]
pub mod parts;

use std::collections::HashMap;

use serde_json::Value;
use unicode_segmentation::UnicodeSegmentation;

use crate::error::{ExecError, PluginError};
use crate::js;

// ---- failures ----

/// What a plugin tells apart of gh's failures, over what all do (no gh, too slow, logged out, not found).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tell {
    /// Reads what gh wrote to stdout too, where `gh api` puts GitHub's answer to a failure; a line of JSON is not taken
    /// for gh's words.
    pub stdout: bool,
    /// [`Failure::TooLarge`]; without it, gh stopped for its output counts as too slow.
    pub too_large: bool,
    /// [`Failure::MissingScope`].
    pub scopes: bool,
    /// Takes "Bad credentials" (a login GitHub no longer accepts) as [`Failure::LoggedOut`].
    pub bad_credentials: bool,
    /// [`Failure::NoSuchNumber`].
    pub numbers: Numbers,
    /// [`Failure::NoSuchName`].
    pub names: bool,
}

/// The numbers GitHub does not find that are told apart from a repository it does not find.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Numbers {
    #[default]
    None,
    PullRequests,
    IssuesAndPullRequests,
}

/// Why a call of gh failed.
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// gasho-daemon's own words, for the person.
    ForPerson(String),
    /// The working server has no gh.
    NotInstalled,
    /// Stopped for writing more than it may.
    TooLarge,
    /// Stopped for taking too long.
    TimedOut,
    /// gh's login lacks this scope ([`scope_command`] adds it).
    MissingScope(&'static str),
    /// gh is not logged in.
    LoggedOut,
    /// No issue or pull request has the number.
    NoSuchNumber,
    /// The repository has no label or person of this name.
    NoSuchName { what: Option<Name>, name: String },
    /// GitHub has no such repository (or thing), or gh's login may not see it.
    NotFound,
    /// Anything else, GitHub's hourly limit too: the first line of gh's words, whole.
    Other(String),
}

/// What a name GitHub did not find is of, when gh says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Name {
    Label,
    Assignee,
    Reviewer,
}

/// Why the call of gh failed with `e`, telling apart what `tell` says.
pub fn failure(e: &ExecError, tell: Tell) -> Failure {
    if e.for_person {
        return Failure::ForPerson(e.message.clone());
    }
    if e.not_found {
        return Failure::NotInstalled;
    }
    if tell.too_large && too_large(e) {
        return Failure::TooLarge;
    }
    if e.killed {
        return Failure::TimedOut;
    }
    let text = if tell.stdout { all_text(e) } else { error_text(e) };
    let says = |words: &str| says(&text, words);
    if tell.scopes
        && let Some(scope) = missing_scope(&text)
    {
        return Failure::MissingScope(scope);
    }
    // Not "authentication" alone: the message has the command, and so the repository's name.
    if ["gh auth login", "not logged in", "authentication required"]
        .into_iter()
        .any(says)
        || (tell.bad_credentials && says("Bad credentials"))
    {
        return Failure::LoggedOut;
    }
    let no_number = match tell.numbers {
        Numbers::None => false,
        Numbers::PullRequests => not_a_pull_in(&text),
        Numbers::IssuesAndPullRequests => [
            "a issue",
            "an issue",
            "a pullrequest",
            "an pullrequest",
            "a pull request",
            "an pull request",
        ]
        .into_iter()
        .any(|what| says(&format!("Could not resolve to {what}"))),
    };
    if no_number {
        return Failure::NoSuchNumber;
    }
    if tell.names
        && let Some(name) = name_not_found(&text)
    {
        let what = [
            ("could not add label", Name::Label),
            ("could not assign user", Name::Assignee),
            ("could not request reviewer", Name::Reviewer),
        ];
        return Failure::NoSuchName {
            what: what.into_iter().find(|(words, _)| says(words)).map(|(_, n)| n),
            name: name.into(),
        };
    }
    if ["Could not resolve to a Repository", "HTTP 404", "not found"]
        .into_iter()
        .any(says)
    {
        return Failure::NotFound;
    }
    let first = text
        .split('\n')
        .map(js::trim)
        .find(|l| !l.is_empty() && !l.starts_with("Command failed") && !(tell.stdout && l.starts_with('{')));
    Failure::Other(first.unwrap_or("原因が分かりません").into())
}

impl Failure {
    /// The words for the person looking at the screen, as most of the plugins have them; `lead` is what could not be
    /// done ("GitHub から読み込めませんでした"), before gh's own words. A plugin with other words for a kind matches it first.
    pub fn message(&self, lead: &str) -> String {
        match self {
            Self::ForPerson(message) => message.clone(),
            Self::NotInstalled => "この working server に GitHub CLI（gh）がありません。gh を入れて、gh auth login でログインしてください。".into(),
            Self::TooLarge => "GitHub からの答えが大きすぎて、読み込めませんでした。GitHub で開いてください。".into(),
            Self::TimedOut => "GitHub からの応答が遅く、読み込めませんでした。".into(),
            Self::MissingScope(scope) => format!(
                "gh のログインに {scope} の権限がありません。working server で {} を実行してください。",
                scope_command(scope)
            ),
            Self::LoggedOut => "この working server の GitHub CLI（gh）がログインしていません。working server で gh auth login を実行してください。".into(),
            Self::NoSuchNumber => "この番号の Issue や Pull request は見つかりません。".into(),
            Self::NoSuchName { what, name } => {
                let what = match what {
                    Some(Name::Label) => "ラベル",
                    Some(Name::Assignee) => "担当者",
                    Some(Name::Reviewer) => "レビュアー",
                    None => "",
                };
                format!("{what}「{}」が、このリポジトリで見つかりません。", cut(name, 100, ""))
            }
            Self::NotFound => "GitHub でこのリポジトリを読めませんでした。gh でログインしているアカウントに権限がないか、リポジトリがありません。".into(),
            Self::Other(line) => format!("{lead}：{}", cut(line, 200, "")),
        }
    }
}

/// What a failed gh said: stderr, and the message (which has the command and stderr again).
pub fn error_text(e: &ExecError) -> String {
    format!("{}\n{}", e.stderr, e.message)
}

/// The same with what it wrote to stdout, where `gh api` puts GitHub's answer.
pub fn all_text(e: &ExecError) -> String {
    format!("{}\n{}\n{}", e.stderr, e.stdout, e.message)
}

/// Whether `text` has `words`, with the letters of ASCII in any case.
pub fn says(text: &str, words: &str) -> bool {
    text.as_bytes()
        .windows(words.len().max(1))
        .any(|w| w.eq_ignore_ascii_case(words.as_bytes()))
}

/// Whether gh was stopped for its output: `killed` is true then as when it took too long, and only the message tells.
pub fn too_large(e: &ExecError) -> bool {
    e.message
        .split(js::ends_line)
        .any(|l| l.ends_with("(output too large)"))
}

/// The scope that gh's login lacks, of those the plugins read with, when `text` ([`all_text`], or the errors of an
/// answer of GraphQL) says so.
pub fn missing_scope(text: &str) -> Option<&'static str> {
    // GraphQL: "… requires one of the following scopes: ['read:project'] …"; REST: "You need at least read:packages
    // scope …".
    ["read:project", "read:packages"].into_iter().find(|scope| {
        text.contains(&format!("'{scope}'"))
            || says(text, &format!("need at least {scope}"))
            || says(text, &format!("{scope} scope"))
    })
}

/// The command that adds `scope` to gh's login.
pub fn scope_command(scope: &str) -> String {
    format!("gh auth refresh -h github.com -s {scope}")
}

/// The field of `--json` that gh is older than, when that is why it failed: gh names only the first it does not know.
pub fn unknown_json_field(e: &ExecError) -> Option<String> {
    let text = error_text(e);
    text.match_indices("Unknown JSON field: \"").find_map(|(at, words)| {
        let (field, _) = text[at + words.len()..].split_once('"')?;
        (!field.is_empty()).then(|| field.to_owned())
    })
}

/// Whether gh failed because the number is not a pull request's (an issue's, or nothing's).
pub fn not_a_pull(e: &ExecError) -> bool {
    not_a_pull_in(&error_text(e))
}

fn not_a_pull_in(text: &str) -> bool {
    says(text, "Could not resolve to a PullRequest")
}

/// The name gh did not find among the repository's labels, people, teams, milestones or projects: "could not add label:
/// 'x' not found" when an issue or pull request is made, only "'x' not found" when one is edited. A name may have a "'".
fn name_not_found(text: &str) -> Option<&str> {
    text.split(js::ends_line).find_map(|line| {
        let line = line.trim_end_matches(js::is_space).strip_suffix("' not found")?;
        let named = |from: usize| line.get(from..).filter(|name| !name.is_empty());
        let first = line.starts_with('\'').then(|| named(1)).flatten();
        first.or_else(|| line.match_indices(": '").find_map(|(at, open)| named(at + open.len())))
    })
}

// ---- the fields of gh's JSON ----

/// Text, "" too; None for anything else.
pub fn text(v: &Value) -> Option<&str> {
    v.as_str()
}

/// Text that is not "".
pub fn filled(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty())
}

/// A number, as JavaScript has it.
pub fn num(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| n.is_finite())
}

/// A number as JavaScript writes it to JSON: 12, not 12.0.
pub fn json_num(n: f64) -> Value {
    // Whole numbers are written digit by digit up to 2^53, past which not every one is a number of JavaScript's.
    if n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_992.0 {
        Value::from(n as i64)
    } else {
        Value::from(n)
    }
}

/// The items of a list; none for anything else.
pub fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

/// The login of an account (`author`, an item of `assignees`).
pub fn login(v: &Value) -> Option<&str> {
    text(&v["login"])
}

/// A link that may be shown in a browser: https only.
pub fn https_url(v: &Value) -> Option<&str> {
    text(v).filter(|s| s.starts_with("https://"))
}

/// A link to a page on github.com.
pub fn github_url(v: &Value) -> Option<&str> {
    text(v).filter(|s| s.starts_with("https://github.com/"))
}

/// A label's color as GitHub gives it (6 hex digits).
pub fn label_color(v: &Value) -> Option<&str> {
    text(v).filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// A label of an issue or a pull request.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub name: String,
    pub color: Option<String>,
}

/// The labels of `--json labels`, or the nodes of GraphQL's; those without a name are left out. (The git plugin keeps
/// one named "", which the others leave out.)
pub fn labels(v: &Value) -> Vec<Label> {
    list(v)
        .iter()
        .filter_map(|l| {
            Some(Label {
                name: text(&l["name"])?.into(),
                color: label_color(&l["color"]).map(Into::into),
            })
        })
        .collect()
}

/// Text in capitals, as the names of GitHub's enumerations are compared.
fn upper(v: &Value) -> Option<String> {
    text(v).map(str::to_uppercase)
}

/// The state of an issue or a pull request.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Open,
    Closed,
    Merged,
}

impl State {
    /// In any case; open when it is neither of the others.
    pub fn of(v: &Value) -> Self {
        match upper(v).as_deref() {
            Some("MERGED") => Self::Merged,
            Some("CLOSED") => Self::Closed,
            _ => Self::Open,
        }
    }

    /// As GraphQL gives it (OPEN, CLOSED, MERGED); None for anything else.
    pub fn exact(v: &Value) -> Option<Self> {
        match text(v)? {
            "OPEN" => Some(Self::Open),
            "CLOSED" => Some(Self::Closed),
            "MERGED" => Some(Self::Merged),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Closed => "closed",
            Self::Merged => "merged",
        }
    }
}

/// Why an issue was closed. (The git plugin does not show Duplicate.)
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CloseReason {
    Completed,
    NotPlanned,
    Duplicate,
}

impl CloseReason {
    /// An issue's stateReason; None for any other (REOPENED, none).
    pub fn of(v: &Value) -> Option<Self> {
        match upper(v)?.as_str() {
            "COMPLETED" => Some(Self::Completed),
            "NOT_PLANNED" => Some(Self::NotPlanned),
            "DUPLICATE" => Some(Self::Duplicate),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::NotPlanned => "not_planned",
            Self::Duplicate => "duplicate",
        }
    }
}

/// What a pull request's reviews come to (reviewDecision).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Decision {
    Approved,
    ChangesRequested,
    ReviewRequired,
}

impl Decision {
    /// None when the repository asks for no review ("" or null).
    pub fn of(v: &Value) -> Option<Self> {
        match text(v)? {
            "APPROVED" => Some(Self::Approved),
            "CHANGES_REQUESTED" => Some(Self::ChangesRequested),
            "REVIEW_REQUIRED" => Some(Self::ReviewRequired),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Approved => "approved",
            Self::ChangesRequested => "changes_requested",
            Self::ReviewRequired => "review_required",
        }
    }
}

// ---- what comes from a screen ----

/// The largest number taken for an issue or a pull request.
const NUMBER_MAX: f64 = 1e9;
/// The largest whole number JavaScript counts to without a gap.
const SAFE_MAX: f64 = 9_007_199_254_740_991.0;

fn whole(n: Option<f64>, max: f64) -> Option<f64> {
    n.filter(|n| n.fract() == 0.0 && (1.0..=max).contains(n))
}

/// The number of an issue or a pull request.
pub fn number_arg(v: &Value) -> Result<u32, PluginError> {
    whole(num(v), NUMBER_MAX)
        .map(|n| n as u32)
        .ok_or_else(|| PluginError::user("番号が正しくありません。"))
}

/// The same, from text too, as JavaScript's `Number` reads it.
pub fn number_or_text_arg(v: &Value) -> Result<u32, PluginError> {
    match text(v) {
        Some(t) => number_arg(&Value::from(js::number(t))),
        None => number_arg(v),
    }
}

/// The id or the number of a run, a job or a project, which may be past 10^9, from a number or its digits. `what` is
/// what it is of, in the words for the person.
pub fn id_arg(v: &Value, what: &str) -> Result<u64, PluginError> {
    let digits = text(v).filter(|t| (1..=16).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit()));
    whole(digits.map_or_else(|| num(v), |t| t.parse().ok()), SAFE_MAX)
        .map(|n| n as u64)
        .ok_or_else(|| PluginError::user(format!("{what}が正しくありません。")))
}

fn is_name(text: &str) -> bool {
    text.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

/// owner/name of a GitHub repository; never something gh would take as a flag.
pub fn repo_arg(v: &Value) -> Result<&str, PluginError> {
    let part = |s: &str| (1..=100).contains(&s.len()) && is_name(s);
    text(v)
        .filter(|t| !t.starts_with('-') && t.split_once('/').is_some_and(|(o, n)| part(o) && part(n)))
        .ok_or_else(|| PluginError::user("リポジトリの指定が正しくありません。"))
}

/// owner/name of the repository of a session, checked before it reaches gh: a login (letters, digits and hyphens, not
/// starting with one) and a repository's name (letters, digits, ".", "_" and "-", not starting with "-").
pub fn repo_of(owner: &str, name: &str) -> Result<String, PluginError> {
    let login = (1..=39).contains(&owner.len())
        && !owner.starts_with('-')
        && owner.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let named = (1..=100).contains(&name.len()) && !name.starts_with('-') && is_name(name);
    if !login || !named || name == "." || name == ".." {
        return Err(PluginError::user(
            "このリポジトリの名前は GitHub のものとして読めません。",
        ));
    }
    Ok(format!("{owner}/{name}"))
}

/// The name of a branch as git allows it (roughly); None when none is given.
pub fn branch_arg(v: &Value) -> Result<Option<&str>, PluginError> {
    if v.is_null() || text(v) == Some("") {
        return Ok(None);
    }
    let odd = |c: char| js::is_space(c) || "~^:?*[\\\0".contains(c);
    text(v)
        .filter(|b| {
            let short = b.encode_utf16().count() <= 250;
            short && !b.starts_with('-') && !b.contains(odd) && !b.contains("..") && !b.contains("@{")
        })
        .map(Some)
        .ok_or_else(|| PluginError::user("ブランチの指定が正しくありません。"))
}

// ---- long text ----

/// The most of a comment, a review or a body that is sent to a screen, in UTF-16 units.
pub const TEXT_MAX: usize = 60_000;
/// Ends text that [`clip`] cut: github-implement's screen does not edit a comment that ends so, as saving it would lose
/// the rest.
pub const CUT_NOTE: &str = "\n\n…（長いので、ここから先は GitHub で読んでください）";

/// `text`, or when it is longer than `max` UTF-16 units, its start up to there between characters as shown (an emoji is
/// never cut in two) and `more`.
pub fn cut(text: &str, max: usize, more: &str) -> String {
    // Each byte is at most one unit.
    if text.len() <= max || text.encode_utf16().count() <= max {
        return text.into();
    }
    let mut units = 0;
    let end = text
        .grapheme_indices(true)
        .find(|(_, shown)| {
            units += shown.encode_utf16().count();
            units > max
        })
        .map_or(text.len(), |(at, _)| at);
    format!("{}{more}", &text[..end])
}

/// A comment, a review or a body as it is sent to a screen: up to [`TEXT_MAX`], with [`CUT_NOTE`] when cut.
pub fn clip(text: &str) -> String {
    cut(text, TEXT_MAX, CUT_NOTE)
}

// ---- comments and reviews ----

/// A comment on an issue or a pull request.
#[derive(Clone, Debug, PartialEq)]
pub struct Comment {
    pub author: Option<String>,
    pub created_at: String,
    /// Clipped ([`clip`]); "" when minimized.
    pub body: String,
    pub url: Option<String>,
    /// Hidden on GitHub (spam, outdated, …).
    pub minimized: bool,
}

/// The comments of `--json comments`, oldest first.
pub fn comments(v: &Value) -> Vec<Comment> {
    list(v)
        .iter()
        .filter_map(|c| {
            let minimized = c["isMinimized"] == true;
            Some(Comment {
                author: filled(&c["author"]["login"]).map(Into::into),
                created_at: filled(&c["createdAt"])?.into(),
                body: text(&c["body"]).filter(|_| !minimized).map(clip).unwrap_or_default(),
                url: https_url(&c["url"]).map(Into::into),
                minimized,
            })
        })
        .collect()
}

/// The last `max` of `all`, and how many are left out.
pub fn latest<T>(mut all: Vec<T>, max: usize) -> (Vec<T>, usize) {
    let left_out = all.len().saturating_sub(max);
    all.drain(..left_out);
    (all, left_out)
}

/// What a review says of the pull request.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReviewState {
    Approved,
    ChangesRequested,
    Commented,
    Dismissed,
    Pending,
}

impl ReviewState {
    pub fn of(v: &Value) -> Option<Self> {
        match upper(v)?.as_str() {
            "APPROVED" => Some(Self::Approved),
            "CHANGES_REQUESTED" => Some(Self::ChangesRequested),
            "COMMENTED" => Some(Self::Commented),
            "DISMISSED" => Some(Self::Dismissed),
            "PENDING" => Some(Self::Pending),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Approved => "approved",
            Self::ChangesRequested => "changes_requested",
            Self::Commented => "commented",
            Self::Dismissed => "dismissed",
            Self::Pending => "pending",
        }
    }
}

/// A review of a pull request.
#[derive(Clone, Debug, PartialEq)]
pub struct Review {
    pub id: Option<String>,
    pub author: Option<String>,
    pub submitted_at: String,
    pub state: ReviewState,
    /// Clipped ([`clip`]).
    pub body: String,
    /// It only holds comments on lines of the code, and says nothing itself. (The git plugin leaves these out.)
    pub bare: bool,
}

/// The reviews of `--json reviews`.
pub fn reviews(v: &Value) -> Vec<Review> {
    list(v)
        .iter()
        .filter_map(|r| {
            let state = ReviewState::of(&r["state"])?;
            let body = text(&r["body"]).unwrap_or_default();
            Some(Review {
                id: filled(&r["id"]).map(Into::into),
                author: filled(&r["author"]["login"]).map(Into::into),
                submitted_at: filled(&r["submittedAt"])?.into(),
                state,
                body: clip(body),
                bare: state == ReviewState::Commented && js::trim(body).is_empty(),
            })
        })
        .collect()
}

// ---- checks ----

/// How a check run or a commit status stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CheckState {
    Success,
    Failure,
    Pending,
    Skipped,
    Cancelled,
    Neutral,
}

impl CheckState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Failure => "failure",
            Self::Pending => "pending",
            Self::Skipped => "skipped",
            Self::Cancelled => "cancelled",
            Self::Neutral => "neutral",
        }
    }
}

/// A check of a pull request's latest commit.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    pub name: String,
    pub state: CheckState,
    pub url: Option<String>,
    /// A commit status's words ([`context_checks`] only).
    pub description: Option<String>,
    /// When it began, in milliseconds since 1970: 0 when it ended without having, None when it has not yet.
    pub started_at: Option<i64>,
}

/// The state of an item of `--json statusCheckRollup`, as git and github-implement sum it up: a cancelled one is
/// [`CheckState::Cancelled`], and a conclusion that is not known has failed.
pub fn check_state(c: &Value) -> CheckState {
    if let Some(state) = upper(&c["state"]).filter(|s| !s.is_empty()) {
        return match state.as_str() {
            "SUCCESS" => CheckState::Success,
            "FAILURE" | "ERROR" => CheckState::Failure,
            _ => CheckState::Pending,
        };
    }
    if !is_completed(c) {
        return CheckState::Pending;
    }
    match upper(&c["conclusion"]).as_deref() {
        Some("SUCCESS") => CheckState::Success,
        Some("SKIPPED") => CheckState::Skipped,
        Some("CANCELLED") => CheckState::Cancelled,
        Some("NEUTRAL" | "STALE") => CheckState::Neutral,
        _ => CheckState::Failure,
    }
}

fn is_completed(c: &Value) -> bool {
    upper(&c["status"]).as_deref() == Some("COMPLETED")
}

/// See [`Check::started_at`]. gh gives "0001-01-01T00:00:00Z" for one without a time.
fn started_at(at: &Value, has_ended: bool) -> Option<i64> {
    let at = text(at).and_then(js::time).filter(|at| *at > 0);
    at.or(has_ended.then_some(0))
}

/// The last run of each check of a statusCheckRollup, in the order given, as `gh pr checks` counts them: GitHub gives
/// the runs before it too, such as one cancelled and run again. `key` is what tells one check from another.
pub fn last_runs<'a>(rollup: &'a Value, key: impl Fn(&'a Value) -> Vec<&'a Value>) -> Vec<&'a Value> {
    let runs: Vec<(&Value, String, i64)> = list(rollup)
        .iter()
        .map(|c| {
            // One that has not started yet is the last.
            let at = started_at(&c["startedAt"], is_completed(c)).unwrap_or(i64::MAX);
            let key: Vec<String> = key(c).into_iter().map(Value::to_string).collect();
            (c, key.join(","), at)
        })
        .collect();
    let mut last: HashMap<&str, i64> = HashMap::new();
    for (_, key, at) in &runs {
        let latest = last.entry(key).or_default();
        *latest = (*latest).max(*at);
    }
    runs.iter()
        .filter(|(_, key, at)| last.get(key.as_str()) == Some(at))
        .map(|(c, _, _)| *c)
        .collect()
}

fn with_workflow(workflow: Option<&str>, name: &str) -> String {
    match workflow {
        Some(workflow) if workflow != name => format!("{workflow} / {name}"),
        _ => name.into(),
    }
}

/// The checks of `--json statusCheckRollup`: the last run of each, told by its name and workflow (gh does not say here
/// which event a run is of), named "workflow / name", with the cancelled apart ([`check_state`]).
pub fn checks(rollup: &Value) -> Vec<Check> {
    last_runs(rollup, |c| vec![&c["name"], &c["context"], &c["workflowName"]])
        .into_iter()
        .filter_map(|c| {
            let name = text(&c["name"])
                .or_else(|| text(&c["context"]))
                .filter(|n| !n.is_empty())?;
            Some(Check {
                name: with_workflow(filled(&c["workflowName"]), name),
                state: check_state(c),
                url: https_url(&c["detailsUrl"])
                    .or_else(|| https_url(&c["targetUrl"]))
                    .map(Into::into),
                description: None,
                started_at: started_at(&c["startedAt"], is_completed(c)),
            })
        })
        .collect()
}

/// The checks of GraphQL's `statusCheckRollup { contexts { nodes } }`, as github-review sums them up: all of them, named
/// "workflow / name" where the query asks for `checkSuite { workflowRun { workflow { name } } }` (jobs of two workflows may
/// have the same name), and by their own names otherwise. A cancelled one is [`CheckState::Cancelled`], as in
/// [`check_state`]: whether a pull request may be merged with one is the plugin's to say. An outcome that is not known is
/// [`CheckState::Neutral`].
pub fn context_checks(nodes: &Value) -> Vec<Check> {
    let outcome = |v: &Value| match text(v) {
        Some("SUCCESS") => CheckState::Success,
        Some("FAILURE" | "TIMED_OUT" | "ACTION_REQUIRED" | "STARTUP_FAILURE" | "ERROR") => CheckState::Failure,
        Some("CANCELLED") => CheckState::Cancelled,
        Some("SKIPPED") => CheckState::Skipped,
        Some("PENDING" | "EXPECTED") => CheckState::Pending,
        _ => CheckState::Neutral,
    };
    list(nodes)
        .iter()
        .filter_map(|n| {
            let (name, state, url, description) = match text(&n["__typename"])? {
                // A run that has not completed has no conclusion yet.
                "CheckRun" if text(&n["status"]) != Some("COMPLETED") => {
                    (&n["name"], CheckState::Pending, &n["detailsUrl"], None)
                }
                "CheckRun" => (&n["name"], outcome(&n["conclusion"]), &n["detailsUrl"], None),
                "StatusContext" => (
                    &n["context"],
                    outcome(&n["state"]),
                    &n["targetUrl"],
                    filled(&n["description"]),
                ),
                _ => return None,
            };
            let workflow = filled(&n["checkSuite"]["workflowRun"]["workflow"]["name"]);
            Some(Check {
                name: with_workflow(workflow, filled(name)?),
                state,
                url: https_url(url).map(Into::into),
                description: description.map(Into::into),
                started_at: started_at(&n["startedAt"], state != CheckState::Pending),
            })
        })
        .collect()
}

/// The state of all the checks together (GraphQL's `statusCheckRollup { state }`): success, failure or pending.
pub fn rollup_state(v: &Value) -> Option<CheckState> {
    match text(v)? {
        "SUCCESS" => Some(CheckState::Success),
        "FAILURE" | "ERROR" => Some(CheckState::Failure),
        "PENDING" | "EXPECTED" => Some(CheckState::Pending),
        _ => None,
    }
}
