// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the views of a part read, kept once for all of them (gasho_plugin::reads): when it is read, which views are drawn
// again, what a failure leaves, and what goes on after the last view closed. Each read here takes a second.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::reads::{Latest, Reads, Watch, WatchAll};
use gasho_plugin::testing::{FakeHost, FakeView};
use gasho_plugin::time::{now, sleep};
use gasho_plugin::tree::{NodeRef, Tree, UiEvent, WitTree, action, to_json};
use gasho_plugin::view::{Context, Screen, View, ViewContext};

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);

gasho_plugin::part_static! {
    static ITEMS: Reads<u32, String> = Reads::new(read).stale_after(30 * SECOND).every(|_, _| every());
    /// As ITEMS, for views that show when it was read.
    static TIMED: Reads<u32, String> = Reads::new(read).every(|_, _| every()).shows_time();
    /// Never by itself, and always when a view comes to it.
    static PLAIN: Reads<u32, String> = Reads::new(read);
    /// The reads begun: the key, and whether it was to be fresh.
    static BEGUN: RefCell<Vec<(u32, bool)>> = RefCell::default();
    static ENDED: Cell<u32> = Cell::new(0);
    /// What a key gives, "v<key>" until then; an Err fails.
    static GIVES: RefCell<BTreeMap<u32, Result<String, PluginError>>> = RefCell::default();
    static EVERY: Cell<Option<Duration>> = Cell::new(Some(Duration::from_secs(60)));
}

fn every() -> Option<Duration> {
    EVERY.with(Cell::get)
}

async fn read(key: u32, fresh: bool) -> Result<String, PluginError> {
    BEGUN.with(|b| b.borrow_mut().push((key, fresh)));
    // What it reads is as it was when it began.
    let gives = GIVES.with(|g| g.borrow().get(&key).cloned());
    sleep(SECOND).await;
    ENDED.with(|e| e.set(e.get() + 1));
    gives.unwrap_or_else(|| Ok(format!("v{key}")))
}

fn gives(key: u32, value: &str) {
    GIVES.with(|g| g.borrow_mut().insert(key, Ok(value.into())));
}

fn fails(key: u32, error: PluginError) {
    GIVES.with(|g| g.borrow_mut().insert(key, Err(error)));
}

/// The reads begun since the last time.
fn begun() -> Vec<(u32, bool)> {
    BEGUN.with(|b| std::mem::take(&mut *b.borrow_mut()))
}

fn key_of(context: &ViewContext) -> Option<u32> {
    context.param("key")?.parse().ok()
}

/// A view of one key, its param "key", in the Reads its param "of" names.
struct Item {
    context: Context,
    item: Watch<u32, String>,
}

impl View for Item {
    fn new(instance: String, context: Context) -> Self {
        let c = context.get();
        let watch = |r: &Reads<u32, String>| r.watch(&instance, &context, key_of(&c));
        let item = match c.param("of").as_deref() {
            Some("timed") => TIMED.with(watch),
            Some("plain") => PLAIN.with(watch),
            _ => ITEMS.with(watch),
        };
        Self { context, item }
    }

    fn update(&self, _before: &ViewContext) {
        self.item.update(&self.context, key_of(&self.context.get()));
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let item = self.item.latest();
        let mut parts = vec![item.reload_button(t, "reload")];
        parts.extend(item.status(t));
        parts.extend(item.value.as_ref().map(|v| t.text(v.as_str())));
        parts.extend(item.loaded_at(t));
        t.column(parts)
    }

    async fn handle(&self, event: UiEvent, _screen: Screen) -> Result<(), PluginError> {
        match event.action.as_str() {
            "reload" => self.item.reload(),
            "edit" => self.item.edit(|v| v.push('!')),
            "read-again" => self.item.read_again().await?,
            _ => {}
        }
        Ok(())
    }
}

