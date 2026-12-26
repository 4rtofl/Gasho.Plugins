// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The boards of the working servers (Cards of card.rs), read once for all the views that look at them, and only while
//! one is seen: every minute, every 2 seconds while a working server reads its repositories, and at once when a file of
//! its board plugins was saved, or when its sessions began, ended, or changed their folder or status. What the panels
//! show (Desk) is read every 5 seconds, which tells of the saved files.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::daemons::{self, WorkingServer};
use gasho_plugin::hub::host;
use gasho_plugin::reads::Reads;
use gasho_plugin::text::from_json;
use gasho_plugin::time::sleep;
use gasho_plugin::view::Session;

use crate::card::{Cards, Column, Desk};

const EVERY: Duration = Duration::from_secs(60);
const WHILE_CHECKING: Duration = Duration::from_secs(2);
/// How often the board plugins are asked for: a file saved in their folder shows after this and the reading.
const DESK_EVERY: Duration = Duration::from_secs(5);
/// What the sessions do is looked at once in this time at most: they change many times a second while an agent works.
const TOGETHER: Duration = Duration::from_secs(1);

/// The cards a reading of the repositories, or of the board plugins, moved.
#[derive(Clone, Default)]
pub struct Moved {
    /// Another one for each reading.
    pub n: u64,
    /// The column each was in before, by its id.
    pub from: Rc<BTreeMap<String, Column>>,
    /// The board plugin Claude had worked on, when the board plugins were read again after it.
    pub plugin: Option<String>,
    /// The reading is over: the next one starts anew.
    over: bool,
}

gasho_plugin::part_static! {
    static BOARDS: Reads<String, Cards> = Reads::new(read_board)
        .every(|_, b| Some(if b.is_some_and(|b| b.checking) { WHILE_CHECKING } else { EVERY }))
        // The board says when it was last read, and when that is long ago.
        .shows_time();
    static DESKS: Reads<String, Desk> = Reads::new(read_desk).every(|_, _| Some(DESK_EVERY));
    static MOVED: RefCell<BTreeMap<String, Moved>> = RefCell::default();
    /// The instances of the views of the board.
    static VIEWS: RefCell<BTreeSet<String>> = RefCell::default();
    /// Those of the panels.
    static PANELS: RefCell<BTreeSet<String>> = RefCell::default();
    static LOOKING: Cell<bool> = Cell::new(false);
    /// What there was of the sessions when they were last looked at.
    static SEEN: RefCell<Seen> = RefCell::default();
}

/// By working server.
#[derive(Default)]
struct Seen {
    /// What the cards' places come from.
    places: BTreeMap<String, Vec<(String, String, String, bool)>>,
    /// What the cards show of the sessions besides.
    names: Vec<(String, String)>,
}

/// The cards of each working server, by its id.
pub fn boards() -> Reads<String, Cards> {
    BOARDS.with(Clone::clone)
}

/// What the panels show of each working server, by its id.
pub fn desks() -> Reads<String, Desk> {
    DESKS.with(Clone::clone)
}

/// The working servers whose boards are read. Those where the kanban does not run too: they say why not.
pub fn online() -> Vec<WorkingServer> {
    let mut all = daemons::all();
    all.retain(|s| s.online);
    all
}

pub fn online_ids() -> Vec<String> {
    online().into_iter().map(|s| s.machine.id).collect()
}

/// A connected working server where the kanban runs.
pub struct Ready {
    pub id: String,
    pub name: String,
    version: String,
}

impl Ready {
    /// Why it did not answer.
    pub fn why(&self, error: &str) -> String {
        why(&self.version, error)
    }
}

pub fn ready() -> Vec<Ready> {
    let of = |s: WorkingServer| {
        Some(Ready {
            id: s.machine.id,
            name: s.machine.name,
            version: s.plugin_version?,
        })
    };
    online().into_iter().filter_map(of).collect()
}

fn number(version: &str) -> Vec<u32> {
    version.split('.').map(|n| n.parse().unwrap_or(0)).collect()
}

/// The daemon part of `version` is older than this one, and may not know what it is asked.
pub fn is_old(version: &str) -> bool {
    number(version) < number(&host::version())
}

/// Why a working server whose kanban is of `version` did not answer.
pub fn why(version: &str, error: &str) -> String {
    match is_old(version) {
        true => "カンバンの daemon の部分が古いバージョンです。カンバンを更新してください。".into(),
        false => error.into(),
    }
}

async fn read_board(server: String, fresh: bool) -> Result<Cards, PluginError> {
    if fresh {
        // It starts reading the repositories, and does not wait for it.
        daemons::call(&server, "refresh", "{}").await?;
    }
    let text = daemons::call(&server, "cards", "{}").await?;
    let now: Cards =
        from_json(&text).map_err(|e| PluginError::user(format!("working server の答えを使えませんでした（{e}）。")))?;
    if let Some(before) = boards().latest(&server).value {
        note_moved(&server, &before, &now);
    }
    Ok(now)
}

async fn read_desk(server: String, _fresh: bool) -> Result<Desk, PluginError> {
    let text = daemons::call(&server, "desk", "{}").await?;
    let desk: Desk =
        from_json(&text).map_err(|e| PluginError::user(format!("working server の答えを使えませんでした（{e}）。")))?;
    let boards = boards();
    if boards.latest(&server).value.is_some_and(|b| b.version != desk.version) {
        boards.outdate(|s| *s == server);
    }
    Ok(desk)
}

