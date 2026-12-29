// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the views of a part read, kept once for all of them: of GitHub, of a working server, of a file.
//!
//! [`Reads`] keeps, by a key of the plugin's own, what was read last, when, why the last read failed, and whether it is
//! being read. A view says which keys it looks at ([`Reads::watch`]), and from then on:
//!
//! - what is not there yet, or is older than [`Reads::stale_after`], is read when the view comes to it
//! - a key is read once at a time, however many views look at it. Asked for again meanwhile, it is read once more after
//! - it is read again and again ([`Reads::every`]) only while a view that looks at it is on a screen the person can see
//!   ([`crate::view::AppInfo::visible`]). One that is seen again reads at once what grew too old
//! - when it changed, the views that look at it are asked to draw again ([`crate::invalidate`]), and no others. The same
//!   content again asks for nothing
//! - a failed read leaves what was read before, with why and when that was
//! - nothing goes on once no view looks at it, or once the part is stopped
//! - what no view looks at any more is kept for the next one, of the 32 keys looked at last ([`Reads::keep`])
//!
//! The daemon part and the hub part use it alike. None of it waits but [`Reads::read_again`] and [`Watch::read_again`]:
//! the rest may be called anywhere, `new`, `update`, `render` and `changed` too.
//!
//! What to read next may come from what was read (the pull requests of the branch that an issue names): `render`, which is
//! asked for once the issue is there, tells a second watch its key ([`Watch::update`]), and draws what that has.
//!
//! ```
//! use std::time::Duration;
//!
//! use gasho_plugin::PluginError;
//! use gasho_plugin::reads::{Reads, Watch};
//! use gasho_plugin::tree::{NodeRef, Tree, UiEvent};
//! use gasho_plugin::view::{Context, Screen, View, ViewContext};
//!
//! #[derive(Clone, PartialEq)]
//! struct Item {
//!     title: String,
//!     running: bool,
//! }
//!
//! /// (repository, number).
//! type Key = (String, u32);
//!
//! gasho_plugin::part_static! {
//!     static ITEMS: Reads<Key, Item> = Reads::new(read_item)
//!         .stale_after(Duration::from_secs(30))
//!         .every(|_, item| item.is_some_and(|i| i.running).then_some(Duration::from_secs(15)));
//! }
//!
//! /// `fresh`: the person asked for it, or something was just written: not what gasho-daemon keeps of gh's answers.
//! async fn read_item((repo, number): Key, fresh: bool) -> Result<Item, PluginError> {
//!     // github::read(…, ReadOptions { max_age_seconds: fresh.then_some(0), ..Default::default() }).await
//!     # let _ = (repo, fresh);
//!     Ok(Item { title: format!("#{number}"), running: false })
//! }
//!
//! struct ItemView {
//!     context: Context,
//!     item: Watch<Key, Item>,
//! }
//!
//! /// None: the number is no number, and nothing is read.
//! fn key_of(context: &ViewContext) -> Option<Key> {
//!     Some((context.param("repo")?, context.param("number")?.parse().ok()?))
//! }
//!
//! impl View for ItemView {
//!     fn new(instance: String, context: Context) -> Self {
//!         let item = ITEMS.with(|r| r.watch(&instance, &context, key_of(&context.get())));
//!         Self { context, item }
//!     }
//!
//!     // Its params, or whether it is seen: always tell the watch.
//!     fn update(&self, _before: &ViewContext) {
//!         self.item.update(&self.context, key_of(&self.context.get()));
//!     }
//!
//!     fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
//!         let item = self.item.latest();
//!         t.header("Issue").actions([item.reload_button(t, "reload")]);
//!         let mut parts = Vec::new();
//!         // "読み込み中…", or why it could not be read.
//!         parts.extend(item.status(t));
//!         parts.extend(item.value.as_ref().map(|i| t.text(&i.title)));
//!         // "14:03 に読み込み".
//!         parts.extend(item.loaded_at(t));
//!         t.column(parts)
//!     }
//!
//!     async fn handle(&self, event: UiEvent, _screen: Screen) -> Result<(), PluginError> {
//!         match event.action.as_str() {
//!             "reload" => self.item.reload(),
//!             "close" => {
//!                 // github::write_noted(…).await?;
//!                 // What was written shows at once, then what GitHub says of it.
//!                 self.item.edit(|i| i.running = false);
//!                 self.item.read_again().await?;
//!             }
//!             _ => {}
//!         }
//!         Ok(())
//!     }
//! }
//! ```

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::future::{Future, poll_fn};
use std::pin::{Pin, pin};
use std::rc::Rc;
use std::task::{self, Poll, Waker};
use std::time::Duration;