fn context(params: &[(&str, &str)]) -> ViewContext {
    ViewContext {
        params: params.iter().map(|(n, v)| ((*n).into(), (*v).into())).collect(),
        ..Default::default()
    }
}

fn open(host: &FakeHost, key: &str) -> FakeView<Item> {
    host.view(context(&[("key", key)]))
}

fn shown(view: &FakeView<Item>) -> Latest<String> {
    view.view().item.latest()
}

fn value(view: &FakeView<Item>) -> Option<String> {
    shown(view).value.map(|v| v.to_string())
}

/// The views asked to be drawn again since the last time.
struct Drawn(usize);

impl Drawn {
    fn since(&mut self, host: &FakeHost) -> Vec<String> {
        let all = host.invalidated();
        let new = all[self.0..].to_vec();
        self.0 = all.len();
        new
    }
}

fn see(view: &FakeView<Item>, visible: bool) {
    view.change(|c| c.app.visible = visible);
}

#[test]
fn two_views_of_the_same_read_it_once_and_are_both_drawn_again_and_a_view_of_another_is_not() {
    let host = FakeHost::new();
    let (one, two) = (open(&host, "1"), open(&host, "1"));
    host.advance(SECOND / 2);
    // Opened while it is being read.
    let late = open(&host, "1");
    assert_eq!(begun(), [(1, false)]);
    assert!(shown(&one).reading && value(&one).is_none());
    host.advance(SECOND);
    assert_eq!(begun(), []);
    for view in [&one, &two, &late] {
        assert_eq!(value(view).as_deref(), Some("v1"));
        assert!(!shown(view).reading);
        assert!(host.invalidated().iter().any(|i| i == view.instance()));
    }

    let mut drawn = Drawn(host.invalidated().len());
    let other = open(&host, "2");
    host.advance(2 * SECOND);
    assert_eq!(value(&other).as_deref(), Some("v2"));
    let of_other = drawn.since(&host);
    assert!(
        !of_other.is_empty() && of_other.iter().all(|i| i == other.instance()),
        "{of_other:?}"
    );
    // Not older than 30 seconds: not read again for a view that comes to it.
    begun();
    let again = open(&host, "1");
    host.advance(SECOND);
    assert_eq!((begun(), value(&again).as_deref()), (vec![], Some("v1")));
}

#[test]
fn a_read_that_fails_leaves_what_was_there_with_why_and_when_that_was_read() {
    let host = FakeHost::new();
    let view = open(&host, "1");
    host.advance(SECOND);
    let at = now();
    assert_eq!(shown(&view).at, Some(at));

    fails(1, PluginError::user("GitHub に届きません。"));
    host.advance(MINUTE + SECOND);
    assert_eq!(begun().len(), 2);
    let kept = shown(&view);
    assert_eq!(kept.value.as_deref().map(String::as_str), Some("v1"));
    assert_eq!(
        (kept.at, kept.error.as_deref()),
        (Some(at), Some("GitHub に届きません。"))
    );

    // It goes on trying, and the reason goes once a read went well.
    gives(1, "new");
    host.advance(MINUTE + SECOND);
    let read = shown(&view);
    assert_eq!((value(&view).as_deref(), read.error), (Some("new"), None));
    assert!(read.at > Some(at));

    // What is not for the person is in the log.
    fails(1, PluginError::internal("a field is missing"));
    view.handle(action("reload")).unwrap();
    host.advance(SECOND);
    assert_eq!(shown(&view).error.as_deref(), Some("処理に失敗しました"));
    assert!(host.logs().iter().any(|(_, m)| m.contains("a field is missing")));

    // A view that comes to what failed reads it again, however new it is.
    begun();
    let _other = open(&host, "1");
    host.run_tasks();
    assert_eq!(begun(), [(1, false)]);
}

