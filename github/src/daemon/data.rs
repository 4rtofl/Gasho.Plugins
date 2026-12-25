// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the daemon part reads and the panels show: a repository's Actions runs (and one run's jobs and steps), its
//! Projects (and one project as a board), and its Packages (and one package's versions). The answers of the methods, in
//! their names.

use std::collections::BTreeMap;

use serde::Deserialize;

/// What gh's login lacks for a read, so that the screen can say how to add it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MissingScope {
    pub scope: String,
    /// The command that adds it (run on the working server).
    pub command: String,
}

// ---- Actions ----

/// Where a run, a job or a step stands, in a few words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    Success,
    Failure,
    Cancelled,
    Skipped,
    Neutral,
    InProgress,
    Queued,
    /// For a deployment's reviewers: still running.
    Waiting,
    /// Finished until someone approves it on GitHub (a first pull request from a fork, say).
    ActionRequired,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Workflow {
    pub id: u64,
    pub name: String,
    /// Disabled workflows are listed too (their old runs stay).
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub id: u64,
    /// The workflow's run number (#25).
    pub number: Option<u64>,
    /// Empty when GitHub could not read the workflow's file.
    pub workflow: String,
    pub title: String,
    pub branch: Option<String>,
    pub event: String,
    pub state: RunState,
    /// GitHub could not start the run (its startup_failure): a wrong workflow file, among other causes.
    #[serde(default)]
    pub startup_failure: bool,
    pub attempt: Option<u64>,
    pub created_at: String,
    pub started_at: Option<String>,
    /// When it last changed: for a finished run, when it finished.
    pub updated_at: Option<String>,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Runs {
    pub workflows: Vec<Workflow>,
    pub runs: Vec<Run>,
    /// More runs match than were sent.
    pub truncated: bool,
    /// The branches of the latest runs, as if no branch were chosen.
    pub branches: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub number: u64,
    pub name: String,
    pub state: RunState,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: u64,
    pub name: String,
    pub state: RunState,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    pub url: Option<String>,
    pub steps: Vec<Step>,
    /// A failed job: the end of its log (of the step that failed, when that can be told), without timestamps or colors.
    #[serde(default)]
    pub log: Vec<String>,
    /// Why the log could not be read.
    pub log_error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RunDetail {
    #[serde(flatten)]
    pub run: Run,
    pub jobs: Vec<Job>,
    /// The run's latest attempt; `run.attempt` is the one shown (an earlier one when asked for).
    pub attempts: Option<u64>,
}

// ---- Projects ----

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRef {
    pub number: u64,
    pub title: String,
    pub closed: bool,
    pub short_description: Option<String>,
    pub updated_at: Option<String>,
    pub items: u64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Projects {
    /// The projects linked to the repository.
    pub linked: Vec<ProjectRef>,
    /// The other projects of the repository's owner.
    pub owner: Vec<ProjectRef>,
    pub owner_login: String,
    /// More projects than were read, of the repository's or of its owner's.
    #[serde(default)]
    pub linked_truncated: bool,
    #[serde(default)]
    pub owner_truncated: bool,
    /// gh's login has no read:project: nothing could be read.
    pub missing: Option<MissingScope>,
}

/// An option of a single select field, or an iteration.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldOption {
    pub id: String,
    pub name: String,
    /// GitHub's name of it: "RED".
    pub color: Option<String>,
    pub start_date: Option<String>,
    /// An iteration that ended.
    #[serde(default)]
    pub completed: bool,
}

/// A single select or iteration field: what the board can make columns of.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BoardField {
    pub id: String,
    pub name: String,
    /// An iteration field's: its iterations, those that ended first (as GitHub's board orders them).
    pub options: Vec<FieldOption>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BoardItem {
    pub id: String,
    /// "issue", "pull", "draft", or "redacted": one that gh's login may not read.
    #[serde(rename = "type")]
    pub kind: String,
    pub title: String,
    pub number: Option<u64>,
    pub url: Option<String>,
    /// owner/name, when it is not the session's repository.
    pub repo: Option<String>,
    /// "open", "closed", "merged", "draft", "not_planned" or "duplicate".
    pub state: Option<String>,
    pub assignees: Vec<String>,
    /// The option or iteration chosen in each single select or iteration field (field id → option or iteration id).
    pub values: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Board {
    pub title: String,
    pub url: String,
    pub closed: bool,
    pub short_description: Option<String>,
    pub fields: Vec<BoardField>,
    /// The field the project's first board view makes its columns of (else "Status", else the first single select).
    pub default_field: Option<String>,
    /// In the project's order; archived ones are left out.
    pub items: Vec<BoardItem>,
    /// The project holds more items than were read.
    pub truncated: bool,
    pub missing: Option<MissingScope>,
}

// ---- Packages ----

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Package {
    /// One of `packages::PACKAGE_TYPES`.
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    pub visibility: String,
    /// None for a user's packages (GitHub does not say).
    pub versions: Option<u64>,
    /// When its newest version was published (the package's own updated_at does not change then).
    pub published_at: Option<String>,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Packages {
    pub packages: Vec<Package>,
    /// gh's login has no read:packages.
    pub missing: Option<MissingScope>,
    /// Kinds that could not be read.
    #[serde(default)]
    pub errors: Vec<String>,
    /// Packages without published_at (past those whose newest version is read, or whose version could not be read): they
    /// come last.
    #[serde(default)]
    pub undated: usize,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageVersion {
    pub id: u64,
    /// The version (npm, maven, …) or the image's digest (container).
    pub name: String,
    /// Containers: its tags.
    pub tags: Option<Vec<String>>,
    pub created_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PackageDetail {
    pub package: Package,
    /// Newest first.
    pub versions: Vec<PackageVersion>,
    pub truncated: bool,
    /// How to install the newest version (none for kinds whose command cannot be made from the name).
    pub install: Option<String>,
    pub missing: Option<MissingScope>,
}
