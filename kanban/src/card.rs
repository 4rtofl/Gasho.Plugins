// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the daemon part answers and the hub part draws: the cards of one working server, each in its column, and what
//! goes above the board.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The columns, in their order on the board. They go by whose move it is next; a card in "Blocked" waits for another
/// person, as one in "レビュー待ち" does, so it comes after that and before "完了".
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Column {
    Mine,
    Agent,
    Github,
    Review,
    /// Where the person puts cards by hand; the board plugins put cards in the others.
    Blocked,
    Done,
}

impl Column {
    pub const ALL: [Self; 6] = [
        Self::Mine,
        Self::Agent,
        Self::Github,
        Self::Review,
        Self::Blocked,
        Self::Done,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Mine => "mine",
            Self::Agent => "agent",
            Self::Github => "github",
            Self::Review => "review",
            Self::Blocked => "blocked",
            Self::Done => "done",
        }
    }

    pub fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.id() == id)
    }

    /// One a board plugin can put cards in.
    pub fn of_plugin(id: &str) -> Option<Self> {
        Self::of(id).filter(|c| *c != Self::Blocked)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Mine => "自分の番",
            Self::Agent => "エージェント作業中",
            Self::Github => "GitHub 待ち",
            Self::Review => "レビュー待ち",
            Self::Blocked => "Blocked",
            Self::Done => "完了",
        }
    }
}

fn no(b: &bool) -> bool {
    !b
}

/// A session working in a card's worktree: any on the working server, not only Gasho's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardSession {
    pub session_id: String,
    /// "busy", "waiting" or "idle".
    pub status: String,
    /// Started by Gasho, so the card can open it.
    #[serde(default, skip_serializing_if = "no")]
    pub managed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CardPr {
    pub number: u64,
    pub url: String,
    /// "open", "merged" or "closed".
    pub state: String,
    #[serde(default, skip_serializing_if = "no")]
    pub draft: bool,
}

/// A card as `state` of a board plugin gets it (StateCard of plugins/types.ts, whose keys come in this order): one
/// worktree with its branch's pull request, or an open pull request of mine without a worktree.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StateCard {
    /// Unique on its working server.
    pub id: String,
    pub repo: String,
    /// The worktree's folder name; "PR #12" for a pull request without a worktree.
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "no")]
    pub detached: bool,
    #[serde(default, skip_serializing_if = "no")]
    pub rebasing: bool,
    #[serde(default, skip_serializing_if = "no")]
    pub primary: bool,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr: Option<CardPr>,
    #[serde(default, skip_serializing_if = "no")]
    pub review: bool,
    /// When the open pull request last changed (ISO 8601).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    pub sessions: Vec<CardSession>,
}

/// Why a card is in its column, as its board plugin said; `error` when it could not tell (the card is in "mine").
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reason {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Going on now (a deploy).
    #[serde(default, skip_serializing_if = "no")]
    pub active: bool,
}

/// An instruction on a card's menu. Its text stays in the daemon part, which sends it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Action {
    pub label: String,
    /// How the text begins.
    pub start: String,
    /// Of the whole text: what is sent is what was shown.
    pub hash: String,
}

/// A card put in "Blocked" by hand.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Blocked {
    /// The worktree, or the pull request of a card without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr: Option<u64>,
    /// Whom it waits for, and for what: may be empty.
    pub note: String,
    /// ms since the epoch.
    pub at: f64,
}

/// A card on the board: what `state` got, and where it put it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    #[serde(flatten)]
    pub state: StateCard,
    pub column: Column,
    /// The primary checkout of its repository.
    pub repo_path: String,
    /// The rest of the card is as its board plugin gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked: Option<Blocked>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<Reason>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<Mark>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<Action>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Heading {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// When it happened (ms since the epoch).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<f64>,
    #[serde(default, skip_serializing_if = "no")]
    pub active: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// The headings a repository's board plugin gives; `error` (and no headings) when it failed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RepoHeadings {
    pub repo: String,
    pub path: String,
    pub plugin: String,
    pub headings: Vec<Heading>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Why a board plugin of the folder, or the folder itself, cannot be read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Problem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    pub error: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RepoError {
    pub path: String,
    /// OWNER/REPO, or the folder's name when it is not known.
    pub repo: String,
    pub error: String,
}