/// Keeps which cards a reading moved. One that goes on a while tells of its repositories as they are read. That of the
/// board plugins read again after Claude's work stays till another moves a card, or they are read again.
fn note_moved(server: &str, before: &Cards, now: &Cards) {
    let read_again = (before.updated_at, &before.version) != (now.updated_at, &now.version);
    MOVED.with(|m| {
        let mut m = m.borrow_mut();
        let moved = m.entry(server.into()).or_insert_with(|| Moved {
            over: true,
            ..Moved::default()
        });
        let worked = before
            .working
            .clone()
            .filter(|_| now.working.is_none() && before.version != now.version);
        if read_again {
            let old: BTreeMap<&str, Column> = before.cards.iter().map(|c| (c.state.id.as_str(), c.column)).collect();
            let mut from = if moved.over || worked.is_some() {
                BTreeMap::new()
            } else {
                BTreeMap::clone(&moved.from)
            };
            let known = from.len();
            for card in &now.cards {
                if let Some(column) = old.get(card.state.id.as_str()).filter(|c| **c != card.column) {
                    from.entry(card.state.id.clone()).or_insert(*column);
                }
            }
            moved.over = !now.checking;
            if moved.plugin.is_some() && worked.is_none() && from.len() == known && before.version == now.version {
                return;
            }
            moved.n += 1;
            moved.from = Rc::new(from);
            moved.plugin = worked;
        } else if !now.checking {
            moved.over = true;
        }
    });
}

/// The cards of `server` that its last reading moved.
pub fn moved(server: &str) -> Moved {
    MOVED.with(|m| m.borrow().get(server).cloned()).unwrap_or_default()
}

// ---- the views ----

pub fn add_view(instance: &str) {
    VIEWS.with(|v| v.borrow_mut().insert(instance.into()));
}

pub fn remove_view(instance: &str) {
    VIEWS.with(|v| v.borrow_mut().remove(instance));
    // A question it asked is another view's now.
    draw_all();
}

pub fn is_open(instance: &str) -> bool {
    VIEWS.with(|v| v.borrow().contains(instance))
}

pub fn views() -> Vec<String> {
    VIEWS.with(|v| v.borrow().iter().cloned().collect())
}

pub fn add_panel(instance: &str) {
    PANELS.with(|p| p.borrow_mut().insert(instance.into()));
}

pub fn remove_panel(instance: &str) {
    PANELS.with(|p| p.borrow_mut().remove(instance));
}

pub fn draw_all() {
    let panels = PANELS.with(|p| p.borrow().clone());
    views().iter().chain(&panels).for_each(|v| gasho_plugin::invalidate(v));
}

// ---- the sessions ----

/// A session's name for the person, as Gasho has it elsewhere: the one Gasho gave it, or else what it is about.
pub fn label(s: &Session) -> String {
    let given = |t: &Option<String>| t.clone().filter(|t| !t.is_empty());
    let name = if s.managed { given(&s.name) } else { None };
    let folder = || s.cwd.split('/').rfind(|p| !p.is_empty()).map(str::to_owned);
    name.or_else(|| given(&s.title))
        .or_else(|| given(&s.name))
        .or_else(folder)
        .unwrap_or_else(|| s.id.chars().take(8).collect())
}

/// When it was used last: its latest activity, or for one with no conversation, its start.
pub fn last_used(s: &Session) -> u64 {
    s.last_activity_at.or(s.started_at).unwrap_or(0)
}

/// The sessions changed: soon after, the boards whose cards may have moved are read, and the views drawn again when only
/// a name or the order of the sessions did.
pub fn sessions_changed() {
    let seen = VIEWS.with(|v| !v.borrow().is_empty()) || PANELS.with(|p| !p.borrow().is_empty());
    if !seen || LOOKING.with(|l| l.replace(true)) {
        return;
    }
    gasho_plugin::spawn(async {
        sleep(TOGETHER).await;
        LOOKING.with(|l| l.set(false));
        look();
    });
}

/// Remembers the sessions as they are; `None` for the working servers there were none of before.
pub fn look() {
    let mut all = daemons::sessions();
    let mut now = Seen::default();
    all.sort_by_key(|s| std::cmp::Reverse(last_used(s)));
    now.names = all.iter().map(|s| (s.id.clone(), label(s))).collect();
    all.sort_by(|a, b| a.id.cmp(&b.id));
    for s in all {
        let of = now.places.entry(s.machine).or_default();
        of.push((s.id, s.cwd, s.status, s.managed));
    }
    let (moved, named): (Vec<String>, bool) = SEEN.with(|seen| {
        let mut seen = seen.borrow_mut();
        let servers: BTreeSet<&String> = seen.places.keys().chain(now.places.keys()).collect();
        let other = |s: &&String| seen.places.get(*s) != now.places.get(*s);
        let moved = servers.into_iter().filter(other).cloned().collect();
        let named = seen.names != now.names;
        *seen = now;
        (moved, named)
    });
    if !moved.is_empty() {
        boards().outdate(|s| moved.contains(s));
        desks().outdate(|s| moved.contains(s));
    }
    if named {
        draw_all();
    }
}