use crate::error::PluginError;
use crate::time::{now, sleep};
use crate::tree::{NodeRef, TimeFormat, Tone, Tree};
use crate::view::Context;

/// What was read last of a key, as it stands now.
#[derive(Debug)]
pub struct Latest<V> {
    /// None until it could be read once.
    pub value: Option<Rc<V>>,
    /// When `value` was read, in milliseconds since 1970 ([`crate::time::now`]).
    pub at: Option<u64>,
    /// Why the last read failed, for the person: `value` is from before it. None once a read went well.
    pub error: Option<String>,
    /// It is being read, for the first time or because it was asked for. The reads of [`Reads::every`] do not show.
    pub reading: bool,
}

impl<V> Latest<V> {
    /// What to say when there is something to say: "読み込み中…" while there is nothing yet, or why it could not be read
    /// (with "再読み込みできませんでした：" before it when what was read before still shows).
    pub fn status<'t>(&self, t: &'t Tree) -> Option<NodeRef<'t>> {
        if self.value.is_none() && self.reading {
            return Some(t.text("読み込み中…").muted());
        }
        let why = self.error.as_ref()?;
        let text = match self.value {
            Some(_) => format!("再読み込みできませんでした：{why}"),
            None => why.clone(),
        };
        Some(t.text(text).tone(Tone::Danger).selectable())
    }

    /// "14:03 に読み込み", once it was read. See [`Reads::shows_time`].
    pub fn loaded_at<'t>(&self, t: &'t Tree) -> Option<NodeRef<'t>> {
        let time = t.time(self.at?, TimeFormat::TimeOfDay);
        Some(t.row([time, t.text("に読み込み").small().muted()]))
    }

    /// A button "再読み込み" (an icon), busy while it is being read: `handle` calls [`Watch::reload`] for `action`.
    pub fn reload_button<'t>(&self, t: &'t Tree, action: &str) -> NodeRef<'t> {
        t.button("", action)
            .icon("refresh-cw")
            .tooltip("再読み込み")
            .ghost()
            .when(self.reading, NodeRef::busy)
    }
}

/// How many keys that no view looks at are kept until [`Reads::keep`] says otherwise.
const KEPT: usize = 32;

/// What a list of Gasho's own shows is kept that long after the list last asked for it, however much it is: the list
/// asks for all of it again when one of it changed, and would read what was dropped again and again. An hour, because what
/// was dropped is gone from the list until it is read.
const GLANCED: Duration = Duration::from_secs(60 * 60);

/// [`Reads::every`] does not go below it.
const SHORTEST: Duration = Duration::from_secs(1);

type Reading<V> = Pin<Box<dyn Future<Output = Result<V, PluginError>>>>;

type Every<K, V> = Box<dyn Fn(&K, Option<&V>) -> Option<Duration>>;

struct Inner<K, V> {
    read: Box<dyn Fn(K, bool) -> Reading<V>>,
    stale_after: Duration,
    every: Every<K, V>,
    shows_time: bool,
    keep: usize,
    state: RefCell<State<K, V>>,
}

struct State<K, V> {
    entries: BTreeMap<K, Entry<V>>,
    watchers: BTreeMap<u64, Watcher<K>>,
    /// The numbers of watchers and waiters, and the order in which keys were last looked at.
    next: u64,
}

impl<K, V> State<K, V> {
    fn next(&mut self) -> u64 {
        self.next += 1;
        self.next
    }
}

/// A view, and the keys it looks at.
struct Watcher<K> {
    instance: String,
    keys: BTreeSet<K>,
    visible: bool,
}

