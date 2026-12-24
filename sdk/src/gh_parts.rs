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

use std::cmp::Reverse;
use std::collections::BTreeMap;

use super::{Check, CheckState, CloseReason, Comment, Decision, Label, Review, ReviewState, State};
use crate::js;
use crate::tree::{Icon, NodeId, NodeRef, Press, Target, TimeFormat, Tone, Tree};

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
        Icon::new(self.icon).tone(self.tone).label(self.label)
    }

    /// A badge with the icon and the label.
    pub fn badge(self, t: &Tree) -> NodeRef<'_> {
        t.badge(self.label).icon(self.icon).tone(self.tone)
    }

    /// The label alone, small and in its colour: among others under a row's title.
    pub fn text(self, t: &Tree) -> NodeRef<'_> {
        t.text(self.label).small().tone(self.tone)
    }
}

const fn look(icon: &'static str, tone: Tone, label: &'static str) -> Look {
    Look { icon, tone, label }
}

/// An issue: Open, Closed, "Closed（対応しない）", "Closed（重複）".
pub fn issue(state: State, reason: Option<CloseReason>) -> Look {
    match (state, reason) {
        (State::Open, _) => look("circle-dot", Tone::Success, "Open"),
        (_, Some(CloseReason::NotPlanned)) => look("circle-slash", Tone::Neutral, "Closed（対応しない）"),
        (_, Some(CloseReason::Duplicate)) => look("circle-slash", Tone::Neutral, "Closed（重複）"),
        (_, Some(CloseReason::Completed) | None) => look("circle-check", Tone::Merged, "Closed"),
    }
}

/// A pull request: Open, Draft, Merged, Closed.
pub fn pull(state: State, is_draft: bool) -> Look {
    match state {
        State::Merged => look("git-merge", Tone::Merged, "Merged"),
        State::Closed => look("git-pull-request-closed", Tone::Danger, "Closed"),
        State::Open if is_draft => look("git-pull-request-draft", Tone::Neutral, "Draft"),
        State::Open => look("git-pull-request", Tone::Success, "Open"),
    }
}

/// What the reviews of a pull request come to: 承認済み, 修正の依頼あり, レビュー待ち.
pub fn decision(decision: Decision) -> Look {
    match decision {
        Decision::Approved => look("circle-check", Tone::Success, "承認済み"),
        Decision::ChangesRequested => look("circle-alert", Tone::Warning, "修正の依頼あり"),
        Decision::ReviewRequired => look("clock", Tone::Neutral, "レビュー待ち"),
    }
}

/// What one review says: 承認, 修正を依頼, レビューのコメント, 取り消されたレビュー, 未送信のレビュー.
pub fn review(state: ReviewState) -> Look {
    match state {
        ReviewState::Approved => look("circle-check", Tone::Success, "承認"),
        ReviewState::ChangesRequested => look("circle-alert", Tone::Warning, "修正を依頼"),
        ReviewState::Commented => look("message-square-text", Tone::Neutral, "レビューのコメント"),
        ReviewState::Dismissed => look("circle-slash", Tone::Neutral, "取り消されたレビュー"),
        ReviewState::Pending => look("clock", Tone::Neutral, "未送信のレビュー"),
    }
}

/// A check: 成功, 失敗, 実行中, スキップ, 取り消し, 中立.
pub fn check(state: CheckState) -> Look {
    match state {
        CheckState::Success => look("circle-check", Tone::Success, "成功"),
        CheckState::Failure => look("circle-x", Tone::Danger, "失敗"),
        CheckState::Pending => look("circle-dashed", Tone::Warning, "実行中"),
        CheckState::Skipped => look("circle-minus", Tone::Neutral, "スキップ"),
        CheckState::Cancelled => look("circle-minus", Tone::Neutral, "取り消し"),
        CheckState::Neutral => look("circle-minus", Tone::Neutral, "中立"),
    }
}

/// A label in its colour on GitHub.
pub fn label<'t>(t: &'t Tree, label: &Label) -> NodeRef<'t> {
    t.badge(&label.name)
        .when_some(label.color.as_ref(), |b, color| b.color(format!("#{color}")))
}

/// The labels, each with its name as its key.
pub fn labels<'t>(t: &'t Tree, labels: &[Label]) -> Vec<NodeRef<'t>> {
    labels.iter().map(|l| label(t, l).key(&l.name)).collect()
}

