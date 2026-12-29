// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What an item belongs with: the issues a pull request closes, or the pull requests that close an issue, and an issue's
//! parent and sub-issues. Each opens in this screen, and can be taken off; more are added from a list, or by number.

use gasho_plugin::gh::State;
use gasho_plugin::tree::{NodeRef, PickerOption, Submit, SubmitOn, Tone, Tree};
use serde_json::{Value, json};

use super::change::{Change, Op};
use super::look::{Scope, look, short};
use super::model::{IssueRef, Item, Linked};
use super::place::is_same_repo;
use super::rows::{Row, could_not, none, of_read, or_none};
use super::search;
use crate::gh::Kind;

pub const LINK: &str = "link";
/// The number follows, as below.
pub const UNLINK: &str = "unlink";
/// Forms with the number of an issue.
pub const PARENT: &str = "parent";
pub const SUB: &str = "sub-issue";
pub const NO_PARENT: &str = "no-parent";
/// The repository and the number of a sub-issue follow.
pub const NO_SUB: &str = "no-sub-issue";

/// What a pull request closes once it is merged, or the pull requests that close an issue.
pub fn links<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> Row<'t> {
    let (name, kind) = match item.kind {
        Kind::Issues => ("閉じる Pull request", Kind::Pulls),
        Kind::Pulls => ("閉じる Issue", Kind::Issues),
    };
    let may_change = item.kind == Kind::Pulls && item.state == State::Open;
    let badge = |i: &Linked| {
        let l = look(kind, i.state, i.draft, i.state_reason);
        let of = format!("{}#{}", i.repo.as_deref().unwrap_or_default(), i.number);
        let repo = i.repo.as_deref().unwrap_or(s.repo());
        let target = s.place.home.target(repo, Some(kind), i.number);
        let tooltip = if i.keyword {
            format!("本文かコミットの「Closes {of}」で紐づいています。外すには、そこから消してください。")
        } else {
            i.title.clone()
        };
        let note = if i.keyword { " 本文" } else { "" };
        let is_removable = may_change && i.manual && !i.keyword && i.repo.is_none();
        t.badge(format!("{of} {}{note}", short(&i.title)))
            .tone(l.tone)
            .icon(l.icon)
            .tooltip(tooltip)
            .press(target)
            .when(is_removable, |b| b.on_remove(s.to(format!("{UNLINK}:{}", i.number))))
    };
    let read = &s.page.links;
    let mut values = of_read(t, read, |links| {
        let of = match item.kind {
            Kind::Issues => &links.closed_by,
            Kind::Pulls => &links.closes,
        };
        or_none(t, of.iter().map(badge).collect())
    });
    if may_change {
        let links = read.value.as_deref();
        let is_linked = |n: u32| links.is_some_and(|l| l.closes.iter().any(|c| c.repo.is_none() && c.number == n));
        let open = links.into_iter().flat_map(|l| &l.open).filter(|o| !is_linked(o.number));
        let options = open.map(|o| PickerOption::new(o.number.to_string(), format!("#{} {}", o.number, o.title)));
        let picker = search::plus(t, s, "閉じる Issue を足す", LINK, options);
        values.push(search::of_read(picker, read));
    }
    Row::new(name, values)
}

/// Has the pull request close the issue `number` once it is merged, or no more.
pub fn link(s: &Scope<'_>, number: u32, linked: bool) -> Change {
    let id = s.id();
    let op =
        |linked: bool, summary: String| Op::new("link-issue", json!({ "issue": number, "linked": linked }), summary);
    let off = format!("{id} が閉じる Issue から #{number} を外す");
    if linked {
        let on = op(true, format!("{id} が閉じる Issue に #{number} を足す"));
        let done = format!("閉じる Issue に #{number} を足しました");
        Change::new(format!("link+{number}"), on, done).undo(op(false, off))
    } else {
        let back = op(true, format!("{id} が閉じる Issue に #{number} を足し直す"));
        let done = format!("閉じる Issue から #{number} を外しました");
        Change::new(format!("link-{number}"), op(false, off), done).undo(back)
    }
}

