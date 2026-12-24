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
                    id: s.machine.id,
                    name: s.machine.name,
                }),
            }
        }
        out
    }

    /// There is more than one: what is shown of one names it.
    pub fn several(&self) -> bool {
        self.ready.len() + self.others.len() > 1
    }
}
