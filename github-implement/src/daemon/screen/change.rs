// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The changes a press on an item's screen makes. One runs at a time for an item, on whichever screens it is open: a
//! second press sends nothing. What it changed is then read again, and a message says that it was done, with a button
//! that puts it back when that can be.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};

use gasho_plugin::PluginError;
use serde_json::{Value, json};

use super::model::{Item, MadeAt};
use crate::gh::Kind;
use crate::{core, ops};

/// The item a change is of.
#[derive(Clone, Debug, PartialEq)]
pub struct Of {
    /// owner/name.
    pub repo: String,
    pub number: u32,
    pub kind: Kind,
}

/// An operation of [`crate::ops`] that writes.
#[derive(Clone, Debug, PartialEq)]
pub struct Op {
    name: &'static str,
    /// Beside those that say of which item.
    params: Value,
    /// What it does, for the operations log: "#17 の担当から octocat を外す".
    pub summary: String,
}

impl Op {
    pub fn new(name: &'static str, params: Value, summary: impl Into<String>) -> Self {
        Self {
            name,
            params,
            summary: summary.into(),
        }
    }

    pub async fn send(&self, of: &Of) -> Result<Value, PluginError> {
        let mut params = json!({ "op": self.name, "repo": of.repo, "number": of.number, "kind": of.kind.as_str() });
        for (name, value) in self.params.as_object().into_iter().flatten() {
            params[name] = value.clone();
        }
        core::noted(&self.summary, ops::run(ops::Kind::Write, &params)).await
    }
}

/// What a press asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    /// Which button shows that it runs.
    pub id: String,
    pub op: Op,
    /// The message once it is done: "担当から octocat を外しました".
    pub done: String,
    /// What puts it back.
    pub undo: Option<Op>,
}

impl Change {
    pub fn new(id: impl Into<String>, op: Op, done: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            op,
            done: done.into(),
            undo: None,
        }
    }

    pub fn undo(self, op: Op) -> Self {
        Self { undo: Some(op), ..self }
    }
}

/// A text of the item: a comment by its node id.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum What {
    Title,
    Body,
    Comment(String),
}

/// What was made of an item that no button takes back.
#[derive(Clone, Debug, PartialEq)]
pub enum Made {
    /// Moved to this repository.
    Moved(String, MadeAt),
    /// The pull request that reverts it.
    Reverted(MadeAt),
}

/// How long the screen says where what was made is.
const MADE_MS: u64 = 60 * 60_000;

#[derive(Clone, Debug)]
struct Saved {
    text: String,
    /// The one it was saved over: that is what the item read before still has.
    over: String,
    /// When: of the turns that [`turn`] gives.
    at: u64,
    /// When the item last changed, as it was read before.
    updated_at: String,
}

/// What goes on with an item.
#[derive(Clone, Debug, Default)]
pub struct Doing {
    /// The id of the change that runs.
    pub busy: Option<String>,
    /// The texts a change saved, until the item is read after it.
    saved: BTreeMap<What, Saved>,
    made: Option<(Made, u64)>,
    /// The views of it.
    views: BTreeSet<String>,
}

impl Doing {
    /// GitHub's text now, as far as the screen knows: `read` is what the item read last has.
    pub fn text<'a>(&'a self, what: &What, read: &'a str) -> &'a str {
        let saved = self.saved.get(what).filter(|s| s.over == read);
        saved.map_or(read, |s| &s.text)
    }

    /// A change saved it, and the item was not read since.
    pub fn is_ahead(&self, what: &What, read: &str) -> bool {
        self.saved.get(what).is_some_and(|s| s.over == read)
    }

    pub fn made(&self) -> Option<&Made> {
        let (made, at) = self.made.as_ref()?;
        (gasho_plugin::time::now().saturating_sub(*at) < MADE_MS).then_some(made)
    }
}

/// owner/name in lower case, and the number.
type Key = (String, u32);

