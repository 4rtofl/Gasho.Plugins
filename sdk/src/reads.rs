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
//!
//! The daemon part and the hub part use it alike.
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
#![allow(unused_variables, dead_code)]

use std::cell::RefCell;
use std::future::Future;
use std::marker::PhantomData;
use std::rc::Rc;
use std::time::Duration;

use crate::error::PluginError;
use crate::tree::{NodeRef, Tree};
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
        todo!()
    }

    /// "14:03 に読み込み", once it was read.
    pub fn loaded_at<'t>(&self, t: &'t Tree) -> Option<NodeRef<'t>> {
        todo!()
    }

    /// A button "再読み込み" (an icon), busy while it is being read: `handle` calls [`Watch::reload`] for `action`.
    pub fn reload_button<'t>(&self, t: &'t Tree, action: &str) -> NodeRef<'t> {
        todo!()
    }
}

/// What the views of the part read, by key: see the module. Declared with [`crate::part_static!`]; clones are the same
/// one.
pub struct Reads<K, V>(PhantomData<RefCell<(K, V)>>);

impl<K, V> Clone for Reads<K, V> {
    fn clone(&self) -> Self {
        Self(PhantomData)
    }
}

impl<K: Ord + Clone + 'static, V: PartialEq + 'static> Reads<K, V> {
    /// `read`: reads a key. `fresh` is true when it was asked for by the person or after a write ([`Watch::reload`],
    /// [`Watch::read_again`]), so that nothing kept on the way answers. An error is kept in [`Latest::error`]
    /// (one of [`PluginError::internal`] is logged, and the person sees "処理に失敗しました").
    pub fn new<F>(read: impl Fn(K, bool) -> F + 'static) -> Self
    where
        F: Future<Output = Result<V, PluginError>> + 'static,
    {
        todo!()
    }

    /// A view that comes to a key reads it when it is older than this; zero until then: always. What was read before
    /// shows meanwhile.
    pub fn stale_after(self, age: Duration) -> Self {
        todo!()
    }

    /// How long after a read a key is read again while it is seen, from the key and what was read of it (none yet: every
    /// read failed); None: not by itself. It is asked after each read: a setting may be read in it ([`Reads::retime`]).
    pub fn every(self, every: impl Fn(&K, Option<&V>) -> Option<Duration> + 'static) -> Self {
        todo!()
    }

    /// The views show when it was read ([`Latest::loaded_at`]): they are drawn again after each read, also when it gave
    /// the same.
    pub fn shows_time(self) -> Self {
        todo!()
    }

    /// The view `instance` looks at `key` from now on, until the [`Watch`] is dropped (with the view). None: at nothing.
    /// It may be called in [`crate::view::View::new`].
    pub fn watch(&self, instance: &str, context: &Context, key: impl Into<Option<K>>) -> Watch<K, V> {
        todo!()
    }

    /// As [`Reads::watch`], for a view of several keys (a tile with a line for each repository).
    pub fn watch_all(&self, instance: &str, context: &Context, keys: impl IntoIterator<Item = K>) -> WatchAll<K, V> {
        todo!()
    }

    /// For the lists of Gasho's own (`contributions`), which have no view: what there is of `key`, read when it is not
    /// there or too old. [`crate::refresh`] is called when it changed, and once it grew older than [`Reads::every`]:
    /// the apps that show the list then ask for it again, and so for this. When none does, it is read no more.
    pub fn glance(&self, key: &K) -> Latest<V> {
        todo!()
    }

    /// What there is of `key`, without reading it.
    pub fn latest(&self, key: &K) -> Latest<V> {
        todo!()
    }

    /// Reads `key` again, whoever looks at it, and gives what it gave: see [`Watch::read_again`].
    pub async fn read_again(&self, key: &K) -> Result<Rc<V>, PluginError> {
        todo!()
    }

    /// Reads `key` again, whoever looks at it, and does not wait for it: see [`Watch::reload`]. Of a view of several keys,
    /// one of them.
    pub fn reload(&self, key: &K) {
        todo!()
    }

    /// Changes what there is of `key`: see [`Watch::edit`].
    pub fn edit(&self, key: &K, change: impl FnOnce(&mut V))
    where
        V: Clone,
    {
        todo!()
    }

    /// What was read of these keys no longer holds (`changed` told that a working server is there again, say): those
    /// looked at are read now, and the others when a view comes to them.
    pub fn outdate(&self, which: impl Fn(&K) -> bool) {
        todo!()
    }

    /// Asks [`Reads::every`] again for each key: a setting it goes by changed.
    pub fn retime(&self) {
        todo!()
    }
}

/// A view that looks at a key ([`Reads::watch`]), until it is dropped.
pub struct Watch<K, V>(Reads<K, V>);

impl<K: Ord + Clone + 'static, V: PartialEq + 'static> Watch<K, V> {
    /// For [`crate::view::View::update`], always: the view may look at another key now, and may be seen or not.
    pub fn update(&self, context: &Context, key: impl Into<Option<K>>) {
        todo!()
    }

    /// What there is of the key now: nothing, and not being read, when the view looks at none.
    pub fn latest(&self) -> Latest<V> {
        todo!()
    }

    /// Reads it again (`fresh`), and does not wait for it: the view is drawn when it begins and when it is read. For the
    /// button that reads again; why it failed is in [`Latest::error`].
    pub fn reload(&self) {
        todo!()
    }

    /// Reads it again (`fresh`), and waits for it: a read that began before this one was asked for is not the answer.
    /// After a write, in `handle`. It fails with why it could not be read, which [`Latest::error`] has too.
    pub async fn read_again(&self) -> Result<(), PluginError> {
        todo!()
    }

    /// Changes what there is of it, and draws the views that look at it: what a write gave, before GitHub is read again.
    /// A read under way is not taken, but done again. Nothing when there is nothing yet.
    pub fn edit(&self, change: impl FnOnce(&mut V))
    where
        V: Clone,
    {
        todo!()
    }
}

/// A view that looks at several keys ([`Reads::watch_all`]), until it is dropped.
pub struct WatchAll<K, V>(Reads<K, V>);

impl<K: Ord + Clone + 'static, V: PartialEq + 'static> WatchAll<K, V> {
    /// As [`Watch::update`]. Those that stay are not read again.
    pub fn update(&self, context: &Context, keys: impl IntoIterator<Item = K>) {
        todo!()
    }

    pub fn latest(&self, key: &K) -> Latest<V> {
        todo!()
    }

    /// Reads them all again: see [`Watch::reload`].
    pub fn reload(&self) {
        todo!()
    }
}