#[test]
fn it_is_read_again_and_again_only_while_it_is_seen_and_at_once_when_it_is_seen_again_and_too_old() {
    let host = FakeHost::new();
    let (one, two) = (open(&host, "1"), open(&host, "1"));
    host.advance(SECOND);
    begun();
    host.advance(10 * MINUTE);
    let reads = begun();
    assert!(
        (9..=10).contains(&reads.len()) && reads.iter().all(|r| *r == (1, false)),
        "{reads:?}"
    );

    // One of them is enough.
    see(&one, false);
    host.advance(2 * MINUTE);
    assert!(!begun().is_empty());
    see(&two, false);
    host.advance(2 * SECOND);
    begun();
    host.advance(60 * MINUTE);
    assert_eq!(begun(), []);
    assert_eq!(host.pending_tasks(), 0);

    see(&one, true);
    host.advance(Duration::ZERO);
    assert_eq!(begun(), [(1, false)]);
    host.advance(SECOND);
    // Seen again before it is due: it waits for that.
    see(&one, false);
    host.advance(20 * SECOND);
    see(&one, true);
    host.advance(30 * SECOND);
    assert_eq!(begun(), []);
    host.advance(10 * SECOND);
    assert_eq!(begun(), [(1, false)]);
}

#[test]
fn nothing_goes_on_once_the_last_view_closed_or_the_part_is_stopped() {
    let host = FakeHost::new();
    let (one, two) = (open(&host, "1"), open(&host, "1"));
    host.advance(2 * SECOND);
    drop(one);
    host.run_tasks();
    assert_eq!(host.pending_tasks(), 1);
    drop(two);
    host.run_tasks();
    assert_eq!(host.pending_tasks(), 0);
    begun();
    host.advance(10 * MINUTE);
    assert_eq!(begun(), []);

    // While it is being read: that read is left.
    let view = open(&host, "2");
    host.advance(SECOND / 2);
    let ended = ENDED.with(Cell::get);
    drop(view);
    host.run_tasks();
    assert_eq!(host.pending_tasks(), 0);
    host.advance(MINUTE);
    assert_eq!(ENDED.with(Cell::get), ended);
    // And the next view reads it.
    begun();
    let view = open(&host, "2");
    host.advance(SECOND);
    assert_eq!((begun(), value(&view).as_deref()), (vec![(2, false)], Some("v2")));

    // One that was asked for is still to be fresh.
    view.handle(action("reload")).unwrap();
    host.advance(SECOND / 2);
    drop(view);
    host.run_tasks();
    begun();
    let _view = open(&host, "2");
    host.advance(SECOND);
    assert_eq!(begun(), [(2, true)]);

    // Closed and opened again at once (the person goes from one screen to another): the read goes on.
    let view = open(&host, "3");
    host.advance(SECOND / 2);
    begun();
    drop(view);
    let view = open(&host, "3");
    host.advance(SECOND / 2);
    assert_eq!((begun(), value(&view).as_deref()), (vec![], Some("v3")));

    let _reading = open(&host, "4");
    host.advance(SECOND / 2);
    assert!(host.pending_tasks() >= 3);
    host.stop();
    assert_eq!(host.pending_tasks(), 0);
    view.handle(action("reload")).unwrap();
    host.advance(MINUTE);
    assert_eq!(host.pending_tasks(), 0);
}