/// What there is of a key. Its reads are numbered from 1.
struct Entry<V> {
    value: Option<Rc<V>>,
    /// Goes up with each other `value`.
    changes: u64,
    at: Option<u64>,
    error: Option<PluginError>,
    /// When the last read ended, well or not.
    tried_at: Option<u64>,
    /// What there is no longer holds: whether the read in its place is to be fresh.
    outdated: Option<bool>,
    begun: u64,
    /// The last read whose answer was taken.
    ended: u64,
    /// Asked for: a read after those begun, whether it is to be fresh, and whether it shows.
    wanted: Option<Wanted>,
    /// The read under way.
    current: Option<Current>,
    /// A [`Work`] has it: it reads, or waits for the time of the next read.
    working: bool,
    /// Something changed since that looked last, and how to tell it.
    told: bool,
    waker: Option<Waker>,
    /// Those that wait for a read to end ([`Reads::read_again`]).
    waiters: BTreeMap<u64, Option<Waker>>,
    /// A list of Gasho's own shows it ([`Reads::glance`]).
    glanced: bool,
    /// When it last did.
    glanced_at: Option<u64>,
    /// When a view last left it, or a list asked for it ([`State::next`]).
    used: u64,
}

#[derive(Clone, Copy, Default)]
struct Wanted {
    fresh: bool,
    shows: bool,
}

#[derive(Clone, Copy)]
struct Current {
    fresh: bool,
    shows: bool,
    /// What it reads was changed since ([`Reads::edit`]).
    dropped: bool,
}

/// What the views show of an entry: they are drawn again when it is another.
#[derive(PartialEq)]
struct Shown {
    changes: u64,
    error: Option<PluginError>,
    reading: bool,
    at: Option<u64>,
}

impl<V> Default for Entry<V> {
    fn default() -> Self {
        Self {
            value: None,
            changes: 0,
            at: None,
            error: None,
            tried_at: None,
            outdated: None,
            begun: 0,
            ended: 0,
            wanted: None,
            current: None,
            working: false,
            told: false,
            waker: None,
            waiters: BTreeMap::new(),
            glanced: false,
            glanced_at: None,
            used: 0,
        }
    }
}

impl<V> Entry<V> {
    fn is_reading(&self) -> bool {
        self.wanted.is_some_and(|w| w.shows) || self.current.is_some_and(|c| c.shows)
    }

    fn want(&mut self, fresh: bool, shows: bool) {
        let wanted = self.wanted.get_or_insert_default();
        wanted.fresh |= fresh;
        wanted.shows |= shows;
    }

    fn shown(&self, with_time: bool) -> Shown {
        Shown {
            changes: self.changes,
            error: self.error.clone(),
            reading: self.is_reading(),
            at: self.at.filter(|_| with_time),
        }
    }

    fn latest(&self) -> Latest<V> {
        Latest {
            value: self.value.clone(),
            at: self.at,
            error: self.error.as_ref().map(for_person),
            reading: self.is_reading(),
        }
    }

    /// It was read, or tried, less than `age` ago.
    fn is_newer_than(&self, age: Duration) -> bool {
        self.tried_at.is_some_and(|at| since(at) < age)
    }
}

fn since(at: u64) -> Duration {
    Duration::from_millis(now().saturating_sub(at))
}

fn for_person(error: &PluginError) -> String {
    match error {
        PluginError::User(m) => m.clone(),
        PluginError::Internal(_) => "処理に失敗しました".into(),
    }
}

/// What the views of the part read, by key: see the module. Declared with [`crate::part_static!`]; clones are the same
/// one.
pub struct Reads<K, V>(Rc<Inner<K, V>>);

