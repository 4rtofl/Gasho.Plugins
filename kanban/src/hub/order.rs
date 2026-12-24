// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The order of the cards in a column, and whether they show as one line: what the person chose for each column, kept on
//! the device.

use std::cmp::Ordering;

use gasho_plugin::js;
use gasho_plugin::tree::{MenuEntry, MenuItem, MenuText, NodeRef, Tree};
use gasho_plugin::view::AppInfo;
use serde::{Deserialize, Serialize};

use crate::card::{Card, Column};
use crate::hub::page::Action;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Key {
    Issue,
    Pr,
    Updated,
}

impl Key {
    pub const ALL: [Self; 3] = [Self::Issue, Self::Pr, Self::Updated];

    fn id(self) -> &'static str {
        match self {
            Self::Issue => "issue",
            Self::Pr => "pr",
            Self::Updated => "updated",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Issue => "Issue 番号",
            Self::Pr => "PR 番号",
            Self::Updated => "最終更新",
        }
    }

    fn short(self) -> &'static str {
        match self {
            Self::Issue => "Issue",
            Self::Pr => "PR",
            Self::Updated => "更新",
        }
    }

    /// What each direction means.
    fn means(self, desc: bool) -> &'static str {
        match (self, desc) {
            (Self::Updated, false) => "古い順",
            (Self::Updated, true) => "新しい順",
            (_, false) => "小さい順",
            (_, true) => "大きい順",
        }
    }

    fn of(self, c: &Card) -> Option<i64> {
        match self {
            Self::Issue => c.state.issue.and_then(|n| n.try_into().ok()),
            Self::Pr => c.state.pr.as_ref().and_then(|p| p.number.try_into().ok()),
            Self::Updated => c.state.updated_at.as_deref().and_then(js::time),
        }
    }
}

/// An order besides the default one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sort {
    pub key: Key,
    pub desc: bool,
}

fn direction(desc: bool) -> &'static str {
    if desc { "降順" } else { "昇順" }
}

/// The name the order of a column is kept by, and what is kept of `sort`: none for the default one.
pub fn kept_sort(column: Column, sort: Option<Sort>) -> (String, Option<String>) {
    let text = |s: Sort| format!("{} {}", s.key.id(), if s.desc { "desc" } else { "asc" });
    (format!("sort-{}", column.id()), sort.map(text))
}

pub fn sort_of(app: &AppInfo, column: Column) -> Option<Sort> {
    let kept = app.kept(&kept_sort(column, None).0)?;
    let (key, direction) = kept.split_once(' ')?;
    Some(Sort {
        key: Key::ALL.into_iter().find(|k| k.id() == key)?,
        desc: direction == "desc",
    })
}

pub fn kept_compact(column: Column, compact: bool) -> (String, String) {
    (
        format!("compact-{}", column.id()),
        if compact { "yes" } else { "no" }.into(),
    )
}

/// Whether the cards of a column show as one line: at first in the columns the person cannot move themselves.
pub fn is_compact(app: &AppInfo, column: Column) -> bool {
    match app.kept(&kept_compact(column, true).0) {
        Some(kept) => kept == "yes",
        None => matches!(column, Column::Review | Column::Done),
    }
}

/// The default order, in a column: the pull request that has not moved for the longest first; cards without one last.
pub fn by_default(a: &Card, b: &Card) -> Ordering {
    let (a, b) = (&a.state.updated_at, &b.state.updated_at);
    a.is_none().cmp(&b.is_none()).then_with(|| a.cmp(b))
}

/// `sort`: cards without the value stay below in either direction, and ties keep the default order.
pub fn by(sort: Sort, a: &Card, b: &Card) -> Ordering {
    match (sort.key.of(a), sort.key.of(b)) {
        (Some(a), Some(b)) if sort.desc => b.cmp(&a),
        (Some(a), Some(b)) => a.cmp(&b),
        (a, b) => a.is_none().cmp(&b.is_none()),
    }
}

/// The menu that picks the order of a column.
pub fn menu<'t>(t: &'t Tree, column: Column, sort: Option<Sort>) -> NodeRef<'t> {
    let pick = |sort| Action::Sort { column, sort }.to_string();
    let mut entries: Vec<MenuEntry> = vec![
        MenuItem::new("既定の順", pick(None))
            .hint("更新の古い順")
            .checked(sort.is_none())
            .into(),
    ];
    for key in Key::ALL {
        entries.push(MenuEntry::Heading(key.label().into()));
        for desc in [false, true] {
            let this = Sort { key, desc };
            let item = MenuItem::new(direction(desc), pick(Some(this)));
            entries.push(item.hint(key.means(desc)).checked(sort == Some(this)).into());
        }
    }
    entries.push(MenuEntry::Divider);
    entries.push(MenuText::new("番号や更新の時刻が無いカードは、どちらの向きでも下に並べます。").into());
    let name = sort.map(|s| format!("{} {}", s.key.short(), direction(s.desc)));
    let now = name.clone().unwrap_or_else(|| "既定の順".into());
    t.menu(name.unwrap_or_default(), entries)
        .icon("arrow-up-down")
        .ghost()
        .tooltip(format!("並びを変える（今は{now}）"))
        .key(format!("sort-{}", column.id()))
}

/// The button that shows the cards of a column as one line, or in full.
pub fn compact_button<'t>(t: &'t Tree, column: Column, compact: bool) -> NodeRef<'t> {
    let action = Action::Compact {
        column,
        compact: !compact,
    };
    t.button("簡潔", action.to_string())
        .ghost()
        .pressed(compact)
        .tooltip(if compact {
            "PR の題・Issue・会話の状態も表示する"
        } else {
            "1 行で表示する"
        })
        .key(format!("compact-{}", column.id()))
}