gasho_plugin::part_static! {
    static DOING: RefCell<BTreeMap<Key, Doing>> = RefCell::default();
    static TURN: Cell<u64> = Cell::default();
}

fn key(repo: &str, number: u32) -> Key {
    (repo.to_ascii_lowercase(), number)
}

/// What goes on with an item now.
pub fn doing(repo: &str, number: u32) -> Doing {
    DOING.with(|all| all.borrow().get(&key(repo, number)).cloned().unwrap_or_default())
}

/// Changes what goes on, and has the views of the item drawn again.
fn update<T>(key: &Key, change: impl FnOnce(&mut Doing) -> T) -> T {
    let (done, views) = DOING.with(|all| {
        let mut all = all.borrow_mut();
        let of = all.entry(key.clone()).or_default();
        let done = change(of);
        let views = of.views.clone();
        if views.is_empty() && of.busy.is_none() && of.saved.is_empty() && of.made().is_none() {
            all.remove(key);
        }
        (done, views)
    });
    for view in views {
        gasho_plugin::invalidate(&view);
    }
    done
}

/// Has the views of an item drawn again.
pub fn redraw(of: &Of) {
    update(&key(&of.repo, of.number), |_| ());
}

/// `text` is saved over `over`, or was.
pub fn saved(of: &Of, item: &Item, what: &What, text: &str, over: &str) {
    let saved = Saved {
        text: text.into(),
        over: over.into(),
        at: turn(),
        updated_at: item.updated_at.clone(),
    };
    update(&key(&of.repo, of.number), |d| d.saved.insert(what.clone(), saved));
}

/// Later than all before it: which of a save and a read of the item came first.
pub fn turn() -> u64 {
    TURN.with(|t| {
        t.set(t.get() + 1);
        t.get()
    })
}

/// The item was read, from `since` on. What was saved before that is no longer shown over it: GitHub has it now, or
/// somebody changed it again, also back to what it was. An answer from before the save, which GitHub may still give for a
/// moment, says that the item did not change since.
pub fn read(repo: &str, item: &Item, since: u64) {
    let key = key(repo, item.number);
    if DOING.with(|all| all.borrow().contains_key(&key)) {
        update(&key, |d| {
            d.saved.retain(|_, s| s.at > since || s.updated_at == item.updated_at)
        });
    }
}

/// What was saved of the item was not, or was put back: it is as it was read.
pub fn not_saved(of: &Of) {
    update(&key(&of.repo, of.number), |d| d.saved.clear());
}

pub fn made(of: &Of, made: Made) {
    let at = gasho_plugin::time::now();
    update(&key(&of.repo, of.number), |d| d.made = Some((made, at)));
}

/// A view of an item, for as long as it shows it.
pub struct Viewing {
    key: Key,
    view: String,
}

impl Viewing {
    pub fn new(repo: &str, number: u32, view: &str) -> Self {
        let this = Self {
            key: key(repo, number),
            view: view.into(),
        };
        update(&this.key, |d| d.views.insert(this.view.clone()));
        this
    }

    pub fn is_of(&self, item: Option<(&str, u32)>) -> bool {
        item.is_some_and(|(repo, number)| self.key == key(repo, number))
    }
}

impl Drop for Viewing {
    fn drop(&mut self) {
        update(&self.key, |d| {
            d.views.remove(&self.view);
            // What the item is read as from now on is from after it.
            if d.views.is_empty() && d.busy.is_none() {
                d.saved.clear();
            }
        });
    }
}

/// A change that runs, until it is dropped: also when its handler is stopped.
pub struct Running(Key);

impl Running {
    /// None while another one of the item runs.
    pub fn start(of: &Of, id: &str) -> Option<Self> {
        let key = key(&of.repo, of.number);
        update(&key, |d| {
            let is_free = d.busy.is_none();
            if is_free {
                d.busy = Some(id.into());
            }
            is_free
        })
        .then_some(Self(key))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        update(&self.0, |d| d.busy = None);
    }
}