impl<K, V> Clone for Reads<K, V> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<K: Ord + Clone + 'static, V: PartialEq + 'static> Reads<K, V> {
    /// `read`: reads a key. `fresh` is true when it was asked for by the person or after a write ([`Watch::reload`],
    /// [`Watch::read_again`], [`Reads::outdate`]), so that nothing kept on the way answers. An error is kept in [`Latest::error`]
    /// (one of [`PluginError::internal`] is logged, and the person sees "処理に失敗しました").
    ///
    /// It is dropped where it waits when no view looks at the key any more. Give what must not be left half-way (a
    /// write) to `handle`.
    pub fn new<F>(read: impl Fn(K, bool) -> F + 'static) -> Self
    where
        F: Future<Output = Result<V, PluginError>> + 'static,
    {
        Self(Rc::new(Inner {
            read: Box::new(move |key, fresh| Box::pin(read(key, fresh))),
            stale_after: Duration::ZERO,
            every: Box::new(|_, _| None),
            shows_time: false,
            keep: KEPT,
            state: RefCell::new(State {
                entries: BTreeMap::new(),
                watchers: BTreeMap::new(),
                next: 0,
            }),
        }))
    }

    fn set(mut self, set: impl FnOnce(&mut Inner<K, V>)) -> Self {
        set(Rc::get_mut(&mut self.0).expect("a Reads is set up where it is made, before it is used"));
        self
    }

    /// A view that comes to a key reads it when it is older than this; zero until then: always. What was read before
    /// shows meanwhile.
    pub fn stale_after(self, age: Duration) -> Self {
        self.set(|r| r.stale_after = age)
    }

    /// How long after a read a key is read again while it is seen (a second at least), from the key and what was read of
    /// it (none yet: every read failed); None: not by itself. It is asked after each read: a setting may be read in it
    /// ([`Reads::retime`]).
    pub fn every(self, every: impl Fn(&K, Option<&V>) -> Option<Duration> + 'static) -> Self {
        self.set(|r| r.every = Box::new(every))
    }

    /// The views show when it was read ([`Latest::loaded_at`]): they are drawn again after each read, also when it gave
    /// the same.
    pub fn shows_time(self) -> Self {
        self.set(|r| r.shows_time = true)
    }

    /// How many keys that no view looks at any more are kept, so that a view that comes back to one shows it at once: 32
    /// until then, those looked at last, [`Reads::glance`] too. More only while lists of Gasho's own show more: what they
    /// asked for in the last hour stays. The memory of a component has a limit: fewer when one is large.
    pub fn keep(self, keys: usize) -> Self {
        self.set(|r| r.keep = keys)
    }

    /// The view `instance` looks at `key` from now on, until the [`Watch`] is dropped (with the view). None: at nothing.
    /// It may be called in [`crate::view::View::new`].
    pub fn watch(&self, instance: &str, context: &Context, key: impl Into<Option<K>>) -> Watch<K, V> {
        let key: Option<K> = key.into();
        Watch(self.watch_all(instance, context, key))
    }

    /// As [`Reads::watch`], for a view of several keys (a tile with a line for each repository).
    pub fn watch_all(&self, instance: &str, context: &Context, keys: impl IntoIterator<Item = K>) -> WatchAll<K, V> {
        let id = {
            let mut s = self.0.state.borrow_mut();
            let id = s.next();
            let watcher = Watcher {
                instance: instance.to_owned(),
                keys: BTreeSet::new(),
                visible: false,
            };
            s.watchers.insert(id, watcher);
            id
        };
        let watch = WatchAll {
            reads: self.clone(),
            id,
        };
        watch.update(context, keys);
        watch
    }

    /// For the lists of Gasho's own (`contributions`), which have no view: what there is of `key`, read when it is not
    /// there or too old. [`crate::refresh`] is called when it changed, and once it grew older than [`Reads::every`]:
    /// the apps that show the list then ask for it again, and so for this. When none does, it is read no more.
    pub fn glance(&self, key: &K) -> Latest<V> {
        let value = self.latest(key).value;
        let age = (self.0.every)(key, value.as_deref()).unwrap_or(self.0.stale_after);
        let used = self.0.state.borrow_mut().next();
        self.change(key, None, |e| {
            e.glanced = true;
            e.glanced_at = Some(now());
            e.used = used;
            // Outdated since the read that goes on began: it may give what was there before, and one more comes after it.
            // Nothing else would ask for that, as the same again is no change to tell the lists of.
            if e.outdated.is_some() || !e.is_newer_than(age) && e.current.is_none() {
                e.want(false, true);
            }
        });
        self.latest(key)
    }

    /// What there is of `key`, without reading it.
    pub fn latest(&self, key: &K) -> Latest<V> {
        let s = self.0.state.borrow();
        match s.entries.get(key) {
            Some(e) => e.latest(),
            None => Entry::default().latest(),
        }
    }

    /// Reads `key` again, whoever looks at it, and gives what it gave: see [`Watch::read_again`].
    pub async fn read_again(&self, key: &K) -> Result<Rc<V>, PluginError> {
        let id = self.0.state.borrow_mut().next();
        let waits = Waits { reads: self, key, id };
        let number = self.change(key, None, |e| {
            e.want(true, true);
            e.waiters.insert(id, None);
            e.begun + 1
        });
        poll_fn(|cx| waits.poll(number, cx)).await
    }

    /// Reads `key` again, and does not wait for it: see [`Watch::reload`]. Of a view of several keys, one of them. When no
    /// view looks at it, it is read (`fresh`) once one comes to it.
    pub fn reload(&self, key: &K) {
        if self.is_looked_at(key) {
            self.change(key, None, |e| e.want(true, true));
        } else {
            self.outdate(|k| k == key);
        }
    }

    /// Changes what there is of `key`: see [`Watch::edit`].
    pub fn edit(&self, key: &K, change: impl FnOnce(&mut V))
    where
        V: Clone,
    {
        let Some(old) = self.latest(key).value else {
            return;
        };
        let mut new = V::clone(&old);
        change(&mut new);
        self.change(key, None, |e| {
            if new != *old {
                e.value = Some(Rc::new(new));
                e.changes += 1;
            }
            // What it gives may be from before the write.
            if let Some(current) = &mut e.current {
                current.dropped = true;
                let shows = current.shows;
                e.want(true, shows);
            }
        });
    }

    /// What was read of these keys no longer holds (an issue of the list was closed, or `changed` told that a working
    /// server is there again): those that are seen are read now, and the others when they are, `fresh` all of them. One
    /// that only a list of Gasho's own shows ([`Reads::glance`]) is read when the list next asks for it: call
    /// [`crate::refresh`] too for it to be read at once.
    pub fn outdate(&self, which: impl Fn(&K) -> bool) {
        for key in self.keys().iter().filter(|k| which(k)) {
            self.change(key, None, |e| e.outdated = Some(true));
        }
    }

    /// Asks [`Reads::every`] again for each key: a setting it goes by changed.
    pub fn retime(&self) {
        for key in self.keys() {
            self.change(&key, None, |_| {});
        }
    }

    fn keys(&self) -> Vec<K> {
        self.0.state.borrow().entries.keys().cloned().collect()
    }

    /// Someone comes to it: it is read unless what there is will do.
    fn come(&self, e: &mut Entry<V>) {
        let will_do =
            e.value.is_some() && e.error.is_none() && e.outdated.is_none() && e.is_newer_than(self.0.stale_after);
        if !will_do && e.current.is_none() {
            e.want(false, true);
        }
    }

    /// Changes the entry of `key`, asks for what shows it to be drawn again when that changed (but not the watcher
    /// `but`, which is drawn anyway), and sees to it that what is to be read is.
    fn change<R>(&self, key: &K, but: Option<u64>, change: impl FnOnce(&mut Entry<V>) -> R) -> R {
        let (out, draw, refresh) = {
            let s = &mut *self.0.state.borrow_mut();
            let e = s.entries.entry(key.clone()).or_default();
            let before = e.shown(self.0.shows_time);
            let out = change(e);
            let after = e.shown(self.0.shows_time);
            let refresh = e.glanced && (before.changes, &before.error) != (after.changes, &after.error);
            let looks = |(id, w): &(&u64, &Watcher<K>)| Some(**id) != but && w.keys.contains(key);
            let draw: Vec<String> = match before == after {
                true => Vec::new(),
                false => s
                    .watchers
                    .iter()
                    .filter(looks)
                    .map(|(_, w)| w.instance.clone())
                    .collect(),
            };
            (out, draw, refresh)
        };
        draw.iter().for_each(|i| crate::invalidate(i));
        if refresh {
            crate::refresh();
        }
        self.see_to(key);
        out
    }

    /// Tells the work on `key` that something changed, or starts one when there is something to do.
    fn see_to(&self, key: &K) {
        let waker = {
            let mut s = self.0.state.borrow_mut();
            let Some(e) = s.entries.get_mut(key) else {
                return;
            };
            e.told = true;
            match e.working {
                true => Some(e.waker.take()),
                false => None,
            }
        };
        match waker {
            Some(waker) => waker.into_iter().for_each(Waker::wake),
            None if matches!(self.step(key), Step::End) => self.forget(),
            None => {
                if let Some(e) = self.0.state.borrow_mut().entries.get_mut(key) {
                    e.working = true;
                }
                let work = Work {
                    reads: self.clone(),
                    key: key.clone(),
                };
                crate::spawn(work.run());
            }
        }
    }

    /// Drops what is kept of the keys looked at longest ago.
    fn forget(&self) {
        let dropped: Vec<Entry<V>> = {
            let s = &mut *self.0.state.borrow_mut();
            let watched: BTreeSet<&K> = s.watchers.values().flat_map(|w| &w.keys).collect();
            let idle = |(k, e): &(&K, &Entry<V>)| {
                !watched.contains(k) && !e.working && e.waiters.is_empty() && e.wanted.is_none()
            };
            let mut idle: Vec<(u64, K)> = s
                .entries
                .iter()
                .filter(idle)
                .map(|(k, e)| (e.used, k.clone()))
                .collect();
            let more = idle.len().saturating_sub(self.0.keep);
            if more == 0 {
                return;
            }
            idle.sort_unstable();
            let shows = |e: &Entry<V>| e.glanced_at.is_some_and(|at| since(at) < GLANCED);
            idle.truncate(more);
            idle.retain(|(_, k)| !s.entries.get(k).is_some_and(shows));
            idle.iter().filter_map(|(_, k)| s.entries.remove(k)).collect()
        };
        // Not borrowed while they are dropped: a value may hold a watch.
        drop(dropped);
    }

    fn is_looked_at(&self, key: &K) -> bool {
        let s = self.0.state.borrow();
        let by_one = |e: &Entry<V>| e.glanced || !e.waiters.is_empty();
        s.watchers.values().any(|w| w.keys.contains(key)) || s.entries.get(key).is_some_and(by_one)
    }

    /// What there is to do for `key` now.
    fn step(&self, key: &K) -> Step {
        let (value, tried_at, outdated, wanted, glanced) = {
            let mut s = self.0.state.borrow_mut();
            let Some(e) = s.entries.get_mut(key) else {
                return Step::End;
            };
            e.told = false;
            (
                e.value.clone(),
                e.tried_at,
                e.outdated.is_some(),
                e.wanted.is_some(),
                e.glanced,
            )
        };
        let seen = {
            let s = self.0.state.borrow();
            s.watchers.values().any(|w| w.visible && w.keys.contains(key))
        };
        if wanted && self.is_looked_at(key) || seen && outdated {
            return Step::Read;
        }
        if !seen && !glanced {
            return Step::End;
        }
        // Not borrowed: it is the plugin's.
        let every = (self.0.every)(key, value.as_deref()).map(|d| d.max(SHORTEST));
        let left = every.zip(tried_at).map(|(every, at)| every.saturating_sub(since(at)));
        match left {
            None => Step::End,
            Some(Duration::ZERO) if seen => Step::Read,
            Some(Duration::ZERO) => Step::Refresh,
            Some(left) => Step::Wait(left),
        }
    }
}

enum Step {
    Read,
    Wait(Duration),
    /// A list of Gasho's own shows what grew old: it is asked for again, and no more until someone does.
    Refresh,
    /// Until something changes.
    End,
}

/// The work on a key: at most one for each, so that it is read once at a time.
struct Work<K: Ord + Clone + 'static, V: PartialEq + 'static> {
    reads: Reads<K, V>,
    key: K,
}

impl<K: Ord + Clone + 'static, V: PartialEq + 'static> Work<K, V> {
    async fn run(self) {
        loop {
            match self.reads.step(&self.key) {
                Step::Read => self.read().await,
                Step::Wait(time) => self.wait(time).await,
                Step::Refresh => {
                    self.with(|e| e.glanced = false);
                    crate::refresh();
                }
                Step::End => return,
            }
        }
    }