/// One of a conversation: a comment, a review, or the text of the issue itself ([`Post::new`]). Its author, when, what a
/// review decided, and its text. Of one hidden on GitHub, only that it is.
pub struct Post<'a> {
    author: Option<&'a str>,
    at: &'a str,
    body: &'a str,
    key: String,
    is_hidden: bool,
    look: Option<Look>,
    says: &'a str,
    empty: &'a str,
    url: Option<&'a str>,
    avatar: Option<&'a str>,
    images: Option<&'a BTreeMap<String, String>>,
    links: Vec<(String, Press)>,
    on_task: Option<String>,
    is_foldable: bool,
    head: Vec<NodeId>,
    trailing: Vec<NodeId>,
    children: Vec<NodeId>,
}

impl<'a> Post<'a> {
    /// `at`: as GitHub writes a time ("2026-12-22T16:47:39Z"), which is its key too. The author is "不明" when there is
    /// none.
    pub fn new(author: Option<&'a str>, at: &'a str, body: &'a str) -> Self {
        Self {
            author,
            at,
            body,
            key: at.into(),
            is_hidden: false,
            look: None,
            says: "",
            empty: "（本文なし）",
            url: None,
            avatar: None,
            images: None,
            links: Vec::new(),
            on_task: None,
            is_foldable: false,
            head: Vec::new(),
            trailing: Vec::new(),
            children: Vec::new(),
        }
    }

    /// Its key is its URL, which it links to at its end.
    pub fn comment(comment: &'a Comment) -> Self {
        let post = Self::new(comment.author.as_deref(), &comment.created_at, &comment.body);
        let post = post.url(comment.url.as_deref()).hidden(comment.minimized);
        match &comment.url {
            Some(url) => post.key(url),
            None => post,
        }
    }

    /// With what it decided as a badge ([`review`]). Its key is its id.
    pub fn review(review: &'a Review) -> Self {
        let post = Self::new(review.author.as_deref(), &review.submitted_at, &review.body);
        let post = post.look(self::review(review.state));
        match &review.id {
            Some(id) => post.key(id),
            None => post,
        }
    }

