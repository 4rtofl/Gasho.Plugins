// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A pull request's branches: head → base, how far its base went on, and the pull requests from the default branch to
//! this one, and those on it. The base can be changed, and taken in.

use gasho_plugin::gh::{State, parts};
use gasho_plugin::tree::{NodeRef, Tone, Tree};
use serde_json::json;

use super::change::{Change, Op};
use super::look::{Scope, grouped, look, short};
use super::model::{Item, Pull, Stack};
use super::rows::{Row, could_not};
use super::search::{self, Which};
use crate::gh::Kind;

/// The branch is picked, or follows.
pub const BASE: &str = "base";
pub const UPDATE: &str = "update-branch";

/// The pull requests from the default branch to this one, and those on it. None when it is alone.
pub fn stack<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> Option<Row<'t>> {
    let stack = s.page.stack.value.as_ref().filter(|_| item.kind == Kind::Pulls)?;
    if stack.parents.is_empty() && stack.children.is_empty() {
        return None;
    }
    let badge = |number: u32, title: &str, state: State, draft: bool| {
        let l = look(Kind::Pulls, state, draft, None);
        let words = match state {
            State::Merged => "マージ済み",
            State::Closed => "閉じた",
            State::Open if draft => "Draft",
            State::Open => "Open",
        };
        t.badge(format!("#{number} {}", short(title)))
            .tone(l.tone)
            .icon(l.icon)
            .tooltip(format!("#{number} {title}（{words}）"))
    };
    let pull = |p: &Pull| {
        let target = s.place.home.target(s.repo(), Some(Kind::Pulls), p.number);
        badge(p.number, &p.title, p.state, p.draft).press(target)
    };
    let next = || t.icon("chevron-right");
    let root = &stack.root;
    let mut parts = vec![if root.gone {
        let words = format!("{}（消されたブランチ）", root.name);
        t.badge(words).icon("git-branch")
    } else {
        t.badge(&root.name).icon("git-branch")
    }];
    for p in &stack.parents {
        parts.extend([next(), pull(p)]);
    }
    let this = badge(item.number, &item.title, item.state, item.draft);
    parts.extend([next(), t.card([this]).selected()]);
    if !stack.children.is_empty() {
        parts.push(next());
        parts.extend(stack.children.iter().map(pull));
    }
    Some(Row::new("親と子", parts))
}

/// The commits of the base that an open pull request does not have.
pub fn behind(item: &Item, stack: Option<&Stack>) -> u32 {
    let there = stack.filter(|s| item.state == State::Open && !s.base.gone);
    there.map_or(0, |s| s.base.behind_by)
}

/// Head → base, its size, what its reviews come to, and how far its base went on.
pub fn branches<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> Option<Row<'t>> {
    let base = item.base.as_ref().filter(|_| item.kind == Kind::Pulls)?;
    let stack = s.page.stack.value.as_deref();
    let names = match &item.head {
        Some(head) => format!("{head} → {base}"),
        None => base.clone(),
    };
    let is_open = item.state == State::Open;
    let mut values = vec![t.text(names).mono()];
    values.extend(is_open.then(|| other_base(t, s, stack)));
    if let (Some(added), Some(deleted)) = (item.additions, item.deletions) {
        values.push(t.text(format!("+{}", grouped(added))).small().tone(Tone::Success));
        values.push(t.text(format!("−{}", grouped(deleted))).small().tone(Tone::Danger));
    }
    values.extend(item.review.map(|r| parts::decision(r).badge(t)));
    let behind = behind(item, stack);
    if behind > 0 {
        // GitHub offers no Update branch while the branches conflict, and gh fails on it then.
        let merge = &s.page.merge;
        let conflicts = merge.value.as_ref().is_some_and(|m| m.conflicts());
        let but = if conflicts {
            "。衝突しているので、ここからは取り込めません"
        } else {
            ""
        };
        let words = format!("base より {} commit 遅れています{but}", grouped(behind.into()));
        values.push(t.text(words).small().tone(Tone::Warning));
        if !conflicts && (merge.value.is_some() || merge.error.is_some()) {
            let button = s.does(t, "base を取り込む", "取り込んでいます…", UPDATE, UPDATE);
            values.push(button.tooltip("Update branch：GitHub で base をこの Pull request のブランチにマージする"));
        }
    }
    if let Some(e) = &s.page.stack.error {
        let words = format!("（親と子・base との差を読めませんでした：{e}）");
        values.push(could_not(t, Tone::Danger, words));
    }
    values.extend(stack.and_then(|stack| moved(t, s, stack, base, is_open)));
    Some(Row::new("ブランチ", values))
}

/// A pencil that opens the branches GitHub finds by the name typed, the default branch first.
fn other_base<'t>(t: &'t Tree, s: &Scope<'_>, stack: Option<&Stack>) -> NodeRef<'t> {
    let first = stack.and_then(|s| s.default_branch.as_deref());
    let picker = search::picker_by(
        t,
        s,
        "base を変える",
        BASE,
        [].into_iter(),
        Some(Which::Branches),
        |c| Some(c.name.as_str()) != first,
    );
    picker.icon("pencil").placeholder("ブランチの名前で探す")
}

/// Where the base belongs now, when its branch is gone or the parent was merged.
fn moved<'t>(t: &'t Tree, s: &Scope<'_>, stack: &Stack, base: &str, is_open: bool) -> Option<NodeRef<'t>> {
    let merged = stack.parents.last().filter(|p| p.state == State::Merged);
    let merged = merged.map(|p| format!("親の #{} はマージされています。", p.number));
    let into = stack.merged_into.as_ref().filter(|_| is_open);
    let move_to = into.map(|into| {
        let label = format!("base を {into} に変える");
        s.does(
            t,
            &label,
            "変えています…",
            &format!("{BASE}:{into}"),
            &format!("base:{into}"),
        )
    });
    if stack.base.gone {
        let mut words = format!("base のブランチ {base} はもうありません。");
        words.extend(merged);
        if is_open && into.is_none() {
            words += "上の「base を変える」から選び直してください。";
        }
        return Some(t.callout(Tone::Warning, words, move_to));
    }
    let words = format!("{}マージ先の {} を base にできます。", merged?, into?);
    Some(t.callout(Tone::Neutral, words, move_to))
}

pub fn change_base(s: &Scope<'_>, item: &Item, to: &str) -> Option<Change> {
    let (id, base) = (s.id(), item.base.as_ref()?);
    let op = |to: &str, summary: String| Op::new("base", json!({ "base": to }), summary);
    let change = Change::new(
        format!("base:{to}"),
        op(to, format!("{id} の base を {to} に変える")),
        format!("base を {to} に変えました"),
    );
    // A deleted branch cannot be the base again.
    let is_gone = s.page.stack.value.as_ref().is_some_and(|s| s.base.gone);
    Some(match is_gone {
        true => change,
        false => change.undo(op(base, format!("{id} の base を {base} に戻す"))),
    })
}

pub fn take_in_base(s: &Scope<'_>, item: &Item) -> Option<Change> {
    let (id, base) = (s.id(), item.base.as_ref()?);
    let op = Op::new("update-branch", json!({}), format!("{id} に base（{base}）を取り込む"));
    let done = "base を取り込みました。worktree には git pull で入ります";
    Some(Change::new(UPDATE, op, done))
}