#[test]
fn asked_for_while_it_is_being_read_it_is_read_once_more_after_that_and_who_waits_gets_that() {
    let host = FakeHost::new();
    let view = open(&host, "1");
    host.advance(SECOND / 2);
    // Written after the read began, which gives what was there before.
    gives(1, "written");
    let waits = view.start(action("read-again"));
    let also = view.start(action("read-again"));
    view.handle(action("reload")).unwrap();
    assert_eq!(begun(), [(1, false)]);
    host.advance(SECOND / 2);
    assert!(!waits.is_done() && shown(&view).reading);
    assert_eq!(value(&view).as_deref(), Some("v1"));
    host.advance(SECOND);
    assert_eq!(begun(), [(1, true)]);
    assert_eq!((waits.take(), also.take()), (Some(Ok(())), Some(Ok(()))));
    assert_eq!(value(&view).as_deref(), Some("written"));

    fails(1, PluginError::user("読めませんでした。"));
    let waits = view.start(action("read-again"));
    host.advance(SECOND);
    assert_eq!(waits.take(), Some(Err(PluginError::user("読めませんでした。"))));

    // The view closed while its handle waits: the read goes on for it, and nothing after it.
    gives(1, "last");
    let waits = view.start(action("read-again"));
    drop(view);
    host.advance(SECOND);
    assert_eq!(waits.take(), Some(Ok(())));
    assert_eq!(host.pending_tasks(), 0);
}

#[test]
fn a_change_shows_at_once_and_a_read_that_began_before_it_does_not_take_it_back() {
    let host = FakeHost::new();
    let (one, two) = (open(&host, "1"), open(&host, "1"));
    // There is nothing to change yet.
    one.handle(action("edit")).unwrap();
    host.advance(SECOND);
    assert_eq!(value(&one).as_deref(), Some("v1"));

    let mut drawn = Drawn(host.invalidated().len());
    one.handle(action("edit")).unwrap();
    assert_eq!(value(&two).as_deref(), Some("v1!"));
    let mut both = drawn.since(&host);
    both.sort();
    assert_eq!(both, [one.instance(), two.instance()]);

    begun();
    one.handle(action("reload")).unwrap();
    host.advance(SECOND / 2);
    one.handle(action("edit")).unwrap();
    gives(1, "v1!!");
    host.advance(SECOND / 2);
    assert_eq!(value(&one).as_deref(), Some("v1!!"));
    host.advance(SECOND);
    assert_eq!(begun(), [(1, true), (1, true)]);
    assert_eq!((value(&one).as_deref(), shown(&one).reading), (Some("v1!!"), false));
}

#[test]
fn the_same_again_draws_nothing_but_for_views_that_show_when_it_was_read() {
    let host = FakeHost::new();
    let view = open(&host, "1");
    let timed: FakeView<Item> = host.view(context(&[("key", "1"), ("of", "timed")]));
    host.advance(2 * SECOND);
    let mut drawn = Drawn(host.invalidated().len());
    host.advance(5 * MINUTE);
    let of = drawn.since(&host);
    assert!(of.len() >= 4 && of.iter().all(|i| i == timed.instance()), "{of:?}");
    // It was read all the same.
    assert_eq!(shown(&view).at.map(|at| at + 60_000 > now()), Some(true));
    // The reads that nobody asked for do not show while they go on.
    gives(1, "new");
    host.advance(MINUTE);
    assert_eq!(drawn.since(&host).iter().filter(|i| *i == view.instance()).count(), 1);
}

#[test]
fn a_view_goes_from_one_to_another_and_to_none() {
    let host = FakeHost::new();
    let view = open(&host, "1");
    host.advance(2 * SECOND);
    let go = |key: &str| view.change(|c| c.params = vec![("key".into(), key.into())]);
    begun();
    go("2");
    assert!(shown(&view).reading && value(&view).is_none());
    host.advance(SECOND);
    assert_eq!((begun(), value(&view).as_deref()), (vec![(2, false)], Some("v2")));
    // What was read before shows at once.
    go("1");
    assert_eq!(value(&view).as_deref(), Some("v1"));
    host.advance(50 * MINUTE);
    assert!(begun().iter().all(|(key, _)| *key == 1));

    go("x");
    let none = shown(&view);
    assert!(none.value.is_none() && !none.reading && none.error.is_none());
    view.handle(action("reload")).unwrap();
    assert_eq!(view.handle(action("read-again")), Ok(()));
    host.advance(MINUTE);
    assert_eq!((begun(), host.pending_tasks()), (vec![], 0));
}

