// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The hub part of the Git plugin (hub.wasm): the tile "GitHub" of the home screen, with how many issues and pull requests
//! are open in each repository that the sessions started from Gasho work in. It asks the daemon part of the working
//! server of such a session (`list`), which reads only what that session's folder has; each count opens the list beside
//! the session.

use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::hub::HubPlugin;
use gasho_plugin::reads::{Latest, Reads, WatchAll};
use gasho_plugin::text::from_json;
use gasho_plugin::tree::{NodeRef, Target, Tone, Tree};
use gasho_plugin::view::{Context, View, ViewContext};
use gasho_plugin::{PluginError, daemons, invalidate};
use serde_json::{Value, json};

use crate::place::{Here, Kind, params, repos_of, with};

pub struct Git;

impl HubPlugin for Git {
    type View = Tile;

    fn changed(what: String, _key: Option<String>) {
        if !matches!(what.as_str(), "sessions" | "machines") {
            return;
        }
        let now = places();
        let shown = SHOWN.with(|s| s.borrow().clone());
        for (instance, _) in shown.iter().filter(|(_, drawn)| *drawn.borrow() != now) {
            invalidate(instance);
        }
    }
}

/// A repository on GitHub, and the session whose panel shows its lists.
#[derive(Clone, Debug, PartialEq)]
struct Place {
    machine: String,
    session: String,
    here: Here,
    /// The plugin's daemon part is there, to be asked.
    ready: bool,
}

impl Place {
    /// GitHub takes capitals and small letters for the same.
    fn repo(&self) -> String {
        self.here.path().to_lowercase()
    }

    fn key(&self, kind: Kind) -> Key {
        (self.machine.clone(), self.repo(), kind)
    }
}

/// The working server, the repository (owner/name in small letters), and which list.
type Key = (String, String, Kind);

/// How many are open.
#[derive(Clone, Debug, PartialEq)]
struct Count {
    n: usize,
    /// More than that.
    truncated: bool,
    /// Issues are turned off in the repository.
    disabled: bool,
}

/// They are read again when older than this.
const STALE: Duration = Duration::from_secs(5 * 60);

gasho_plugin::part_static! {
    /// One that could not be read yet is not asked again by itself.
    static COUNTS: Reads<Key, Count> = Reads::new(|key, _| count(key))
        .stale_after(STALE)
        .every(|_, count| count.map(|_| STALE))
        .keep(200);
    /// What each tile that shows has drawn.
    static SHOWN: RefCell<BTreeMap<String, Rc<RefCell<Vec<Place>>>>> = RefCell::default();
}

/// Each repository once, through the session that comes first: those that wait (they need an answer), then those that
/// work, then the idle ones; the latest activity first within each.
fn places() -> Vec<Place> {
    let servers: BTreeMap<String, bool> = daemons::all()
        .into_iter()
        .filter(|w| w.online)
        .map(|w| (w.machine.id, w.plugin_version.is_some()))
        .collect();
    let mut sessions = daemons::sessions();
    sessions.retain(|s| s.managed && servers.contains_key(&s.machine));
    sessions.sort_by_key(|s| {
        let status = match s.status.as_str() {
            "waiting" => 0,
            "busy" => 1,
            "idle" => 2,
            _ => 3,
        };
        (status, Reverse(s.last_activity_at))
    });
    let mut places: Vec<Place> = Vec::new();
    for session in &sessions {
        for here in repos_of(session) {
            let place = Place {
                machine: session.machine.clone(),
                session: session.id.clone(),
                here,
                ready: servers[&session.machine],
            };
            if places.iter().all(|p| p.repo() != place.repo()) {
                places.push(place);
            }
        }
    }
    places
}

async fn count(key: Key) -> Result<Count, PluginError> {
    // The session it is asked through may be another by now.
    let place = places().into_iter().find(|p| p.key(key.2) == key);
    let place = place.ok_or_else(|| PluginError::user("このリポジトリで作業しているセッションは、もうありません。"))?;
    let mut asked = json!({ "kind": key.2.as_str(), "session": place.session });
    if let Some(inside) = &place.here.inside {
        asked["repo"] = inside.as_str().into();
    }
    let answer = daemons::call(&place.machine, "list", &asked.to_string()).await?;
    let list: Value = from_json(&answer).map_err(|e| PluginError::internal(format!("list is no JSON: {e}")))?;
    let items = list["items"].as_array();
    Ok(Count {
        n: items.ok_or_else(|| PluginError::internal("list has no items"))?.len(),
        truncated: list["truncated"] == true,
        disabled: list["disabled"] == true,
    })
}

pub struct Tile {
    instance: String,
    context: Context,
    counts: WatchAll<Key, Count>,
    drawn: Rc<RefCell<Vec<Place>>>,
}

impl View for Tile {
    fn new(instance: String, context: Context) -> Self {
        let counts = COUNTS.with(|r| r.watch_all(&instance, &context, []));
        let drawn: Rc<RefCell<Vec<Place>>> = Rc::default();
        SHOWN.with(|s| s.borrow_mut().insert(instance.clone(), drawn.clone()));
        let tile = Self {
            instance,
            context,
            counts,
            drawn,
        };
        tile.look(&places());
        tile
    }

    fn update(&self, _before: &ViewContext) {
        self.look(&places());
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let places = places();
        self.look(&places);
        let root = if places.is_empty() {
            let none = "Gasho から起動したセッションのうち、GitHub のリポジトリで作業しているものはありません。";
            t.text(none).muted()
        } else {
            t.column(places.iter().map(|p| self.repo(t, p)))
        };
        self.drawn.replace(places);
        root
    }
}

impl Tile {
    /// What the counts of the tile are of.
    fn look(&self, places: &[Place]) {
        let ready = places.iter().filter(|p| p.ready);
        let keys = ready.flat_map(|p| Kind::ALL.map(|kind| p.key(kind)));
        self.counts.update(&self.context, keys);
    }

    fn repo<'t>(&self, t: &'t Tree, place: &Place) -> NodeRef<'t> {
        let counts = Kind::ALL.map(|kind| (kind, self.counts.latest(&place.key(kind))));
        let button = |(kind, count): &(Kind, Latest<Count>)| {
            let list = Target::session_panel(&place.machine, &place.session, kind.as_str());
            let list = with(list, params(None, place.here.inside.as_deref()));
            let button = t.button(kind.title(), list).icon(kind.icon()).ghost();
            let said = if place.ready { said(count) } else { "-".into() };
            button.badge(said).key(kind.as_str())
        };
        let path = place.here.path();
        let mut lines = vec![t.text(&path).strong(), t.row(counts.iter().map(button))];
        let why = counts.iter().find_map(|(_, c)| c.error.as_ref());
        lines.extend(why.map(|why| t.text(why).small().tone(Tone::Danger)));
        t.column(lines).key(path)
    }
}

/// "12", "50+", "無効", "…" while it is read for the first time, "-" when it is not known.
fn said(count: &Latest<Count>) -> String {
    match &count.value {
        Some(c) if c.disabled => "無効".into(),
        Some(c) => format!("{}{}", c.n, if c.truncated { "+" } else { "" }),
        None if count.reading => "…".into(),
        None => "-".into(),
    }
}

impl Drop for Tile {
    fn drop(&mut self) {
        SHOWN.with(|s| s.borrow_mut().remove(&self.instance));
    }
}
