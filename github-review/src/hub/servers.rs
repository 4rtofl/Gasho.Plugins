// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The working servers as the page sees them: those that answer, and why the others do not.

use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::daemons::{self, WorkingServer};
use gasho_plugin::reads::{Reads, WatchAll};
use gasho_plugin::view::Context;

gasho_plugin::part_static! {
    /// Why the daemon part does not run on a working server that is connected, as the error of the read: the Gasho server
    /// tells it to who calls a method there, and nowhere else.
    static NOT_RUNNING: Reads<String, ()> = Reads::new(call).every(|_, _| Some(Duration::from_secs(8)));
}

async fn call(machine: String, _fresh: bool) -> Result<(), PluginError> {
    daemons::call(&machine, "watched", "{}").await.map(drop)
}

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
    pub others: Vec<(String, String)>,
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
                (true, None) => {
                    let told = NOT_RUNNING.with(|r| r.latest(&s.machine.id)).error;
                    Some(told.unwrap_or_else(|| "daemon の部分を使えません。".into()))
                }
                (false, _) => Some("working server がオフラインです。".into()),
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

/// Why no working server can read, for a view that says so: asked for only while none can.
pub struct WhyNone(WatchAll<String, ()>);

impl WhyNone {
    pub fn new(instance: &str, context: &Context) -> Self {
        Self(NOT_RUNNING.with(|r| r.watch_all(instance, context, Self::asked())))
    }

    /// To be called when the working servers changed, and with the view's `update`.
    pub fn update(&self, context: &Context) {
        self.0.update(context, Self::asked());
    }

    fn asked() -> Vec<String> {
        let all = daemons::all();
        let runs = |s: &WorkingServer| s.plugin_version.is_some();
        if all.iter().any(|s| s.online && runs(s)) {
            return Vec::new();
        }
        let connected = all.into_iter().filter(|s| s.online);
        connected.map(|s| s.machine.id).collect()
    }
}