#[test]
fn without_a_time_to_keep_it_is_read_whenever_a_view_comes_to_it_and_never_by_itself() {
    let host = FakeHost::new();
    let plain = || host.view::<Item>(context(&[("key", "1"), ("of", "plain")]));
    let _one = plain();
    host.advance(60 * MINUTE);
    assert_eq!((begun(), host.pending_tasks()), (vec![(1, false)], 0));
    let two = plain();
    assert!(value(&two).is_some() && shown(&two).reading);
    host.advance(60 * MINUTE);
    assert_eq!(begun(), [(1, false)]);
}

#[test]
fn the_plugin_tells_that_it_no_longer_holds_and_that_the_time_between_reads_changed() {
    let host = FakeHost::new();
    let left = open(&host, "3");
    host.advance(SECOND);
    drop(left);
    let view = open(&host, "1");
    let hidden = open(&host, "2");
    host.advance(SECOND);
    see(&hidden, false);
    begun();
    // Fresh: what is kept on the way is from before, too.
    ITEMS.with(|r| r.outdate(|_| true));
    host.advance(SECOND);
    assert_eq!(begun(), [(1, true)]);
    // Once it is seen.
    see(&hidden, true);
    host.advance(SECOND);
    assert_eq!(begun(), [(2, true)]);
    // Once a view comes to it, however new it is.
    let left = open(&host, "3");
    host.advance(SECOND);
    assert_eq!(begun(), [(3, true)]);
    drop(left);
    host.run_tasks();
    ITEMS.with(|r| r.reload(&3));
    host.advance(SECOND);
    assert_eq!(begun(), []);
    let left = open(&host, "3");
    host.advance(SECOND);
    assert_eq!(begun(), [(3, true)]);
    drop(left);
    drop(hidden);

    EVERY.with(|e| e.set(Some(5 * SECOND)));
    ITEMS.with(Reads::retime);
    host.advance(4 * SECOND);
    assert_eq!(begun(), [(1, false)]);
    EVERY.with(|e| e.set(None));
    ITEMS.with(Reads::retime);
    host.advance(60 * MINUTE);
    assert_eq!((begun(), host.pending_tasks()), (vec![], 0));
    EVERY.with(|e| e.set(Some(MINUTE)));
    ITEMS.with(Reads::retime);
    host.advance(SECOND);
    assert_eq!(begun(), [(1, false)]);
    drop(view);
}

#[test]
fn told_that_it_no_longer_holds_and_asked_for_at_once_it_is_read_one_time() {
    let host = FakeHost::new();
    let view = open(&host, "1");
    host.advance(SECOND);
    begun();
    let outdate = || ITEMS.with(|r| r.outdate(|_| true));
    let reload = || ITEMS.with(|r| r.reload(&1));

    outdate();
    reload();
    host.advance(5 * SECOND);
    assert_eq!(begun(), [(1, true)]);

    reload();
    outdate();
    host.advance(5 * SECOND);
    assert_eq!(begun(), [(1, true)]);

    let waits = host.start(async move {
        outdate();
        ITEMS.with(Reads::clone).read_again(&1).await.map(drop)
    });
    host.advance(5 * SECOND);
    assert_eq!((begun(), waits.take()), (vec![(1, true)], Some(Ok(()))));
    drop(view);
}

/// A tile with a line for each key of its param "keys".
struct Tile {
    context: Context,
    items: WatchAll<u32, String>,
}

fn keys_of(context: &ViewContext) -> Vec<u32> {
    let keys = context.param("keys").unwrap_or_default();
    keys.split(',').filter_map(|k| k.parse().ok()).collect()
}

impl View for Tile {
    fn new(instance: String, context: Context) -> Self {
        let items = ITEMS.with(|r| r.watch_all(&instance, &context, keys_of(&context.get())));
        Self { context, items }
    }

