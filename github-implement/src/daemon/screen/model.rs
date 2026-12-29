// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the operations of [`crate::ops`] answer, as an item's screen draws it. What an answer leaves out is none, or
//! empty: the screen shows then what it shows of an item without it.

use std::collections::BTreeMap;

use gasho_plugin::gh::{self, CheckState, CloseReason, Decision, Label, ReviewState, State};
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::gh::Kind;

fn kind<'de, D: Deserializer<'de>>(d: D) -> Result<Kind, D::Error> {
    Ok(match String::deserialize(d)?.as_str() {
        "pulls" => Kind::Pulls,
        _ => Kind::Issues,
    })
}

fn state<'de, D: Deserializer<'de>>(d: D) -> Result<State, D::Error> {
    Ok(State::of(&Value::deserialize(d)?))
}

fn reason<'de, D: Deserializer<'de>>(d: D) -> Result<Option<CloseReason>, D::Error> {
    Ok(CloseReason::of(&Value::deserialize(d)?))
}

fn decision<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Decision>, D::Error> {
    let of = Option::<String>::deserialize(d)?;
    Ok(of.and_then(|of| Decision::of(&of.to_uppercase().into())))
}

fn review_state<'de, D: Deserializer<'de>>(d: D) -> Result<ReviewState, D::Error> {
    ReviewState::of(&Value::deserialize(d)?).ok_or_else(|| D::Error::custom("no state of a review"))
}

fn check_state<'de, D: Deserializer<'de>>(d: D) -> Result<CheckState, D::Error> {
    let of = String::deserialize(d)?;
    let all = [
        CheckState::Success,
        CheckState::Failure,
        CheckState::Pending,
        CheckState::Skipped,
        CheckState::Cancelled,
        CheckState::Neutral,
    ];
    let state = all.into_iter().find(|s| s.as_str() == of);
    state.ok_or_else(|| D::Error::custom("no state of a check"))
}

fn labels<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Label>, D::Error> {
    Ok(gh::labels(&Value::deserialize(d)?))
}

fn label<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Label>, D::Error> {
    let one = Value::Array(vec![Value::deserialize(d)?]);
    Ok(gh::labels(&one).pop())
}

