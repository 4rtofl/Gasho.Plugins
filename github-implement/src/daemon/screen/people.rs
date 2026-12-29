// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The assignees, and the reviewers of a pull request with where each stands: more are picked from the repository's
//! people, and a × takes one off, or a request for a review back.

use gasho_plugin::gh::State;
use gasho_plugin::tree::{NodeRef, Tone, Tree};
use serde_json::json;

use super::change::{Change, Op};
use super::look::Scope;
use super::model::{Item, Reviewer, ReviewerState};
use super::rows::{Row, or_none};
use super::search::{self, Choice, Which};
use crate::gh::Kind;

pub const ASSIGN: &str = "assign";
pub const ASSIGN_ME: &str = "assign-me";
/// The login follows, as the reviewer's name does.
pub const UNASSIGN: &str = "unassign";
pub const ASK: &str = "ask-review";
pub const ASK_AGAIN: &str = "ask-review-again";
pub const TAKE_BACK: &str = "take-back-review";

pub fn assignees<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> Row<'t> {
    let badge = |a: &String| {
        t.badge(a)
            .when_some(s.avatar(Some(a)), NodeRef::image)
            .on_remove(s.to(format!("{UNASSIGN}:{a}")))
    };
    let mut values = or_none(t, item.assignees.iter().map(badge).collect());
    let meta = s.page.repo.value.as_deref();
    let is_free = |login: &String| !item.assignees.contains(login);
    if let Some(me) = meta.and_then(|m| m.me.as_ref()).filter(|me| is_free(me)) {
        let button = t.button("自分を担当にする", s.to(ASSIGN_ME)).ghost();
        values.push(s.runs(button, &format!("assign+{me}")));
    }
    let people = meta.map_or(&[][..], |m| &m.assignable);
    let choices = people.iter().filter(|a| is_free(a)).map(Choice::named);
    let more = meta.is_some_and(|m| m.assignable_more);
    let picker = search::picker(t, s, "担当を足す", ASSIGN, choices, more.then_some(Which::Assignees));
    values.push(search::of_read(picker, &s.page.repo));
    Row::new("担当", values)
}

/// `login` as gh takes it: "@me" for its own.
pub fn assign(s: &Scope<'_>, login: &str, as_login: &str) -> Change {
    let id = s.id();
    let op = Op::new(
        "edit",
        json!({ "addAssignees": [as_login] }),
        format!("{id} の担当に {login} を足す"),
    );
    let undo = Op::new(
        "edit",
        json!({ "removeAssignees": [as_login] }),
        format!("{id} の担当から {login} を外す"),
    );
    Change::new(format!("assign+{login}"), op, format!("担当に {login} を足しました")).undo(undo)
}

pub fn unassign(s: &Scope<'_>, login: &str) -> Change {
    let id = s.id();
    let op = Op::new(
        "edit",
        json!({ "removeAssignees": [login] }),
        format!("{id} の担当から {login} を外す"),
    );
    let undo = Op::new(
        "edit",
        json!({ "addAssignees": [login] }),
        format!("{id} の担当に {login} を戻す"),
    );
    Change::new(format!("assign-{login}"), op, format!("担当から {login} を外しました")).undo(undo)
}

pub fn reviewers<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> Option<Row<'t>> {
    let is_open = item.state == State::Open;
    if item.kind != Kind::Pulls || (!is_open && item.reviewers.is_empty()) {
        return None;
    }
    let mut values = Vec::new();
    for r in &item.reviewers {
        values.push(reviewer(t, s, r, is_open));
        if is_open && r.state != ReviewerState::Requested {
            let again = t.button("", s.to(format!("{ASK_AGAIN}:{}", r.name))).icon("refresh-cw");
            let again = again.ghost().tooltip(format!("{} にレビューを頼み直す", r.name));
            values.push(s.runs(again, &format!("reviewer+{}", r.name)));
        }
    }
    let mut values = or_none(t, values);
    if is_open {
        let meta = s.page.repo.value.as_deref();
        let people = meta.map_or(&[][..], |m| &m.assignable);
        let choices = people.iter().filter(|a| may_ask(item, a)).map(Choice::named);
        let more = meta.is_some_and(|m| m.assignable_more);
        let picker = search::picker(t, s, "レビューを頼む", ASK, choices, more.then_some(Which::Reviewers));
        values.push(search::of_read(picker, &s.page.repo));
    }
    Some(Row::new("レビュアー", values))
}

/// The author cannot be asked; one who reviewed can be asked again.
pub fn may_ask(item: &Item, login: &str) -> bool {
    let waits = |r: &Reviewer| r.state == ReviewerState::Requested && r.name == login;
    item.author.as_deref() != Some(login) && !item.reviewers.iter().any(waits)
}

fn reviewer<'t>(t: &'t Tree, s: &Scope<'_>, r: &Reviewer, is_open: bool) -> NodeRef<'t> {
    let (words, tone, icon) = match r.state {
        ReviewerState::Requested => ("待ち", Tone::Neutral, "clock"),
        ReviewerState::Approved => ("承認", Tone::Success, "circle-check"),
        ReviewerState::ChangesRequested => ("修正を依頼", Tone::Warning, "circle-alert"),
        ReviewerState::Commented => ("コメント", Tone::Neutral, "message-square-text"),
        ReviewerState::Dismissed => ("取り消し", Tone::Neutral, "circle-slash"),
    };
    let is_asked = is_open && r.state == ReviewerState::Requested;
    t.badge(format!("{} {words}", r.name))
        .tone(tone)
        .icon(icon)
        .when_some(s.avatar(Some(&r.name)), NodeRef::image)
        .when(is_asked, |b| b.on_remove(s.to(format!("{TAKE_BACK}:{}", r.name))))
}

pub fn ask(s: &Scope<'_>, name: &str) -> Change {
    let id = s.id();
    let op = Op::new(
        "reviewers",
        json!({ "add": [name] }),
        format!("{id} のレビューを {name} に頼む"),
    );
    Change::new(format!("reviewer+{name}"), op, format!("{name} にレビューを頼みました")).undo(not_asked(&id, name))
}

pub fn take_back(s: &Scope<'_>, name: &str) -> Change {
    let id = s.id();
    let undo = Op::new(
        "reviewers",
        json!({ "add": [name] }),
        format!("{id} のレビューを {name} に頼み直す"),
    );
    Change::new(
        format!("reviewer-{name}"),
        not_asked(&id, name),
        format!("{name} へのレビューの依頼を取り消しました"),
    )
    .undo(undo)
}

fn not_asked(id: &str, name: &str) -> Op {
    let summary = format!("{id} の {name} へのレビューの依頼を取り消す");
    Op::new("reviewers", json!({ "remove": [name] }), summary)
}