    fn update(&self, _before: &ViewContext) {
        self.items.update(&self.context, keys_of(&self.context.get()));
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let line = |k: &u32| self.items.latest(k).value.map_or("…".into(), |v| v.to_string());
        t.text(
            keys_of(&self.context.get())
                .iter()
                .map(line)
                .collect::<Vec<_>>()
                .join(" "),
        )
    }

    async fn handle(&self, event: UiEvent, _screen: Screen) -> Result<(), PluginError> {
        match event.action.as_str() {
            "reload" => self.items.reload(),
            _ => ITEMS.with(|r| r.reload(&2)),
        }
        Ok(())
    }
}

#[test]
fn a_view_of_several_reads_those_it_has_not_and_one_of_them_again() {
    let host = FakeHost::new();
    let tile: FakeView<Tile> = host.view(context(&[("keys", "1,2,2")]));
    let text = |tree: WitTree| to_json(&tree)["nodes"][0]["part"]["val"]["text"].clone();
    assert_eq!(text(tile.render()), "… … …");
    host.advance(SECOND);
    assert_eq!(
        (begun(), text(tile.render())),
        (vec![(1, false), (2, false)], "v1 v2 v2".into())
    );
    tile.change(|c| c.params = vec![("keys".into(), "2,3".into())]);
    host.advance(SECOND);
    assert_eq!((begun(), text(tile.render())), (vec![(3, false)], "v2 v3".into()));
    tile.handle(action("one")).unwrap();
    host.advance(SECOND);
    assert_eq!(begun(), [(2, true)]);
    tile.handle(action("reload")).unwrap();
    host.advance(SECOND);
    assert_eq!(begun(), [(2, true), (3, true)]);
    drop(tile);
    host.run_tasks();
    assert_eq!(host.pending_tasks(), 0);
}

#[test]
fn a_list_of_gashos_own_is_asked_for_again_when_it_changed_and_when_it_grew_old_and_read_only_when_someone_asks() {
    let host = FakeHost::new();
    let glance = || ITEMS.with(|r| r.glance(&1)).value.map(|v| v.to_string());
    assert_eq!(glance(), None);
    assert_eq!(glance(), None);
    host.advance(SECOND);
    assert_eq!((begun(), host.refreshes()), (vec![(1, false)], 1));
    assert_eq!(glance().as_deref(), Some("v1"));
    host.advance(SECOND);
    assert_eq!((begun(), host.refreshes()), (vec![], 1));
    // Old: the apps are asked to ask again, and only when one does it is read.
    host.advance(MINUTE);
    assert_eq!((begun(), host.refreshes(), host.pending_tasks()), (vec![], 2, 0));
    host.advance(60 * MINUTE);
    assert_eq!((begun(), host.refreshes()), (vec![], 2));
    glance();
    host.advance(SECOND);
    // The same: nothing to show.
    assert_eq!((begun(), host.refreshes()), (vec![(1, false)], 2));
}

/// A list of Gasho's own that shows the key 1, as an app does: it asks for it again each time the plugin says so. What it
/// shows after `seconds`.
fn listed(host: &FakeHost, seconds: u32) -> Option<String> {
    let ask = || ITEMS.with(|r| r.glance(&1)).value.map(|v| v.to_string());
    let (mut told, mut shown) = (host.refreshes(), ask());
    for _ in 0..seconds {
        host.advance(SECOND);
        if host.refreshes() != told {
            told = host.refreshes();
            shown = ask();
        }
    }
    shown
}

/// What a plugin does once it wrote: what was read no longer holds, and the lists are to ask for it again.
fn written() {
    ITEMS.with(|r| r.outdate(|_| true));
    gasho_plugin::refresh();
}