    fn with<R>(&self, f: impl FnOnce(&mut Entry<V>) -> R) -> R {
        let mut s = self.reads.0.state.borrow_mut();
        f(s.entries.get_mut(&self.key).expect("a key that is worked on is kept"))
    }

    /// Waits for `time`, or until something changes.
    async fn wait(&self, time: Duration) {
        let mut time = pin!(sleep(time));
        poll_fn(|cx| {
            let told = self.with(|e| {
                e.waker = Some(cx.waker().clone());
                e.told
            });
            if told { Poll::Ready(()) } else { time.as_mut().poll(cx) }
        })
        .await;
    }

    async fn read(&self) {
        let (number, fresh) = self.reads.change(&self.key, None, |e| {
            let wanted = e.wanted.take().unwrap_or_default();
            // Taken also when it is fresh anyway: this read is in the place of what no longer holds.
            let outdated = e.outdated.take();
            let fresh = wanted.fresh || outdated == Some(true);
            e.begun += 1;
            e.current = Some(Current {
                fresh,
                shows: wanted.shows,
                dropped: false,
            });
            (e.begun, fresh)
        });
        let mut reading = (self.reads.0.read)(self.key.clone(), fresh);
        let out = poll_fn(|cx| {
            self.with(|e| e.waker = Some(cx.waker().clone()));
            if !self.reads.is_looked_at(&self.key) {
                return Poll::Ready(None);
            }
            reading.as_mut().poll(cx).map(Some)
        })
        .await;
        drop(reading);
        // Left: see Drop.
        let Some(out) = out else { return };
        let new_failure = self.reads.change(&self.key, None, |e| {
            e.tried_at = Some(now());
            let current = e.current.take();
            if current.is_some_and(|c| c.dropped) {
                return None;
            }
            e.ended = number;
            match out {
                Ok(value) => {
                    e.at = e.tried_at;
                    e.error = None;
                    if e.value.as_deref() != Some(&value) {
                        e.value = Some(Rc::new(value));
                        e.changes += 1;
                    }
                    None
                }
                Err(error) => {
                    let is_new = e.error.as_ref() != Some(&error);
                    e.error = Some(error.clone());
                    is_new.then_some(error)
                }
            }
        });
        if let Some(PluginError::Internal(why)) = new_failure {
            crate::log_error(&why);
        }
        self.wake_waiters();
    }

