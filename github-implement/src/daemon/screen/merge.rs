// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! An open pull request's merge, as one line: its state with why under it, and the one thing that can be done now (open
//! it on GitHub, turn auto-merge on or off, merge). The method and deleting the head branch are chosen in the menu beside
//! the merge button. Merging asks twice, as it cannot be undone here.

use gasho_plugin::tree::{Icon, MenuEntry, MenuItem, NodeRef, Target, Tone, Tree};
use serde_json::json;

use super::change::{Change, Op};
use super::look::{Scope, ago};
use super::model::{AutoMerge, Blocker, Item, Merge, Method};
use crate::gh::Kind;

/// Asks whether to merge.
const ASK: &str = "merge";
const NOT: &str = "merge-not";
pub const NOW: &str = "merge-now";
/// The method follows.
const METHOD: &str = "merge-method";
const BRANCH: &str = "merge-branch";
const AUTO_ON: &str = "auto-merge";
const AUTO_OFF: &str = "auto-merge-off";
pub const AGAIN: &str = "merge-again";

/// What the person chose for a merge. Not kept for other pull requests: deleting a branch is asked for each one.
#[derive(Default)]
pub struct Merging {
    method: Option<Method>,
    deletes_branch: bool,
    /// The head commit it was asked with: the merge is of that commit, and GitHub refuses it once the branch has moved.
    /// A read that shows another head asks again, before the button can merge.
    asked: Option<Option<String>>,
}

impl Merging {
    /// Whether `action` is one of these: they change nothing on GitHub.
    pub fn does(&mut self, action: &str, arg: &str, head: Option<String>) -> bool {
        match action {
            ASK => self.asked = Some(head),
            NOT => self.asked = None,
            METHOD => self.method = Method::ALL.into_iter().find(|m| m.id() == arg),
            BRANCH => self.deletes_branch = !self.deletes_branch,
            _ => return false,
        }
        true
    }

    /// It was answered.
    pub fn answered(&mut self) {
        self.asked = None;
    }
}

impl Merge {
    fn can(&self, method: Method) -> bool {
        method != Method::Rebase || self.rebaseable
    }

    /// The one chosen, else the one GitHub offers first, else the first of the repository's.
    fn method(&self, chosen: Option<Method>) -> Option<Method> {
        let all = [chosen, self.preferred].into_iter().flatten();
        all.chain(self.methods.iter().copied())
            .find(|m| self.methods.contains(m) && self.can(*m))
    }

    /// The head branch, when merging can delete it, and only when it is asked to.
    fn deletable(&self) -> Option<&str> {
        self.head.as_deref().filter(|_| !self.queue && !self.deletes_branch)
    }

    /// Only things that auto-merge waits for: GitHub merges once they are done.
    fn waits_only(&self) -> bool {
        let waits = |b: &Blocker| {
            matches!(
                b,
                Blocker::Checks { .. } | Blocker::Review { .. } | Blocker::Behind | Blocker::Rule
            )
        };
        self.blockers.iter().all(waits)
    }

    /// A merge queue takes a pull request that still waits, and merges it once it is ready.
    fn can_merge(&self) -> bool {
        self.blockers.is_empty() || (self.queue && self.waits_only())
    }

    /// The checks it waits for, and for nothing else.
    fn pending(&self) -> Option<&[String]> {
        match self.blockers.as_slice() {
            [Blocker::Checks { failing, pending }] if failing.is_empty() => Some(pending),
            _ => None,
        }
    }
}

/// What keeps it from being merged, a phrase each: the line joins them with 「・」, so names within one take 「、」.
fn reasons(blockers: &[Blocker], base: &str) -> Vec<String> {
    let of = |b: &Blocker| match b {
        Blocker::Draft => vec!["Draft です".into()],
        Blocker::Conflict => vec![format!("{base} と衝突しています")],
        Blocker::Checks { failing, pending } => [(failing, "通っていません"), (pending, "終わっていません")]
            .into_iter()
            .filter(|(names, _)| !names.is_empty())
            .map(|(names, words)| format!("{} が{words}", names.join("、")))
            .collect(),
        Blocker::Review { decision } if decision == "changes_requested" => vec!["修正の依頼が出ています".into()],
        Blocker::Review { .. } => vec!["承認がそろっていません".into()],
        Blocker::Behind => vec![format!("{base} より古くなっています")],
        Blocker::Unknown => vec!["GitHub がマージできるかを確かめています".into()],
        Blocker::Rule => vec![format!("{base} のルールセットを満たしていません")],
    };
    blockers.iter().flat_map(of).collect()
}