#[test]
fn what_a_list_shows_that_was_outdated_while_it_was_being_read_is_read_once_more_however_often_it_is_asked_for() {
    let host = FakeHost::new();
    EVERY.with(|e| e.set(None));
    assert_eq!(listed(&host, 2).as_deref(), Some("v1"));
    begun();
    written();
    ITEMS.with(|r| r.glance(&1));
    host.advance(SECOND / 2);
    // The read that goes on gives what was there before: nothing to show, so no list would ask for it again.
    gives(1, "written");
    written();
    for _ in 0..5 {
        ITEMS.with(|r| r.glance(&1));
    }
    assert_eq!(listed(&host, 60).as_deref(), Some("written"));
    assert_eq!(begun(), [(1, true), (1, true)]);
}

#[test]
fn what_is_read_once_more_for_a_list_ends_there_when_it_fails_or_gives_the_same_again() {
    let same = || gives(1, "v1");
    let fail = || fails(1, PluginError::user("読めませんでした。"));
    let first_then: [(&str, &dyn Fn(), &dyn Fn()); 4] = [
        ("the same twice", &same, &same),
        ("a failure, then the same", &fail, &same),
        ("the same, then a failure", &same, &fail),
        ("a failure twice", &fail, &fail),
    ];
    for (name, first, then) in first_then {
        let host = FakeHost::new();
        EVERY.with(|e| e.set(None));
        same();
        ITEMS.with(|r| r.outdate(|_| true));
        listed(&host, 2);
        begun();
        first();
        written();
        ITEMS.with(|r| r.glance(&1));
        host.advance(SECOND / 2);
        then();
        written();
        // What was read before stays when it fails.
        assert_eq!(listed(&host, 60).as_deref(), Some("v1"), "{name}");
        assert_eq!(begun(), [(1, true), (1, true)], "{name}");
        assert_eq!(host.pending_tasks(), 0, "{name}");
    }
}

#[test]
fn what_no_view_looks_at_is_kept_for_the_next_one_but_not_without_end() {
    let host = FakeHost::new();
    for key in 1..=100 {
        let view = open(&host, &key.to_string());
        host.advance(SECOND);
        drop(view);
        host.run_tasks();
    }
    let there = (1..=100).filter(|k| ITEMS.with(|r| r.latest(k)).value.is_some());
    let there: Vec<u32> = there.collect();
    assert_eq!(there, (69..=100).collect::<Vec<_>>());
}

#[test]
fn what_a_list_of_gashos_own_showed_is_not_kept_without_end_when_nothing_is_read_by_itself() {
    let host = FakeHost::new();
    EVERY.with(|e| e.set(None));
    let glance = |key: u32| ITEMS.with(|r| r.glance(&key)).value.is_some();
    let there = |keys: std::ops::RangeInclusive<u32>| {
        let there = keys.filter(|k| ITEMS.with(|r| r.latest(k)).value.is_some());
        there.collect::<Vec<u32>>()
    };
    // From the last to the first: it is not the order of the keys that counts.
    for key in (1..=100).rev() {
        glance(key);
        host.advance(MINUTE);
    }
    // Asked for less than an hour ago: more than those asked for last are kept.
    assert!(there(1..=100).len() > 32);
    // Not asked for in a while: those are, and no others.
    host.advance(61 * MINUTE);
    glance(1);
    host.advance(SECOND);
    assert_eq!(there(1..=100), (1..=32).collect::<Vec<_>>());

    // What is kept goes by the interval again once there is one.
    let before = host.refreshes();
    begun();
    EVERY.with(|e| e.set(Some(MINUTE)));
    ITEMS.with(Reads::retime);
    host.advance(2 * MINUTE);
    assert!(host.refreshes() > before);
    assert_eq!(begun(), []);
    assert!(glance(2));
    host.advance(SECOND);
    assert_eq!(begun(), [(2, false)]);
}

