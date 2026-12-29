// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The working servers as the page sees them: those that answer, and why the others do not.

use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::daemons::{self, WorkingServer};
use gasho_plugin::reads::{Reads, WatchAll};
use gasho_plugin::tree::{NodeRef, Tone, Tree};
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
    /// Gasho can start sessions of Claude Code there.
    pub can_launch: bool,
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
                    can_launch: s.agents.iter().any(|a| a.id == "claude" && a.can_launch),
                    id: s.machine.id,
                    name: s.machine.name,
                }),
            }
        }
        out
    }

    /// What a view shows in place of the rest when none is ready.
    pub fn unavailable<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let nothing: [NodeRef; 0] = [];
        let why = self.others.iter().map(|(name, why)| t.text(format!("{name}：{why}")));
        t.callout(
            Tone::Neutral,
            "github-review の daemon の部分が動く working server がつながると、Pull request を読みます。",
            nothing,
        )
        .title("使える working server がありません")
        .children(why)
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