/// What the daemon part answers to `cards`: the board of its working server. A repository that could not be read keeps
/// its cards as last read.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Cards {
    /// The primary checkouts watched, as chosen.
    pub watched: Vec<String>,
    /// Those that were read.
    pub read: Vec<String>,
    pub cards: Vec<Card>,
    pub headings: Vec<RepoHeadings>,
    /// The version of the board plugins that placed the cards.
    pub version: String,
    pub problems: Vec<Problem>,
    pub errors: Vec<RepoError>,
    /// When a repository was last read (ms since the epoch).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<u64>,
    /// Reading the repositories now.
    #[serde(skip_serializing_if = "no")]
    pub checking: bool,
    /// The board plugins' `fetch` waits until then: few of GitHub's points are left.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fetch_paused_until: Option<u64>,
    /// The board plugin Claude works on: the board plugins, what their `fetch` gave and their errors are as they were when
    /// the work began.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub working: Option<String>,
}

/// A repository that can be watched, by its primary checkout.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RepoOption {
    pub path: String,
    /// OWNER/REPO; none when its origin is not on GitHub (it cannot be watched).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github: Option<String>,
}

/// What a person changed of the repositories a working server watches. What others changed meanwhile stays.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RepoChange {
    pub add: Vec<String>,
    pub drop: Vec<String>,
    /// Another board plugin for a repository, by its path, or none.
    pub plugins: BTreeMap<String, Option<String>>,
}

/// A watched repository.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Watched {
    /// As it was chosen.
    pub path: String,
    /// OWNER/REPO; none until it was read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    /// The board plugin chosen for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
}

/// The conversation last used for a board plugin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Chat {
    pub session_id: String,
    pub state: ChatState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatState {
    /// Its session is among Gasho's.
    Listed,
    /// It was just started or opened again: it will be among Gasho's a moment later.
    Starting,
    /// It was started here, and never came among Gasho's: gasho-daemon does not list the sessions of the board plugins'
    /// folder without its Beta feature.
    Unlisted,
    /// Its session ended: it can be opened again.
    Gone,
}

/// What the daemon part answers to `desk`: what 「表示するリポジトリ」 and 「プラグインを作る」 show of its working server.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Desk {
    /// The board plugins' folder.
    pub dir: String,
    /// The version of the board plugins that place the cards now (Cards::version).
    pub version: String,
    /// The board plugins in the folder, those that cannot be used too.
    pub names: Vec<String>,
    pub problems: Vec<Problem>,
    /// As chosen.
    pub watched: Vec<Watched>,
    /// By the board plugins' names.
    pub chats: BTreeMap<String, Chat>,
    /// The board plugin Claude works on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub working: Option<String>,
}

/// What the daemon part answers to `make`: the new board plugin's folder is there.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Made {
    /// The repositories that use it, OWNER/REPO.
    pub repos: Vec<String>,
    /// Why they do not.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

/// What the daemon part answers to `send`, `start`, `tell` and `open`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", untagged)]
pub enum Done {
    /// The session it went to, or that was started.
    Session {
        session_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        warning: Option<String>,
    },
    /// The agent asked whether to trust the folder, so nothing started and nothing was sent.
    NeedsTrust { needs_trust: Vec<String> },
}

/// Why `name` cannot be a new board plugin's, for people. `taken`: the board plugins there are, and those there was a
/// conversation about, which a new one of that name would go on with.
pub fn new_plugin_problem<'a>(name: &str, taken: impl IntoIterator<Item = &'a String>) -> Option<String> {
    let letters = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
    if name.is_empty() {
        return Some("名前を入れてください。".into());
    }
    if name.len() > 64 || !name.starts_with(|c: char| c.is_ascii_alphanumeric()) || !name.chars().all(letters) {
        return Some("名前に使えるのは、英数字と - と _ です（64 文字まで。先頭は英数字）。".into());
    }
    if name == "node_modules" {
        return Some(format!("{name} は、カンバンが使う名前です。"));
    }
    let there = taken.into_iter().any(|n| n == name);
    there.then(|| format!("{name} は、もう置き場にあります。"))
}