#[test]
fn a_list_of_gashos_own_that_shows_more_than_are_kept_reads_each_of_them_once() {
    let host = FakeHost::new();
    EVERY.with(|e| e.set(None));
    let mut seen = None;
    for _ in 0..60 {
        // As an app does: it asks for the whole list again each time the plugin says so.
        if seen != Some(host.refreshes()) {
            seen = Some(host.refreshes());
            (1..=40).for_each(|key| drop(ITEMS.with(|r| r.glance(&key))));
        }
        host.advance(SECOND);
    }
    assert_eq!(begun().len(), 40);
    assert!((1..=40).all(|k| ITEMS.with(|r| r.latest(&k)).value.is_some()));
}

/// Reads the key its param names, and then the one that the first names: "7" of "to 7".
struct Chain {
    context: Context,
    first: Watch<u32, String>,
    second: Watch<u32, String>,
}

impl View for Chain {
    fn new(instance: String, context: Context) -> Self {
        let watch = |key| ITEMS.with(|r| r.watch(&instance, &context, key));
        Self {
            first: watch(key_of(&context.get())),
            second: watch(None),
            context,
        }
    }

    fn update(&self, _before: &ViewContext) {
        self.first.update(&self.context, key_of(&self.context.get()));
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let first = self.first.latest().value;
        let next = first.and_then(|v| v.strip_prefix("to ")?.parse().ok());
        self.second.update(&self.context, next);
        let second = self.second.latest();
        t.column(
            second
                .status(t)
                .into_iter()
                .chain(second.value.map(|v| t.text(v.as_str()))),
        )
    }
}

#[test]
fn what_was_read_says_what_to_read_next_in_render() {
    let host = FakeHost::new();
    gives(1, "to 7");
    let view: FakeView<Chain> = host.view(context(&[("key", "1")]));
    let shown = || to_json(&view.render())["nodes"][0]["part"]["val"]["text"].clone();
    shown();
    host.advance(SECOND);
    assert_eq!(shown(), "読み込み中…");
    let mut drawn = Drawn(host.invalidated().len());
    // Drawn again meanwhile: nothing more is asked for.
    shown();
    host.advance(SECOND);
    assert_eq!((begun(), drawn.since(&host).len()), (vec![(1, false), (7, false)], 1));
    assert_eq!(shown(), "v7");
}

#[test]
fn it_says_that_it_is_being_read_why_it_could_not_be_and_when_it_was() {
    let host = FakeHost::new();
    let parts = |view: &FakeView<Item>| -> Vec<serde_json::Value> {
        let tree = to_json(&view.render());
        let nodes = tree["nodes"].as_array().unwrap();
        nodes.iter().map(|n| n["part"].clone()).collect()
    };
    let words = |view: &FakeView<Item>| -> Vec<String> {
        let texts = parts(view);
        let word = |p: &serde_json::Value| p["val"]["text"].as_str().or(p["val"]["label"].as_str()).map(Into::into);
        texts.iter().filter_map(word).collect()
    };
    let button = |view: &FakeView<Item>| parts(view)[0]["val"].clone();
    let view = open(&host, "1");
    assert_eq!(words(&view), ["", "読み込み中…"]);
    assert_eq!(button(&view)["busy"], true);
    assert_eq!(
        (&button(&view)["icon"], &button(&view)["tooltip"]),
        (&"refresh-cw".into(), &"再読み込み".into())
    );

    host.advance(SECOND);
    fails(1, PluginError::user("GitHub に届きません。"));
    view.handle(action("reload")).unwrap();
    host.advance(2 * SECOND);
    assert_eq!(
        words(&view),
        [
            "",
            "再読み込みできませんでした：GitHub に届きません。",
            "v1",
            "に読み込み"
        ]
    );
    assert_eq!(button(&view)["busy"], false);
    let time = parts(&view).into_iter().find(|p| p["tag"] == "time").unwrap();
    assert_eq!(time["val"]["format"], "time-of-day");

    fails(2, PluginError::user("無いリポジトリです。"));
    let other = open(&host, "2");
    host.advance(SECOND);
    assert_eq!(words(&other), ["", "無いリポジトリです。"]);
}