/// A mark of the state, the state with why under it, and what can be done now.
struct Line<'t> {
    mark: &'static str,
    /// It can be merged, or will be by itself.
    accent: bool,
    title: String,
    why: NodeRef<'t>,
    buttons: Vec<NodeRef<'t>>,
}

impl<'t> Line<'t> {
    fn new(t: &'t Tree, mark: &'static str, title: impl Into<String>, why: impl Into<String>) -> Self {
        Self {
            mark,
            accent: false,
            title: title.into(),
            why: t.text(why).small(),
            buttons: Vec::new(),
        }
    }

    fn accent(self) -> Self {
        Self { accent: true, ..self }
    }

    fn buttons(self, buttons: impl IntoIterator<Item = NodeRef<'t>>) -> Self {
        Self {
            buttons: buttons.into_iter().collect(),
            ..self
        }
    }

    fn draw(self, t: &'t Tree) -> NodeRef<'t> {
        let tone = if self.accent { Tone::Success } else { Tone::Neutral };
        let words = t.column([t.text(self.title).strong(), self.why]);
        let state = t.row([t.icon(Icon::new(self.mark).tone(tone)), words]);
        t.row([state, t.row(self.buttons)]).spread()
    }
}

/// None of what is not an open pull request.
pub fn section<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> Option<NodeRef<'t>> {
    if !is_of(item) {
        return None;
    }
    let read = &s.page.merge;
    let mut parts = Vec::new();
    if let Some(error) = &read.error {
        let again = t.button("読み直す", s.to(AGAIN)).when(read.reading, NodeRef::busy);
        parts.push(t.callout(Tone::Danger, error, [again]));
    }
    match read.value.as_deref() {
        Some(m) => parts.push(line(t, s, item, m).draw(t)),
        None if read.error.is_none() => parts.push(t.progress("マージの状態を読み込み中")),
        None => {}
    }
    Some(t.card(parts).key("merge"))
}

pub fn is_of(item: &Item) -> bool {
    item.kind == Kind::Pulls && item.state == gasho_plugin::gh::State::Open
}

