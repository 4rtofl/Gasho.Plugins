// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The hub part's exports: the tree of the sidebar's session list, and the refresh when what it is made of changes.

use gasho_plugin::bindings::parts;
use gasho_plugin::daemons;
use gasho_plugin::hub::HubPlugin;
use gasho_plugin::tree::Tree;
use gasho_plugin::view::{NoViews, Session, Worktree};

use crate::categories::categories;

/// The place of gasho-plugin.json `wasm.contributes.sessionCategories`.
const SESSION_CATEGORIES: &str = "session-categories";

/// The hub part.
pub struct SessionListRewind;

impl HubPlugin for SessionListRewind {
    type View = NoViews;

    fn changed(what: String, _key: Option<String>) {
        // The list is made of the sessions, their worktrees and the working servers' names.
        if matches!(what.as_str(), "sessions" | "worktrees" | "machines") {
            gasho_plugin::refresh();
        }
    }

    fn contributions(place: String, _session: Option<Session>, _worktree: Option<Worktree>) -> parts::Tree {
        if place != SESSION_CATEGORIES {
            return parts::Tree { nodes: Vec::new() };
        }
        let machines: Vec<_> = daemons::all().into_iter().map(|w| w.machine).collect();
        let (sessions, worktrees) = (daemons::sessions(), daemons::worktrees());
        let t = Tree::new();
        // A group a category, of its sessions' items, in the order they show by default.
        let groups: Vec<_> = categories(&machines, &sessions, &worktrees)
            .into_iter()
            .map(|c| {
                let items: Vec<_> = c
                    .sessions
                    .iter()
                    .map(|s| t.session_item(&s.machine, &s.session_id).id())
                    .collect();
                // The group has no dimmer text after its title (WIT parts rev 1): what web.js shows there goes in the
                // title, so that two headings of the same name still tell apart.
                let title = match c.description {
                    Some(d) => format!("{} · {d}", c.title),
                    None => c.title,
                };
                t.group(c.id, title, items).id()
            })
            .collect();
        let root = t.rows(groups);
        t.finish(root)
    }
}

gasho_plugin::hub_plugin!(SessionListRewind);