    fn wake_waiters(&self) {
        let wakers: Vec<Waker> = self.with(|e| e.waiters.values_mut().filter_map(Option::take).collect());
        wakers.into_iter().for_each(Waker::wake);
    }
}

/// It came to its end, no one looks at what it reads any more, or the part is stopped.
impl<K: Ord + Clone + 'static, V: PartialEq + 'static> Drop for Work<K, V> {
    fn drop(&mut self) {
        self.with(|e| {
            e.working = false;
            e.waker = None;
            // What was asked for is read when a view comes to it, as fresh as it was to be.
            let left = [e.current.take().map(|c| c.fresh), e.wanted.take().map(|w| w.fresh)];
            e.outdated = left.into_iter().chain([e.outdated]).flatten().reduce(|a, b| a || b);
        });
        self.wake_waiters();
        self.reads.forget();
    }
}

/// One that waits for a read ([`Reads::read_again`]), until it is dropped.
struct Waits<'a, K: Ord + Clone + 'static, V: PartialEq + 'static> {
    reads: &'a Reads<K, V>,
    key: &'a K,
    id: u64,
}

impl<K: Ord + Clone + 'static, V: PartialEq + 'static> Waits<'_, K, V> {
    /// What the read `number`, or one after it, gave.
    fn poll(&self, number: u64, cx: &task::Context<'_>) -> Poll<Result<Rc<V>, PluginError>> {
        let mut s = self.reads.0.state.borrow_mut();
        let e = s.entries.get_mut(self.key).expect("a key that is waited for is kept");
        if e.ended >= number {
            return Poll::Ready(match (&e.error, &e.value) {
                (None, Some(value)) => Ok(value.clone()),
                (Some(error), _) => Err(error.clone()),
                (None, None) => unreachable!("a read gives a value or an error"),
            });
        }
        if !e.working {
            return Poll::Ready(Err(PluginError::internal("the part was stopped while it was read")));
        }
        e.waiters.insert(self.id, Some(cx.waker().clone()));
        Poll::Pending
    }
}