    /// Among the others of the same list.
    pub fn key(self, key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            ..self
        }
    }

    /// Other text than that of the comment: without a mark of the plugin's own in it, or with links in place of the
    /// numbers of issues ([`Post::links`]).
    pub fn body(self, body: &'a str) -> Self {
        Self { body, ..self }
    }

    /// What follows the author's name: "がコメント".
    pub fn says(self, says: &'a str) -> Self {
        Self {
            says: says.trim(),
            ..self
        }
    }

    /// What it decided, as a badge after the time.
    pub fn look(self, look: Look) -> Self {
        Self {
            look: Some(look),
            ..self
        }
    }

    /// Hidden on GitHub: its text, what is under it and its images do not show.
    pub fn hidden(self, is_hidden: bool) -> Self {
        Self { is_hidden, ..self }
    }

    /// Where it is on GitHub: a link at its end.
    pub fn url(self, url: Option<&'a str>) -> Self {
        Self { url, ..self }
    }

    /// What shows for no text: "（本文なし）" until then.
    pub fn empty(self, empty: &'a str) -> Self {
        Self { empty, ..self }
    }

    /// The author's picture (what [`Tree::image`] takes).
    pub fn avatar(self, src: Option<&'a str>) -> Self {
        Self { avatar: src, ..self }
    }

    /// For the images pasted on GitHub in the text, what shows in their place: by their URL ([`attachment_urls`]), what
    /// `github::attachment_src` of the daemon part gave.
    pub fn images(self, images: &'a BTreeMap<String, String>) -> Self {
        Self {
            images: Some(images),
            ..self
        }
    }

    /// What a press of the links of the text to these URLs does, in place of opening them: see
    /// [`NodeRef::link_press`].
    pub fn links<P: Into<Press>>(mut self, links: impl IntoIterator<Item = (String, P)>) -> Self {
        self.links
            .extend(links.into_iter().map(|(url, press)| (url, press.into())));
        self
    }

    /// The person may check the items of its task lists: see [`NodeRef::on_task`].
    pub fn on_task(self, action: impl Into<String>) -> Self {
        Self {
            on_task: Some(action.into()),
            ..self
        }
    }

    /// Its first line folds what is under it, which shows until then.
    pub fn foldable(self) -> Self {
        Self {
            is_foldable: true,
            ..self
        }
    }

    /// After the time: more badges.
    pub fn head<I: Into<NodeId>>(self, head: impl IntoIterator<Item = I>) -> Self {
        Self {
            head: head.into_iter().map(Into::into).collect(),
            ..self
        }
    }

    /// At the end of its first line, before the link to GitHub: buttons, a menu.
    pub fn trailing<I: Into<NodeId>>(self, trailing: impl IntoIterator<Item = I>) -> Self {
        Self {
            trailing: trailing.into_iter().map(Into::into).collect(),
            ..self
        }
    }

    /// Under its text: the comments on lines of a review, reactions.
    pub fn children<I: Into<NodeId>>(self, children: impl IntoIterator<Item = I>) -> Self {
        Self {
            children: children.into_iter().map(Into::into).collect(),
            ..self
        }
    }

    /// The card.
    pub fn draw(self, t: &Tree) -> NodeRef<'_> {
        let author = self.author.unwrap_or("不明");
        let mut head: Vec<NodeId> = Vec::new();
        // Folded, the summary has it.
        if !self.is_foldable {
            if let Some(src) = self.avatar {
                head.push(t.image(src, author).round().max_width(20).into());
            }
            head.push(t.text(author).strong().into());
            if !self.says.is_empty() {
                head.push(t.text(self.says).muted().into());
            }
        }
        if let Some(at) = js::time(self.at).and_then(|at| u64::try_from(at).ok()) {
            head.push(t.time(at, TimeFormat::Relative).into());
        }
        head.extend(self.look.map(|l| l.badge(t).id()));
        head.extend(&self.head);
        let mut end = self.trailing.clone();
        if let Some(url) = self.url {
            let link = t.button("", Target::url(url)).icon("external-link");
            end.push(link.ghost().tooltip("GitHub で開く").into());
        }
        let under = self.under(t);
        let card = if self.is_foldable {
            let summary = [author, self.says].join(" ");
            let fold = t.disclosure(summary.trim_end(), under).open();
            let fold = fold.when_some(self.avatar, NodeRef::image);
            t.card([fold.trailing(head.into_iter().chain(end))])
        } else {
            let head = t.row(head);
            let first = match end.is_empty() {
                true => head,
                false => t.row([head, t.row(end)]).spread(),
            };
            t.card([first.id()].into_iter().chain(under))
        };
        card.key(self.key)
    }

    /// What is below its first line.
    fn under(&self, t: &Tree) -> Vec<NodeId> {
        if self.is_hidden {
            return vec![t.text("GitHub で非表示にされたコメントです。").muted().into()];
        }
        let text = if self.body.trim().is_empty() {
            t.text(self.empty).muted()
        } else {
            let mut text = t.markdown(self.body);
            for (url, src) in self.images.into_iter().flatten() {
                text = text.when(self.body.contains(url), |b| b.swap_image(url, src));
            }
            for (url, press) in &self.links {
                text = text.link_press(url, press.clone());
            }
            text.when_some(self.on_task.as_ref(), |b, action| b.on_task(action))
        };
        [text.id()].into_iter().chain(self.children.iter().copied()).collect()
    }
}

/// The addresses of the images pasted on GitHub in a text (`https://github.com/user-attachments/assets/<uuid>`), each
/// once: for `github::attachment_src` of the daemon part, and [`Post::images`].
pub fn attachment_urls(text: &str) -> Vec<String> {
    let mut urls: Vec<String> = Vec::new();
    // ASCII letters alone change, so that the places stay.
    let lower = text.to_ascii_lowercase();
    for (at, _) in lower.match_indices(ATTACHMENT) {
        let id = &lower[at + ATTACHMENT.len()..];
        let after = id.get(UUID.len()..).and_then(|rest| rest.chars().next());
        let ends = after.is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_' && c != '-');
        if !(is_uuid(id) && ends && is_image(&lower[..at])) {
            continue;
        }
        let url = &text[at..at + ATTACHMENT.len() + UUID.len()];
        if !urls.iter().any(|u| u == url) {
            urls.push(url.to_owned());
        }
    }
    urls
}

