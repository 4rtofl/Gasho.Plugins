// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The parts of a view that shows GitHub: how an issue or a pull request stands, its labels, its comments and reviews,
//! its checks. They are the same in every plugin, with GitHub's words and colours.
//!
//! ```
//! use gasho_plugin::gh::{self, State, parts};
//! use gasho_plugin::tree::Tree;
//!
//! let t = Tree::new();
//! # let (labels, comments, reviews, checks) = (vec![], Vec::<gh::Comment>::new(), Vec::<gh::Review>::new(), vec![]);
//! # let images = Default::default();
//! // A row of a list.
//! let look = parts::pull(State::Open, true);
//! let row = t.item("題").wrap().icon(look.icon()).meta(parts::labels(&t, &labels)).key("17");
//!
//! // One of them.
//! let state = look.badge(&t);
//! let decision = parts::decision(gh::Decision::Approved).text(&t);
//! let posts = comments.iter().map(|c| parts::Post::comment(c).images(&images).draw(&t));
//! let more = reviews.iter().filter(|r| !r.bare).map(|r| parts::Post::review(r).draw(&t));
//! let timeline = t.column(posts.chain(more));
//! let checks = t.disclosure("チェック", [parts::checks(&t, &checks)]).trailing(parts::check_counts(&t, &checks));
//! let root = t.column([row, state, decision, timeline, checks]);
//! ```
#![allow(unused_variables, dead_code)]

use std::collections::BTreeMap;

use super::{Check, CheckState, CloseReason, Comment, Decision, Label, Review, ReviewState, State};
use crate::tree::{Icon, NodeId, NodeRef, Tone, Tree};

/// How something of GitHub stands, as every plugin shows it. A plugin with words of its own changes them:
/// `Look { label: "変更を求められている", ..parts::decision(d) }`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub icon: &'static str,
    pub tone: Tone,
    pub label: &'static str,
}

impl Look {
    /// The icon in its colour, which says the label: of a row.
    pub fn icon(self) -> Icon {
        todo!()
    }

    /// A badge with the icon and the label.
    pub fn badge(self, t: &Tree) -> NodeRef<'_> {
        todo!()
    }

    /// The label alone, small and in its colour: among others under a row's title.
    pub fn text(self, t: &Tree) -> NodeRef<'_> {
        todo!()
    }
}

/// An issue: Open, Closed, "Closed（対応しない）", "Closed（重複）".
pub fn issue(state: State, reason: Option<CloseReason>) -> Look {
    todo!()
}

/// A pull request: Open, Draft, Merged, Closed.
pub fn pull(state: State, is_draft: bool) -> Look {
    todo!()
}

/// What the reviews of a pull request come to: 承認済み, 修正の依頼あり, レビュー待ち.
pub fn decision(decision: Decision) -> Look {
    todo!()
}

/// What one review says: 承認, 修正を依頼, レビューのコメント, 取り消されたレビュー, 未送信のレビュー.
pub fn review(state: ReviewState) -> Look {
    todo!()
}

/// A check: 成功, 失敗, 実行中, スキップ, 取り消し, 中立.
pub fn check(state: CheckState) -> Look {
    todo!()
}

/// A label in its colour on GitHub.
pub fn label<'t>(t: &'t Tree, label: &Label) -> NodeRef<'t> {
    todo!()
}

/// The labels, each with its name as its key.
pub fn labels<'t>(t: &'t Tree, labels: &[Label]) -> Vec<NodeRef<'t>> {
    todo!()
}

/// One of a conversation: a comment, a review, or the text of the issue itself ([`Post::new`]). Its author, when, what a
/// review decided, and its text. Of one hidden on GitHub, only that it is.
pub struct Post<'a> {
    author: Option<&'a str>,
    at: &'a str,
    body: &'a str,
    key: String,
    is_minimized: bool,
    look: Option<Look>,
    says: &'a str,
    empty: &'a str,
    url: Option<&'a str>,
    avatar: Option<&'a str>,
    images: Option<&'a BTreeMap<String, String>>,
    on_task: Option<String>,
    head: Vec<NodeId>,
    trailing: Vec<NodeId>,
    children: Vec<NodeId>,
}

impl<'a> Post<'a> {
    /// `at`: as GitHub writes a time ("2026-12-22T16:47:39Z"). The author is "不明" when there is none.
    pub fn new(author: Option<&'a str>, at: &'a str, body: &'a str) -> Self {
        todo!()
    }

    /// Its key is its URL, which it links to at its end.
    pub fn comment(comment: &'a Comment) -> Self {
        todo!()
    }

    /// With what it decided as a badge ([`review`]). Its key is its id.
    pub fn review(review: &'a Review) -> Self {
        todo!()
    }

    /// Among the others of the same list.
    pub fn key(self, key: impl Into<String>) -> Self {
        todo!()
    }

    /// Other text than that of the comment: without a mark of the plugin's own in it, say.
    pub fn body(self, body: &'a str) -> Self {
        todo!()
    }

    /// What follows the author's name: " がコメント".
    pub fn says(self, says: &'a str) -> Self {
        todo!()
    }

    /// What shows for no text: "（本文なし）" until then.
    pub fn empty(self, empty: &'a str) -> Self {
        todo!()
    }

    /// The author's picture (what [`Tree::image`] takes).
    pub fn avatar(self, src: Option<&'a str>) -> Self {
        todo!()
    }

    /// For the images pasted on GitHub in the text, what shows in their place: by their URL ([`attachment_urls`]), what
    /// `github::attachment_src` of the daemon part gave.
    pub fn images(self, images: &'a BTreeMap<String, String>) -> Self {
        todo!()
    }

    /// The person may check the items of its task lists: see [`NodeRef::on_task`].
    pub fn on_task(self, action: impl Into<String>) -> Self {
        todo!()
    }

    /// After the time: more badges.
    pub fn head<I: Into<NodeId>>(self, head: impl IntoIterator<Item = I>) -> Self {
        todo!()
    }

    /// At the end of its first line, before the link to GitHub: buttons, a menu.
    pub fn trailing<I: Into<NodeId>>(self, trailing: impl IntoIterator<Item = I>) -> Self {
        todo!()
    }

    /// Under its text: the comments on lines of a review, reactions.
    pub fn children<I: Into<NodeId>>(self, children: impl IntoIterator<Item = I>) -> Self {
        todo!()
    }

    /// The card.
    pub fn draw(self, t: &Tree) -> NodeRef<'_> {
        todo!()
    }
}

/// The addresses of the images pasted on GitHub in a text (`https://github.com/user-attachments/assets/<uuid>`), each
/// once: for `github::attachment_src` of the daemon part, and [`Post::images`].
pub fn attachment_urls(text: &str) -> Vec<String> {
    todo!()
}

/// The checks as they are shown: the last run of each name, those that failed first, then those that run, then the others
/// in the order given.
pub fn shown_checks(checks: &[Check]) -> Vec<&Check> {
    todo!()
}

/// How many of them failed, run, passed, and are none of these, as badges: "失敗 2", "実行中 1", "成功 14", "その他 3".
pub fn check_counts<'t>(t: &'t Tree, checks: &[Check]) -> Vec<NodeRef<'t>> {
    todo!()
}

/// [`shown_checks`], each a row that opens its details.
pub fn checks<'t>(t: &'t Tree, checks: &[Check]) -> NodeRef<'t> {
    todo!()
}

/// One of them, for a list with more in its rows (a log, a button that runs it again).
pub fn check_row<'t>(t: &'t Tree, check: &Check) -> NodeRef<'t> {
    todo!()
}