/// An issue's parent and sub-issues.
pub fn family<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> Vec<Row<'t>> {
    if item.kind != Kind::Issues {
        return Vec::new();
    }
    let read = &s.page.family;
    let Some(family) = &read.value else {
        return match &read.error {
            Some(e) => {
                let words = could_not(t, Tone::Warning, format!("読めませんでした：{e}"));
                vec![Row::new("親と sub-issue", vec![words])]
            }
            None => ["親", "sub-issue"].map(|name| Row::new(name, vec![t.spinner()])).into(),
        };
    };
    let issue = |i: &IssueRef, remove: NodeRef<'t>| {
        let l = look(Kind::Issues, i.state, false, i.state_reason);
        t.item(format!("{} {}", name(s, i), i.title))
            .icon(l.icon())
            .tooltip(format!("{}#{}：{}", i.repo, i.number, i.title))
            .press(s.place.home.target(&i.repo, Some(Kind::Issues), i.number))
            .trailing([remove])
            .key(format!("{}#{}", i.repo, i.number))
    };
    let remove = |action: String, words: String, id: &str| {
        let button = t.button("", s.to(action)).icon("x").ghost().tooltip(words);
        s.runs(button, id)
    };
    let mut parent = Row::new("親", Vec::new());
    match &family.parent {
        Some(p) => {
            let words = format!("{} の sub-issue から外す", name(s, p));
            let button = remove(NO_PARENT.into(), words, "parent-");
            parent.below.push(t.rows([issue(p, button)]));
        }
        None => parent.values = vec![none(t), by_number(t, s, "親を決める", PARENT)],
    }
    let children = &family.children;
    let add = by_number(t, s, "sub-issue を足す", SUB);
    let mut subs = Row::new("sub-issue", Vec::new());
    if children.is_empty() {
        subs.values = vec![none(t), add];
    } else {
        let closed = children.iter().filter(|c| c.state == State::Closed).count();
        let words = format!("{} 件中 {closed} 件を閉じた", children.len());
        let done = t.progress(words).value(closed as f64 / children.len() as f64);
        subs.values = vec![done.tone(Tone::Merged), add];
        let row = |c: &IssueRef| {
            let of = format!("{}#{}", c.repo, c.number);
            let words = format!("{} を sub-issue から外す", name(s, c));
            issue(c, remove(format!("{NO_SUB}:{of}"), words, &format!("sub-{of}")))
        };
        subs.below = vec![t.rows(children.iter().map(row))];
    }
    vec![parent, subs]
}

/// By its number alone when it is of the item's repository.
fn name(s: &Scope<'_>, i: &IssueRef) -> String {
    let of = if is_same_repo(&i.repo, s.repo()) { "" } else { &i.repo };
    format!("{of}#{}", i.number)
}

/// A "+" that opens a box for the number of an issue of the item's repository. `action` is also the id of its change.
fn by_number<'t>(t: &'t Tree, s: &Scope<'_>, label: &str, action: &str) -> NodeRef<'t> {
    let field = t.field("number", "").placeholder("番号（#17）か URL").autofocus();
    let form = t.form(
        [field.key(format!("{action}-number"))],
        [Submit::new("決める", s.to(action))],
    );
    let opens = |form| t.popover("", [form]).icon("plus").ghost().tooltip(label);
    s.sends_from(opens, form.submit_on(SubmitOn::Enter).reset(), action)
}

/// What was typed as the number of an issue: "17", "#17", or its address on GitHub, full-width too.
pub fn number_from(text: &str, repo: &str) -> Result<u32, String> {
    let ascii = |c: char| match c {
        '！'..='～' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
        '　' => ' ',
        c => c,
    };
    let text: String = text.chars().map(ascii).collect();
    let text = text.trim();
    let lower = text.to_ascii_lowercase();
    let page = |scheme: &str| {
        let after = lower
            .strip_prefix(scheme)?
            .strip_prefix("github.com/")?
            .strip_prefix(&repo.to_ascii_lowercase())?;
        let after = after
            .strip_prefix("/issues/")
            .or_else(|| after.strip_prefix("/pull/"))?;
        after.split(['/', '?', '#']).next()
    };
    let digits = page("https://").or_else(|| page("http://"));
    let digits = digits.unwrap_or_else(|| text.strip_prefix('#').unwrap_or(text));
    let is_number = (1..=9).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit());
    let number = is_number.then(|| digits.parse().ok()).flatten().filter(|n| *n > 0);
    number.ok_or_else(|| format!("{repo} の Issue の番号か URL を入れてください。"))
}

