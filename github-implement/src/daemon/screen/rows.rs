// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What an item has besides its text, each under its name: the people, the labels, the milestone, the projects, and the
//! issues and pull requests it belongs with. On a screen wide enough, those GitHub has in its sidebar go to the right
//! column, and the others stay between the title and the tabs; on a phone, all of them are there.

use gasho_plugin::reads::Latest;
use gasho_plugin::tree::{Direction, Gap, NodeRef, PickerOption, Tone, Tree};
use serde_json::json;

use super::branches::{branches, stack};
use super::change::{Change, Op};
use super::labels::labels;
use super::links::{family, links};
use super::look::{Scope, line, utc_date};
use super::model::{Item, Milestone};
use super::people::{assignees, reviewers};
use super::projects::projects;
use super::search::{self, List};

/// The number is picked.
pub const MILESTONE: &str = "milestone";
pub const NO_MILESTONE: &str = "no-milestone";

/// A row: its name with its values beside it, and what is under them.
pub struct Row<'t> {
    name: &'static str,
    pub values: Vec<NodeRef<'t>>,
    pub below: Vec<NodeRef<'t>>,
}

impl<'t> Row<'t> {
    pub fn new(name: &'static str, values: Vec<NodeRef<'t>>) -> Self {
        Self {
            name,
            values,
            below: Vec::new(),
        }
    }

    /// Under the title.
    fn draw(self, t: &'t Tree) -> NodeRef<'t> {
        let first = line(t, [t.text(self.name).small()].into_iter().chain(self.values));
        if self.below.is_empty() {
            return first;
        }
        t.column([first].into_iter().chain(self.below))
    }

    /// In the right column.
    fn section(self, t: &'t Tree) -> NodeRef<'t> {
        let values = (!self.values.is_empty()).then(|| line(t, self.values));
        t.section(self.name, values.into_iter().chain(self.below))
    }
}

/// The rows of the left column of a wide screen.
pub fn beside_title<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> Vec<NodeRef<'t>> {
    let rows = [stack(t, s, item), branches(t, s, item)].into_iter().flatten();
    rows.chain(family(t, s, item)).map(|row| row.draw(t)).collect()
}

/// The right column of a wide screen.
pub fn side<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> NodeRef<'t> {
    let rows = [
        reviewers(t, s, item),
        Some(assignees(t, s, item)),
        Some(labels(t, s, item)),
        Some(projects(t, s)),
        Some(milestone(t, s, item)),
        Some(links(t, s, item)),
    ];
    let sections = rows.into_iter().flatten().map(|row| row.section(t));
    t.stack(Direction::Column, Gap::Large, sections)
}

/// All of them, on a phone.
pub fn all<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> Vec<NodeRef<'t>> {
    let rows = [
        Some(assignees(t, s, item)),
        Some(labels(t, s, item)),
        stack(t, s, item),
        Some(milestone(t, s, item)),
        Some(projects(t, s)),
        branches(t, s, item),
        Some(links(t, s, item)),
    ];
    let rows = rows.into_iter().flatten().chain(family(t, s, item));
    rows.chain(reviewers(t, s, item)).map(|row| row.draw(t)).collect()
}

pub fn none<'t>(t: &'t Tree) -> NodeRef<'t> {
    t.text("なし").small()
}

/// The values, or that there are none.
pub fn or_none<'t>(t: &'t Tree, values: Vec<NodeRef<'t>>) -> Vec<NodeRef<'t>> {
    if values.is_empty() { vec![none(t)] } else { values }
}

pub fn could_not<'t>(t: &'t Tree, tone: Tone, words: String) -> NodeRef<'t> {
    t.text(words).small().tone(tone)
}

/// What a read of a row's own gave, or that it goes on or failed.
pub fn of_read<'t, T>(t: &'t Tree, read: &Latest<T>, draw: impl FnOnce(&T) -> Vec<NodeRef<'t>>) -> Vec<NodeRef<'t>> {
    let mut parts = match &read.value {
        Some(data) => draw(data),
        None if read.error.is_none() => vec![t.spinner()],
        None => Vec::new(),
    };
    let error = read.error.as_ref();
    parts.extend(error.map(|e| could_not(t, Tone::Danger, format!("読めませんでした：{e}"))));
    parts
}

fn milestone<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> Row<'t> {
    let now = item.milestone.as_ref();
    let values = now.into_iter().flat_map(|m| {
        let words = due(m).map(|d| t.text(d).small());
        let badge = t.badge(&m.title).when_some(due(m), NodeRef::tooltip);
        [badge.on_remove(s.to(NO_MILESTONE))].into_iter().chain(words)
    });
    let mut values = or_none(t, values.collect());
    let read = &s.page.milestones;
    let others = read.value.iter().flat_map(|all| all.iter());
    let others = others.filter(|m| now.is_none_or(|now| now.number != m.number));
    let options = others.map(|m| {
        let option = PickerOption::new(m.number.to_string(), &m.title);
        match due(m) {
            Some(due) => option.hint(due),
            None => option,
        }
    });
    let label = match now {
        Some(_) => "マイルストーンを変える",
        None => "マイルストーンを選ぶ",
    };
    let picker = search::plus(t, s, label, MILESTONE, options).on_open(s.to(List::Milestones.on_open()));
    values.push(search::of_read(picker, read));
    Row::new("マイルストーン", values)
}

fn due(m: &Milestone) -> Option<String> {
    // GitHub keeps a due date as a moment of that day in UTC.
    m.due_on.as_deref().and_then(utc_date).map(|d| format!("{d} まで"))
}

/// Gives the item the milestone `number`, or takes away the one it has.
pub fn change_milestone(s: &Scope<'_>, item: &Item, number: Option<u32>) -> Option<Change> {
    let (id, now) = (s.id(), item.milestone.as_ref());
    let op = |number: Option<u32>, summary| Op::new("milestone", json!({ "milestone": number }), summary);
    let back = match now {
        Some(m) => op(Some(m.number), format!("{id} のマイルストーンを「{}」に戻す", m.title)),
        None => op(None, format!("{id} のマイルストーンを外す")),
    };
    let change = match number {
        Some(number) => {
            let to = s.page.milestones.value.as_ref()?.iter().find(|m| m.number == number)?;
            let change = op(Some(number), format!("{id} のマイルストーンを「{}」にする", to.title));
            Change::new(
                "milestone",
                change,
                format!("マイルストーンを「{}」にしました", to.title),
            )
        }
        None => {
            let title = &now?.title;
            let change = op(None, format!("{id} のマイルストーン「{title}」を外す"));
            Change::new("milestone", change, format!("マイルストーン「{title}」を外しました"))
        }
    };
    Some(change.undo(back))
}