fn line<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item, m: &Merge) -> Line<'t> {
    let on_github = || t.button("GitHub で開く", Target::url(&item.url)).icon("external-link");
    if m.queued {
        let why = "順番が来ると、GitHub がマージします";
        return Line::new(t, "list-ordered", "マージキューに入っています", why).buttons([on_github()]);
    }
    if let Some(on) = &m.auto.on {
        let button = if m.auto.can_disable {
            let button = s.does(t, "やめる", "やめています…", AUTO_OFF, AUTO_OFF);
            button.tooltip("自動マージをやめる")
        } else {
            on_github()
        };
        return auto(t, on).accent().buttons([button]);
    }

    let base = m.base.as_deref().or(item.base.as_deref()).unwrap_or("base");
    let choice = &s.looks.merging;
    let method = m.method(choice.method);
    let deletes = m.deletable().filter(|_| choice.deletes_branch);
    let off = |button: NodeRef<'t>| button.when(s.waits(), NodeRef::disabled);
    if let (Some(head), Some(method), true) = (&choice.asked, method, m.can_merge()) {
        let not = off(t.button("やめる", s.to(NOT)));
        if *head != m.head_oid {
            let first = |oid: &str| oid.chars().take(7).collect::<String>();
            let moved = head.as_ref().zip(m.head_oid.as_ref());
            let moved = moved.map(|(from, to)| format!("{} → {}・", first(from), first(to)));
            let why = format!(
                "{}中身を確かめてから、もう一度確認してください",
                moved.unwrap_or_default()
            );
            let title = "確認のあとに、head のブランチに push がありました";
            let again = off(t.button("もう一度確認する", s.to(ASK)).primary());
            return Line::new(t, "triangle-alert", title, why).buttons([not, again]);
        }
        let title = match m.queue {
            true => "マージキューに入れますか？".into(),
            false => format!("{} でマージしますか？", method.label()),
        };
        let why = match deletes {
            Some(head) => format!("{head} も消します・ここでは元に戻せません"),
            None => "ここでは元に戻せません".into(),
        };
        let yes = if m.queue {
            "マージキューに入れる"
        } else {
            "マージする"
        };
        let yes = off(t.button(yes, s.to(NOW)).primary());
        return Line::new(t, "git-merge", title, why).accent().buttons([not, yes]);
    }

    if !m.blockers.is_empty() && m.blockers.iter().all(|b| *b == Blocker::Unknown) {
        let why = "GitHub がまだ確かめています。少し待って読み直してください";
        let again = t
            .button("読み直す", s.to(AGAIN))
            .when(s.page.merge.reading, NodeRef::busy);
        return Line::new(t, "circle-dashed", "マージできるかを確かめています", why).buttons([again]);
    }
    let mut why = reasons(&m.blockers, base);
    let Some(method) = method else {
        why.push(match m.methods.is_empty() {
            true => "この repo では、どのマージの方法も許されていません".into(),
            false => "衝突するので、Rebase で並べ直せません".into(),
        });
        return Line::new(t, "ban", "マージできません", why.join("・")).buttons([on_github()]);
    };
    let blocked = || match m.pending() {
        Some(pending) => {
            let why = format!("{} が終わると、マージできます", pending.join("、"));
            Line::new(t, "clock", "チェックを待っています", why)
        }
        None => Line::new(t, "ban", "マージできません", why.join("・")),
    };
    if !m.can_merge() {
        // gh merges at once when --auto is asked for a pull request that can be merged now, so auto-merge is offered only
        // for one that waits; a draft or a conflict needs a person first.
        let auto = !m.queue && m.waits_only() && m.auto.allowed && m.auto.can_enable;
        let button = match auto {
            true => s.does(t, "自動マージを入れる", "入れています…", AUTO_ON, AUTO_ON),
            false => on_github(),
        };
        return blocked().buttons([button]);
    }
    if m.queue {
        let line = if m.blockers.is_empty() {
            let why = "マージキューに入れると、順番が来たときに GitHub がマージします";
            Line::new(t, "circle-check", "マージできます", why).accent()
        } else {
            blocked()
        };
        let ask = s.does(t, "マージキューに入れる…", "入れています…", ASK, NOW);
        return line.buttons([ask.icon("git-merge").primary()]);
    }
    let unstable =
        (!m.unstable.is_empty()).then(|| format!("必須でないチェック {} が通っていません", m.unstable.join("、")));
    let branch = match (m.deletable(), &m.head) {
        (Some(_), _) if deletes.is_some() => Some("マージしたらブランチを消す"),
        (Some(_), _) => Some("ブランチは残す"),
        (None, Some(_)) => Some("マージしたら GitHub がブランチを消す（repo の設定）"),
        (None, None) => None,
    };
    let words = unstable.into_iter().chain([method.label().into()]);
    let words: Vec<String> = words.chain(branch.map(Into::into)).collect();
    let ask = s.does(t, "マージする…", "マージしています…", ASK, NOW);
    let mut buttons = vec![ask.icon("git-merge").primary()];
    if m.methods.len() > 1 || m.head.is_some() {
        buttons.push(off(menu(t, s, m, method, choice.deletes_branch)));
    }
    Line::new(t, "circle-check", "マージできます", words.join("・"))
        .accent()
        .buttons(buttons)
}