impl<K: Ord + Clone + 'static, V: PartialEq + 'static> Drop for Waits<'_, K, V> {
    fn drop(&mut self) {
        if let Some(e) = self.reads.0.state.borrow_mut().entries.get_mut(self.key) {
            e.waiters.remove(&self.id);
        }
        self.reads.see_to(self.key);
    }
}

/// A view that looks at a key ([`Reads::watch`]), until it is dropped.
pub struct Watch<K: Ord + Clone + 'static, V: PartialEq + 'static>(WatchAll<K, V>);

impl<K: Ord + Clone + 'static, V: PartialEq + 'static> Watch<K, V> {
    /// For [`crate::view::View::update`], always: the view may look at another key now, and may be seen or not. With the
    /// same key and the same context it does nothing, so that [`crate::view::View::render`] may call it too, for a key
    /// that comes from what another watch read.
    pub fn update(&self, context: &Context, key: impl Into<Option<K>>) {
        self.0.update(context, key.into());
    }

    fn key(&self) -> Option<K> {
        self.0.keys().into_iter().next()
    }

    /// What there is of the key now: nothing, and not being read, when the view looks at none.
    pub fn latest(&self) -> Latest<V> {
        match self.key() {
            Some(key) => self.0.latest(&key),
            None => Entry::default().latest(),
        }
    }