/// One issue or pull request with its text and conversation ("item").
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    #[serde(deserialize_with = "kind")]
    pub kind: Kind,
    pub number: u32,
    pub title: String,
    pub url: String,
    pub author: Option<String>,
    /// ISO 8601, as every time here.
    pub created_at: String,
    pub updated_at: String,
    #[serde(default, deserialize_with = "labels")]
    pub labels: Vec<Label>,
    #[serde(deserialize_with = "state")]
    pub state: State,
    #[serde(default, deserialize_with = "reason")]
    pub state_reason: Option<CloseReason>,
    #[serde(default)]
    pub assignees: Vec<String>,
    #[serde(default)]
    pub body: String,
    /// Oldest first, without the `comments_left_out` oldest.
    #[serde(default)]
    pub comments: Vec<Comment>,
    #[serde(default)]
    pub comments_left_out: u32,
    #[serde(default)]
    pub draft: bool,
    pub head: Option<String>,
    /// The commit of its head.
    pub head_oid: Option<String>,
    pub base: Option<String>,
    #[serde(default, deserialize_with = "decision")]
    pub review: Option<Decision>,
    #[serde(default)]
    pub reviews: Vec<Review>,
    #[serde(default)]
    pub reviews_left_out: u32,
    pub additions: Option<u64>,
    pub deletions: Option<u64>,
    #[serde(default)]
    pub reviewers: Vec<Reviewer>,
    pub milestone: Option<Milestone>,
    /// Of an issue.
    #[serde(default)]
    pub pinned: bool,
    pub changed_files: Option<u64>,
    /// Oldest first, the 100 oldest at most.
    #[serde(default)]
    pub commits: Vec<Commit>,
    /// How many it has, read only when it may have more than `commits`.
    pub commits_total: Option<u64>,
    /// Of its latest commit: the last run of each.
    #[serde(default)]
    pub checks: Vec<Check>,
    /// When each of them that finished did.
    #[serde(default)]
    pub checks_finished_at: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Commit {
    pub oid: String,
    /// The first line of its message.
    pub headline: String,
    pub author: Option<String>,
    pub committed_at: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Check {
    pub name: String,
    #[serde(deserialize_with = "check_state")]
    pub state: CheckState,
    pub url: Option<String>,
    /// The job of GitHub Actions it is, and the run of a workflow that is of.
    pub job: Option<u64>,
    pub run: Option<u64>,
}

/// The end of a job's log ("log").
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Log {
    pub lines: Vec<LogLine>,
    /// There is more before them.
    pub cut: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct LogLine {
    pub text: String,
    pub level: Option<Level>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Error,
    Warning,
    /// It starts a step.
    Group,
}

/// A file a pull request changes ("files").
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct File {
    pub path: String,
    pub status: FileStatus,
    /// Of a renamed one.
    pub previous_path: Option<String>,
    pub additions: u64,
    pub deletions: u64,
    /// The id of its diff on GitHub's page.
    pub anchor: String,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum FileStatus {
    Added,
    Modified,
    Removed,
    Renamed,
}

/// What the background reads ("status").
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// The worktrees shown in the last day.
    pub worktrees: u32,
    /// Those of them shown in the last hour.
    pub recent: u32,
    pub refresh_seconds: f64,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub author: Option<String>,
    pub created_at: String,
    #[serde(default)]
    pub body: String,
    pub url: Option<String>,
    /// Hidden on GitHub.
    #[serde(default)]
    pub minimized: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub id: Option<String>,
    pub author: Option<String>,
    pub submitted_at: String,
    #[serde(deserialize_with = "review_state")]
    pub state: ReviewState,
    #[serde(default)]
    pub body: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Reviewer {
    /// A login, or a team as org/slug.
    pub name: String,
    pub state: ReviewerState,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ReviewerState {
    Requested,
    Approved,
    ChangesRequested,
    Commented,
    Dismissed,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Milestone {
    pub number: u32,
    pub title: String,
    pub due_on: Option<String>,
}

/// An issue or pull request of a worktree, as its tab names it ("items").
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    #[serde(deserialize_with = "kind")]
    pub kind: Kind,
    pub number: u32,
    pub title: String,
    #[serde(deserialize_with = "state")]
    pub state: State,
    #[serde(default)]
    pub draft: bool,
    #[serde(default, deserialize_with = "reason")]
    pub state_reason: Option<CloseReason>,
}

/// A worktree's issues and pull requests ("items").
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Items {
    /// The one its branch is named after.
    pub named: Option<Summary>,
    /// Those whose head is its branch, newest first.
    #[serde(default)]
    pub pulls: Vec<Summary>,
}

impl Items {
    /// Each once, in the order of the tabs.
    pub fn in_order(&self) -> Vec<&Summary> {
        let mut all: Vec<&Summary> = Vec::new();
        for i in self.named.iter().chain(&self.pulls) {
            if !all.iter().any(|a| a.number == i.number) {
                all.push(i);
            }
        }
        all
    }
}

/// What came since an item's screen was last open ("news").
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
pub struct News {
    pub comments: u32,
    pub reviews: u32,
    pub checks: u32,
}

impl News {
    pub fn count(&self) -> u32 {
        self.comments + self.reviews + self.checks
    }
}

/// What the conversation has besides the item's texts ("comments").
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Meta {
    /// The node id of the item: what the reactions of its body are given to.
    #[serde(default)]
    pub id: String,
    /// Of the body.
    #[serde(default)]
    pub reactions: Vec<Reaction>,
    #[serde(default)]
    pub comments: Vec<CommentMeta>,
    #[serde(default)]
    pub reviews: Vec<ReviewMeta>,
    /// The pictures of the people the screen names, by login (a team's by org/slug).
    #[serde(default)]
    pub avatars: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Reaction {
    pub content: ReactionContent,
    pub count: u32,
    /// The first who gave it.
    #[serde(default)]
    pub users: Vec<String>,
    /// gh's login is one of them.
    #[serde(default)]
    pub mine: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
/// In GitHub's order.
pub enum ReactionContent {
    ThumbsUp,
    ThumbsDown,
    Laugh,
    Hooray,
    Confused,
    Heart,
    Rocket,
    Eyes,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct CommentMeta {
    pub url: String,
    /// Its node id.
    pub id: String,
    /// gh's login wrote it, and may change it now, or delete it.
    #[serde(default)]
    pub editable: bool,
    #[serde(default)]
    pub deletable: bool,
    #[serde(default)]
    pub bot: bool,
    #[serde(default)]
    pub reactions: Vec<Reaction>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReviewMeta {
    pub id: String,
    #[serde(default)]
    pub reactions: Vec<Reaction>,
    /// Its comments on lines of the code, also those of threads that were not read.
    #[serde(default)]
    pub line_comments: u32,
    pub url: Option<String>,
    /// Those its comments start, oldest first.
    #[serde(default)]
    pub threads: Vec<Thread>,
    /// Its comments in threads under other reviews.
    #[serde(default)]
    pub replies: Vec<Reply>,
}

/// Comments on a line of the code: the first and its replies.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Thread {
    pub path: String,
    /// None: on the whole file.
    pub line: Option<u32>,
    pub start_line: Option<u32>,
    /// On lines the diff takes away: the numbers are the old file's.
    #[serde(default)]
    pub old: bool,
    #[serde(default)]
    pub resolved: bool,
    #[serde(default)]
    pub outdated: bool,
    #[serde(default)]
    pub diff: Vec<DiffLine>,
    #[serde(default)]
    pub comments: Vec<LineComment>,
    /// The replies that were not read.
    #[serde(default)]
    pub more: u32,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct DiffLine {
    pub kind: LineKind,
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub text: String,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum LineKind {
    Add,
    Del,
    Same,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LineComment {
    pub url: String,
    pub author: Option<String>,
    pub created_at: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub minimized: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Reply {
    pub path: String,
    pub url: String,
    /// The review the thread is under.
    pub review: String,
}

/// A change between the comments ("events").
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    #[serde(rename = "type")]
    pub change: Change,
    pub at: String,
    pub actor: Option<String>,
    #[serde(default, deserialize_with = "label")]
    pub label: Option<Label>,
    pub assignee: Option<String>,
    #[serde(default, deserialize_with = "reason")]
    pub state_reason: Option<CloseReason>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Change {
    Labeled,
    Unlabeled,
    Assigned,
    Unassigned,
    Closed,
    Reopened,
    Merged,
}

/// What a pull request closes, or what closes an issue ("links").
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Links {
    #[serde(default)]
    pub closes: Vec<Linked>,
    #[serde(default)]
    pub closed_by: Vec<Linked>,
    /// The open issues a pull request can be linked to.
    #[serde(default)]
    pub open: Vec<OpenIssue>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct OpenIssue {
    pub number: u32,
    pub title: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Linked {
    pub number: u32,
    pub title: String,
    #[serde(deserialize_with = "state")]
    pub state: State,
    #[serde(default, deserialize_with = "reason")]
    pub state_reason: Option<CloseReason>,
    #[serde(default)]
    pub draft: bool,
    /// owner/name, when it is of another repository.
    pub repo: Option<String>,
    /// Linked by the words of the body or of a commit.
    #[serde(default)]
    pub keyword: bool,
    /// Linked by hand.
    #[serde(default)]
    pub manual: bool,
}

/// The pull requests around one: those it is on, and those on it ("stack").
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Stack {
    pub root: Root,
    /// From the root's side.
    #[serde(default)]
    pub parents: Vec<Pull>,
    #[serde(default)]
    pub children: Vec<Pull>,
    pub base: Base,
    /// The parent was merged: the branch its commits went into.
    #[serde(rename = "mergedInto")]
    pub merged_into: Option<String>,
    #[serde(rename = "defaultBranch")]
    pub default_branch: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Root {
    pub name: String,
    #[serde(default)]
    pub gone: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Pull {
    pub number: u32,
    pub title: String,
    #[serde(deserialize_with = "state")]
    pub state: State,
    #[serde(default)]
    pub draft: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Base {
    #[serde(default)]
    pub gone: bool,
    /// The commits of the base its head does not have.
    #[serde(default)]
    pub behind_by: u32,
}

/// An issue's parent and sub-issues ("sub-issues").
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Family {
    pub parent: Option<IssueRef>,
    #[serde(default)]
    pub children: Vec<IssueRef>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct IssueRef {
    pub repo: String,
    pub number: u32,
    pub title: String,
    #[serde(deserialize_with = "state")]
    pub state: State,
    #[serde(default, deserialize_with = "reason")]
    pub state_reason: Option<CloseReason>,
}

/// The projects an item is in ("projects").
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Projects {
    /// gh's login may not read them.
    #[serde(default)]
    pub no_scope: bool,
    /// The node id of the item.
    #[serde(default)]
    pub content_id: String,
    #[serde(default)]
    pub items: Vec<InProject>,
    /// Those it can be put in.
    #[serde(default)]
    pub choices: Vec<Project>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct InProject {
    pub id: String,
    pub project: Project,
    #[serde(default)]
    pub fields: Vec<Field>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub number: u32,
    pub title: String,
    pub url: String,
    /// gh's login may change its items.
    #[serde(default)]
    pub can_update: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Field {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: ValueKind,
    #[serde(default)]
    pub options: Vec<Choice>,
    pub value: Option<FieldValue>,
    /// The option's name, or the iteration's title.
    pub value_name: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Choice {
    pub id: String,
    pub name: String,
    /// GitHub's name of it.
    pub color: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ValueKind {
    SingleSelect,
    Date,
    Number,
    Text,
    Iteration,
}

/// As the operation "project" takes it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FieldValue {
    Text(String),
    Number(f64),
    /// YYYY-MM-DD.
    Date(String),
    SingleSelectOptionId(String),
    IterationId(String),
}

// ---- what the parts that change it choose from ----

/// Of the repository ("meta").
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RepoMeta {
    #[serde(default, deserialize_with = "labels")]
    pub labels: Vec<Label>,
    /// There are more labels than those.
    #[serde(default)]
    pub labels_more: bool,
    /// The people who can be assigned.
    #[serde(default)]
    pub assignable: Vec<String>,
    #[serde(default)]
    pub assignable_more: bool,
    /// gh's own login.
    pub me: Option<String>,
}

/// Whether the conversation is locked ("locked").
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
pub struct Lock {
    #[serde(default)]
    pub locked: bool,
    pub reason: Option<LockReason>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LockReason {
    OffTopic,
    TooHeated,
    Resolved,
    Spam,
}

/// Whether an open pull request can be merged now, and how.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Merge {
    /// Those the repository allows, in GitHub's order.
    #[serde(default)]
    pub methods: Vec<Method>,
    /// The one GitHub offers this login first.
    pub preferred: Option<Method>,
    /// Its commits can be put on the base again.
    #[serde(default)]
    pub rebaseable: bool,
    /// GitHub deletes the head branch by itself.
    #[serde(default)]
    pub deletes_branch: bool,
    /// The head branch, when it is there and in the repository itself.
    pub head: Option<String>,
    pub head_oid: Option<String>,
    pub base: Option<String>,
    /// The base branch merges through a merge queue.
    #[serde(default)]
    pub queue: bool,
    #[serde(default)]
    pub queued: bool,
    #[serde(default)]
    pub blockers: Vec<Blocker>,
    /// The checks that failed and are not required.
    #[serde(default)]
    pub unstable: Vec<String>,
    pub auto: Auto,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Method {
    Merge,
    Squash,
    Rebase,
}

impl Method {
    pub const ALL: [Self; 3] = [Self::Merge, Self::Squash, Self::Rebase];

    pub fn id(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::Squash => "squash",
            Self::Rebase => "rebase",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Merge => "Merge commit",
            Self::Squash => "Squash",
            Self::Rebase => "Rebase",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Merge => "コミットをそのまま残し、マージのコミットを足す",
            Self::Squash => "コミットを 1 つにまとめる",
            Self::Rebase => "コミットを base の上に並べ直す",
        }
    }
}

/// What keeps it from being merged.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Blocker {
    Draft,
    Conflict,
    /// Required ones.
    Checks {
        failing: Vec<String>,
        pending: Vec<String>,
    },
    Review {
        decision: String,
    },
    Behind,
    /// GitHub has not worked it out yet.
    Unknown,
    /// One of the base branch that is none of the others.
    Rule,
}

/// Merging once what it waits for is done.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Auto {
    pub allowed: bool,
    pub can_enable: bool,
    pub can_disable: bool,
    pub on: Option<AutoMerge>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct AutoMerge {
    pub method: Method,
    pub by: Option<String>,
    pub at: Option<String>,
}

impl Merge {
    pub fn conflicts(&self) -> bool {
        self.blockers.contains(&Blocker::Conflict)
    }
}

/// Where a pull request that was made is ("revert"), or an issue that was moved ("transfer"): of that one, GitHub may not
/// say.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct MadeAt {
    pub number: Option<u32>,
    pub url: Option<String>,
}