fn auto<'t>(t: &'t Tree, on: &AutoMerge) -> Line<'t> {
    let method = on.method.label();
    let title = "自動マージが入っています";
    match (&on.by, &on.at) {
        (Some(by), Some(at)) => {
            let small = |words: String| t.text(words).small();
            let why = t.row([
                small(format!("{method}・{by} が")),
                ago(t, at),
                small("に入れました".into()),
            ]);
            Line {
                why,
                ..Line::new(t, "zap", title, "")
            }
        }
        _ => {
            let why = format!("{method}・条件がそろうと、GitHub がマージします");
            Line::new(t, "zap", title, why)
        }
    }
}

/// The methods, and whether the head branch goes with the merge.
fn menu<'t>(t: &'t Tree, s: &Scope<'_>, m: &Merge, method: Method, deletes_branch: bool) -> NodeRef<'t> {
    let of = |x: &Method| {
        let hint = match m.can(*x) {
            true => x.hint(),
            false => "衝突するので、並べ直せません",
        };
        let item = MenuItem::new(x.label(), s.to(format!("{METHOD}:{}", x.id())));
        let item = item.hint(hint).checked(*x == method);
        MenuEntry::from(if m.can(*x) { item } else { item.disabled() })
    };
    let mut entries: Vec<MenuEntry> = m.methods.iter().map(of).collect();
    if let Some(head) = &m.head {
        entries.push(MenuEntry::Divider);
        let item = match m.deletes_branch {
            true => MenuItem::new("マージしたらブランチを消す（repo の設定）", s.to(BRANCH))
                .checked(true)
                .disabled(),
            false => MenuItem::new("マージしたらブランチを消す", s.to(BRANCH)).checked(deletes_branch),
        };
        entries.push(item.hint(head).into());
    }
    t.menu("", entries).icon("chevron-down").tooltip("マージの方法を選ぶ")
}

/// The change that a press asks for. None: it is of a line that no longer shows.
pub fn change(s: &Scope<'_>, item: &Item, action: &str) -> Option<Change> {
    let m = s.page.merge.value.as_deref().filter(|_| is_of(item))?;
    let id = s.id();
    let choice = &s.looks.merging;
    let of_head = |mut params: serde_json::Value, head: &Option<String>| {
        if let Some(head) = head {
            params["head"] = head.as_str().into();
        }
        params
    };
    match action {
        NOW => {
            let head = choice
                .asked
                .as_ref()
                .filter(|head| **head == m.head_oid && m.can_merge())?;
            let method = m.method(choice.method)?;
            let deletes = m.deletable().filter(|_| choice.deletes_branch);
            let params = json!({ "action": "merge", "method": method.id(), "deleteBranch": deletes.is_some() });
            let (summary, done) = match deletes {
                _ if m.queue => (
                    format!("{id} をマージキューに入れる"),
                    "マージキューに入れました".into(),
                ),
                Some(head) => (
                    format!("{id} を {} でマージする（{head} を消す）", method.label()),
                    format!("マージして、{head} を消しました"),
                ),
                None => (
                    format!("{id} を {} でマージする", method.label()),
                    "マージしました".to_owned(),
                ),
            };
            Some(Change::new(NOW, Op::new("merge", of_head(params, head), summary), done))
        }
        AUTO_ON => {
            let method = m.method(choice.method)?;
            let params = of_head(json!({ "action": "auto", "method": method.id() }), &m.head_oid);
            let op = Op::new(
                "merge",
                params,
                format!("{id} の自動マージを入れる（{}）", method.label()),
            );
            let done = "自動マージを入れました。条件がそろうと、GitHub がマージします";
            Some(Change::new(AUTO_ON, op, done).undo(auto_off(&id)))
        }
        AUTO_OFF => {
            let method = m.auto.on.as_ref()?.method.id();
            let params = json!({ "action": "auto", "method": method });
            let undo = Op::new("merge", params, format!("{id} の自動マージを入れ直す"));
            Some(Change::new(AUTO_OFF, auto_off(&id), "自動マージをやめました").undo(undo))
        }
        _ => None,
    }
}

fn auto_off(id: &str) -> Op {
    let params = json!({ "action": "cancel-auto" });
    Op::new("merge", params, format!("{id} の自動マージをやめる"))
}