const ATTACHMENT: &str = "https://github.com/user-attachments/assets/";
/// As long as one: 0 for a digit of it.
const UUID: &str = "00000000-0000-0000-0000-000000000000";

/// `text` begins with one.
fn is_uuid(text: &str) -> bool {
    let fits = |(c, form): (u8, u8)| if form == b'-' { c == b'-' } else { c.is_ascii_hexdigit() };
    text.len() >= UUID.len() && text.bytes().zip(UUID.bytes()).all(fits)
}

/// What comes after `before` (in small letters) is the address of an image: `![…](` or `<img … src=` is at its end.
fn is_image(before: &str) -> bool {
    let markdown = before.strip_suffix('<').unwrap_or(before).trim_end();
    if let Some(alt) = markdown.strip_suffix("](") {
        // No other ] or line since its ![.
        let alt = &alt[alt.rfind(['\n', ']']).map_or(0, |i| i + 1)..];
        return alt.contains("![");
    }
    let html = before.strip_suffix(['"', '\'']).unwrap_or(before).trim_end();
    let Some(html) = html.strip_suffix('=').and_then(|h| h.trim_end().strip_suffix("src")) else {
        return false;
    };
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    // In a tag img that is not closed yet, and a name of its own.
    let tag = html.rfind("<img").map(|i| &html[i + "<img".len()..]);
    tag.is_some_and(|t| t.starts_with(|c| !is_word(c)) && !t.contains('>') && !t.ends_with(is_word))
}

/// The checks as they are shown: the last run of each name, those that failed first, then those that run, then the others
/// in the order given.
pub fn shown_checks(checks: &[Check]) -> Vec<&Check> {
    // By name: the place of its last run, and when that began; one that has not yet is the last.
    let mut last: BTreeMap<&str, (i64, usize)> = BTreeMap::new();
    for (i, check) in checks.iter().enumerate() {
        let run = (check.started_at.unwrap_or(i64::MAX), i);
        let latest = last.entry(&check.name).or_insert(run);
        *latest = run.max(*latest);
    }
    let mut shown: Vec<usize> = last.into_values().map(|(_, i)| i).collect();
    shown.sort_unstable_by_key(|i| (Reverse(urgency(checks[*i].state)), *i));
    shown.into_iter().map(|i| &checks[i]).collect()
}

fn urgency(state: CheckState) -> u8 {
    match state {
        CheckState::Failure => 2,
        CheckState::Pending => 1,
        _ => 0,
    }
}

/// How many of them failed, run, passed, and are none of these, as badges: "失敗 2", "実行中 1", "成功 14", "その他 3".
pub fn check_counts<'t>(t: &'t Tree, checks: &[Check]) -> Vec<NodeRef<'t>> {
    let shown = shown_checks(checks);
    let count = |is: fn(CheckState) -> bool| shown.iter().filter(|c| is(c.state)).count();
    let counts = [
        (check(CheckState::Failure), count(|s| s == CheckState::Failure)),
        (check(CheckState::Pending), count(|s| s == CheckState::Pending)),
        (check(CheckState::Success), count(|s| s == CheckState::Success)),
        (
            look("circle-minus", Tone::Neutral, "その他"),
            count(|s| matches!(s, CheckState::Skipped | CheckState::Cancelled | CheckState::Neutral)),
        ),
    ];
    let badge = |(look, n): (Look, usize)| t.badge(format!("{} {n}", look.label)).icon(look.icon).tone(look.tone);
    counts.into_iter().filter(|(_, n)| *n > 0).map(badge).collect()
}

/// [`shown_checks`], each a row that opens its details; "チェックはありません。" without any.
pub fn checks<'t>(t: &'t Tree, checks: &[Check]) -> NodeRef<'t> {
    if checks.is_empty() {
        return t.text("チェックはありません。").muted();
    }
    t.rows(shown_checks(checks).into_iter().map(|c| check_row(t, c)))
}

/// One of them, for a list with more in its rows (a log, a button that runs it again).
pub fn check_row<'t>(t: &'t Tree, check: &Check) -> NodeRef<'t> {
    t.item(&check.name)
        .icon(self::check(check.state).icon())
        .when_some(check.description.as_ref(), |r, d| r.subtitle(d))
        .when_some(check.url.as_ref(), |r, url| r.press(Target::url(url)))
        .key(&check.name)
}
