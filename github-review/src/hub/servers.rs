// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The working servers as the page sees them: those that answer, and why the others do not.

use gasho_plugin::daemons::{self, WorkingServer};

/// A working server where GitHub Review runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Server {
    pub id: String,
    pub name: String,
    /// Gasho can start sessions of Claude Code there.
    pub can_launch: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Servers {
    /// Those whose daemon part answers, in the order Gasho gives them.
    pub ready: Vec<Server>,
    /// The others: their names, and why.
    pub others: Vec<(String, &'static str)>,
}

impl Servers {
    pub fn now() -> Self {
        Self::of(daemons::all())
    }

    fn of(all: Vec<WorkingServer>) -> Self {
        let mut out = Self::default();
        for s in all {
            let why = match (s.online, &s.plugin_version) {
                (true, Some(_)) => None,
                (true, None) => Some("この working server では動かしていません。"),
                (false, _) => Some("working server がオフラインです。"),
            };
            match why {
                Some(why) => out.others.push((s.machine.name, why)),
                None => out.ready.push(Server {
                    can_launch: s.agents.iter().any(|a| a.id == "claude" && a.can_launch),
                    id: s.machine.id,
                    name: s.machine.name,
                }),
            }
        }
        out
    }

    fn get(&self, id: &str) -> Option<&Server> {
        self.ready.iter().find(|s| s.id == id)
    }

    pub fn name_of<'a>(&'a self, id: &'a str) -> &'a str {
        self.get(id).map_or(id, |s| &s.name)
    }

    pub fn can_launch(&self, id: &str) -> bool {
        self.get(id).is_some_and(|s| s.can_launch)
    }

    /// There is more than one: what is shown of one names it.
    pub fn several(&self) -> bool {
        self.ready.len() + self.others.len() > 1
    }
}