    /// Reads it again (`fresh`), and does not wait for it: the view is drawn when it begins and when it is read. For the
    /// button that reads again; why it failed is in [`Latest::error`].
    pub fn reload(&self) {
        self.0.reload();
    }

    /// Reads it again (`fresh`), and waits for it: a read that began before this one was asked for is not the answer.
    /// After a write, in `handle`. It fails with why it could not be read, which [`Latest::error`] has too.
    pub async fn read_again(&self) -> Result<(), PluginError> {
        match self.key() {
            Some(key) => self.0.reads.read_again(&key).await.map(drop),
            None => Ok(()),
        }
    }

    /// Changes what there is of it, and draws the views that look at it: what a write gave, before GitHub is read again.
    /// A read under way is not taken, but done again. Nothing when there is nothing yet.
    pub fn edit(&self, change: impl FnOnce(&mut V))
    where
        V: Clone,
    {
        if let Some(key) = self.key() {
            self.0.reads.edit(&key, change);
        }
    }
}

/// A view that looks at several keys ([`Reads::watch_all`]), until it is dropped.
pub struct WatchAll<K: Ord + Clone + 'static, V: PartialEq + 'static> {
    reads: Reads<K, V>,
    id: u64,
}

impl<K: Ord + Clone + 'static, V: PartialEq + 'static> WatchAll<K, V> {
    /// As [`Watch::update`]. Those that stay are not read again.
    pub fn update(&self, context: &Context, keys: impl IntoIterator<Item = K>) {
        self.look_at(keys.into_iter().collect(), context.get().app.visible);
    }

    fn look_at(&self, keys: BTreeSet<K>, visible: bool) {
        let (new, others) = {
            let s = &mut *self.reads.0.state.borrow_mut();
            let used = s.next();
            let w = s
                .watchers
                .get_mut(&self.id)
                .expect("a watcher is there until it is dropped");
            let new: Vec<K> = keys.difference(&w.keys).cloned().collect();
            let left: Vec<K> = w.keys.difference(&keys).cloned().collect();
            let stay: Vec<K> = match w.visible == visible {
                true => Vec::new(),
                false => keys.intersection(&w.keys).cloned().collect(),
            };
            for key in &left {
                if let Some(e) = s.entries.get_mut(key) {
                    e.used = used;
                }
            }
            w.keys = keys;
            w.visible = visible;
            (new, [left, stay].concat())
        };
        for key in &new {
            self.reads.change(key, Some(self.id), |e| self.reads.come(e));
        }
        others.iter().for_each(|key| self.reads.see_to(key));
    }

    fn keys(&self) -> BTreeSet<K> {
        let s = self.reads.0.state.borrow();
        s.watchers.get(&self.id).map(|w| w.keys.clone()).unwrap_or_default()
    }

    pub fn latest(&self, key: &K) -> Latest<V> {
        self.reads.latest(key)
    }

    /// Reads them all again: see [`Watch::reload`].
    pub fn reload(&self) {
        self.keys().iter().for_each(|key| self.reads.reload(key));
    }
}

impl<K: Ord + Clone + 'static, V: PartialEq + 'static> Drop for WatchAll<K, V> {
    fn drop(&mut self) {
        self.look_at(BTreeSet::new(), false);
        self.reads.0.state.borrow_mut().watchers.remove(&self.id);
    }
}