/// Makes `child` a sub-issue of `parent`, or takes it off. A repository is said when it is another than the item's.
fn sub_issue(s: &Scope<'_>, adds: bool, parent: (&str, u32), child: (&str, u32), summary: String) -> Op {
    let action = if adds { "add" } else { "remove" };
    let mut params = json!({ "action": action, "parent": parent.1, "child": child.1 });
    for (key, repo) in [("parentRepo", parent.0), ("childRepo", child.0)] {
        if !is_same_repo(repo, s.repo()) {
            params[key] = Value::from(repo);
        }
    }
    Op::new("sub-issue", params, summary)
}

pub fn set_parent(s: &Scope<'_>, item: &Item, number: u32) -> Change {
    let (id, own) = (s.id(), (s.repo(), item.number));
    let op = |adds, summary| sub_issue(s, adds, (s.repo(), number), own, summary);
    let on = op(true, format!("{id} を #{number} の sub-issue にする"));
    let off = op(false, format!("{id} を #{number} の sub-issue から外す"));
    Change::new(PARENT, on, format!("#{number} の sub-issue にしました")).undo(off)
}

pub fn no_parent(s: &Scope<'_>, item: &Item) -> Option<Change> {
    let parent = s.page.family.value.as_ref()?.parent.as_ref()?;
    let (id, of, own) = (s.id(), name(s, parent), (s.repo(), item.number));
    let op = |adds, summary| sub_issue(s, adds, (&parent.repo, parent.number), own, summary);
    let off = op(false, format!("{id} を {of} の sub-issue から外す"));
    let back = op(true, format!("{id} を {of} の sub-issue に戻す"));
    Some(Change::new("parent-", off, format!("{of} の sub-issue から外しました")).undo(back))
}

pub fn add_sub(s: &Scope<'_>, item: &Item, number: u32) -> Change {
    let (id, own) = (s.id(), (s.repo(), item.number));
    let op = |adds, summary| sub_issue(s, adds, own, (s.repo(), number), summary);
    let on = op(true, format!("{id} に sub-issue #{number} を足す"));
    let off = op(false, format!("{id} の sub-issue から #{number} を外す"));
    let done = format!("sub-issue に #{number} を足しました");
    Change::new(SUB, on, done).undo(off)
}

/// `of`: as [`NO_SUB`] says it.
pub fn no_sub(s: &Scope<'_>, item: &Item, of: &str) -> Option<Change> {
    let children = &s.page.family.value.as_ref()?.children;
    let child = children.iter().find(|c| format!("{}#{}", c.repo, c.number) == of)?;
    let (id, words, own) = (s.id(), name(s, child), (s.repo(), item.number));
    let op = |adds, summary| sub_issue(s, adds, own, (&child.repo, child.number), summary);
    let off = op(false, format!("{id} の sub-issue から {words} を外す"));
    let back = op(true, format!("{id} に sub-issue {words} を戻す"));
    let done = format!("sub-issue から {words} を外しました");
    Some(Change::new(format!("sub-{of}"), off, done).undo(back))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_issue_is_named_by_its_number_or_its_address() {
        let of = |text: &str| number_from(text, "4rtofl/a.b").ok();
        for text in [
            "17",
            " #17 ",
            "１７",
            "＃１７",
            "https://github.com/4rtofl/a.b/issues/17",
            "http://github.com/4RTOFL/A.B/pull/17?x=1#issuecomment-2",
        ] {
            assert_eq!(of(text), Some(17), "{text}");
        }
        for text in [
            "",
            "0",
            "#",
            "十七",
            "1234567890",
            "17 18",
            "https://github.com/4rtofl/aXb/issues/17",
            "https://github.com/4rtofl/a.b/commit/17",
        ] {
            assert_eq!(of(text), None, "{text}");
        }
        let why = number_from("x", "4rtofl/app").unwrap_err();
        assert_eq!(why, "4rtofl/app の Issue の番号か URL を入れてください。");
    }
}
