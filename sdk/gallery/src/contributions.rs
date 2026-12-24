// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the gallery adds to Gasho's own lists: the buttons of a session's header, the tabs of a worktree, the groups of
//! the sidebar's sessions and worktrees, and a badge.

use std::cell::RefCell;
use std::collections::BTreeMap;

use gasho_plugin::PluginError;
use gasho_plugin::tree::{self, Dropped, EventValue, NodeRef, Target, Tree, UiEvent, WitTree};
use gasho_plugin::view::{Screen, Session, Worktree};

use crate::events::Events;
use crate::kinds::KINDS;
use crate::known::Known;
use crate::places::{SESSION_PANEL, WORKTREE_VIEW};

/// The groups: the key, which is the id too, the title and the icon.
const GROUPS: [(&str, &str, &str); 3] = [
    ("now", "いま", "circle-play"),
    ("later", "あとで", "clock"),
    ("done", "済んだもの", "circle-check"),
];

/// What the lists' own events changed: it belongs to no view, and goes when the part stops.
#[derive(Default)]
struct Lists {
    events: Events,
    /// The group that a session (by its id) or a worktree (by its path) was dropped in: the first until then.
    groups: BTreeMap<String, String>,
    /// The views that show, which show the events too.
    views: Vec<String>,
}

gasho_plugin::part_static! {
    static LISTS: RefCell<Lists> = RefCell::default();
}

/// The view `instance` shows, and is drawn again after an event of the lists, until [`hidden`].
pub fn shown(instance: &str) {
    LISTS.with(|l| l.borrow_mut().views.push(instance.into()));
}

pub fn hidden(instance: &str) {
    LISTS.with(|l| l.borrow_mut().views.retain(|v| v != instance));
}

/// The events of the lists, in a view.
pub fn events<'t>(t: &'t Tree, title: &str, none: &str) -> NodeRef<'t> {
    LISTS.with(|l| l.borrow().events.draw(t, title, none))
}

/// The group of a session, by its id, or of a worktree, by its path.
pub fn group_of(item: &str) -> String {
    let group = LISTS.with(|l| l.borrow().groups.get(item).cloned());
    group.unwrap_or_else(|| GROUPS[0].0.into())
}

/// The tree of a place: none for one it adds nothing to.
pub fn contribution(place: &str, known: &Known, session: Option<Session>, worktree: Option<Worktree>) -> WitTree {
    let t = Tree::new();
    let count = LISTS.with(|l| l.borrow().events.count).to_string();
    let root = match place {
        "session-header" => {
            let Some(s) = session else { return tree::nothing() };
            let panel = Target::session_panel(s.machine, s.id, SESSION_PANEL);
            t.row([
                t.button("見本", panel.param("kind", "layout")).icon("box").ghost(),
                t.button("", "header").icon("hand").tooltip("押すと届く").badge(count),
            ])
        }
        "worktree-tabs" if worktree.is_some() => t.rows(KINDS.iter().take(2).map(|kind| {
            t.worktree_tab(WORKTREE_VIEW, format!("見本：{}", kind.title))
                .param("kind", kind.id)
                .icon(kind.icon)
                .badge(count.as_str())
                .tooltip("部品の見本を、worktree の画面に出す")
        })),
        "session-categories" => groups(
            &t,
            known.sessions.iter().map(|s| {
                let item = t.session_item(&s.machine, &s.id).key(&s.id);
                (group_of(&s.id), item)
            }),
        ),
        "worktree-groupings" => groups(
            &t,
            known.worktrees.iter().map(|w| {
                let item = t.worktree_item(&w.machine, &w.path).key(&w.path);
                (group_of(&w.path), item)
            }),
        ),
        "sidebar-badges" => t.badge(count).tooltip("一覧で届いた操作の数"),
        _ => return tree::nothing(),
    };
    t.finish(root)
}

/// The groups, each with the items of its id.
fn groups<'t>(t: &'t Tree, items: impl Iterator<Item = (String, NodeRef<'t>)>) -> NodeRef<'t> {
    let items: Vec<_> = items.collect();
    t.rows(GROUPS.map(|(id, title, icon)| {
        let of_it = items.iter().filter(|(group, _)| group == id).map(|(_, item)| *item);
        t.group(id, title, of_it)
            .icon(icon)
            .on_drop("drop")
            .key(id)
            .when(id == "done", NodeRef::collapsed)
    }))
}

/// Something the person did in one of the places.
pub async fn contribution_event(place: String, event: UiEvent, screen: Screen) -> Result<(), PluginError> {
    let told = format!("{place} から {} が届きました。", event.action);
    let views = LISTS.with(|l| {
        let mut l = l.borrow_mut();
        l.events.add(&event);
        if let (EventValue::Drop(dropped), Some(group)) = (event.value, event.key) {
            let item = match dropped {
                Dropped::Session(s) => s.session_id,
                Dropped::Worktree(w) => w.path,
            };
            l.groups.insert(item, group);
        }
        l.views.clone()
    });
    screen.toast(&told);
    gasho_plugin::refresh();
    views.iter().for_each(|v| gasho_plugin::invalidate(v));
    Ok(())
}
