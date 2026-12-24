// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The screens, drawn from here: the tabs of a worktree ([`tabs`]) and the view of one issue or pull request. The view
//! has its title and state, the people, labels and links of it ([`rows`]), and in tabs its conversation ([`conversation`])
//! and, of a pull request, its commits, checks and files. What the person changes there goes to GitHub ([`act`]).

mod act;
mod branches;
mod change;
mod checks;
mod commits;
mod conversation;
mod edit;
mod files;
mod labels;
mod links;
mod look;
mod merge;
mod merged;
mod model;
mod news;
mod people;
mod place;
mod projects;
mod reads;
mod refs;
mod rows;
mod search;
mod settings;
mod state;
pub mod tabs;
mod tasks;
mod thread;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use gasho_plugin::PluginError;
use gasho_plugin::gh::CloseReason;
use gasho_plugin::tree::{EventValue, NodeRef, Tab, Target, Tone, Tree, UiEvent};
use gasho_plugin::view::{Context, Screen, View, ViewContext, Worktree};

use self::act::Undos;
use self::change::{Viewing, What};
use self::checks::{LOG, RELOAD_LOG, job_of};
use self::conversation::{HIDE_BOTS, PAGE, SHOW_BOTS, SHOW_OLDER, Shown};
use self::edit::Edit;
use self::labels::NewLabel;
use self::look::{Scope, ago, kind_name, line, look, who};
use self::merge::Merging;
use self::merged::Asking;
use self::model::{Item, Summary};
use self::news::Open;
use self::place::Place;
use self::reads::{OfWorktree, Reading};
use self::search::{List, Search};
use self::settings::SettingsView;
use crate::gh::Kind;

const RELOAD: &str = "reload";
const PICK_TAB: &str = "tab";
/// The param of the view that names the tab that shows.
const TAB: &str = "tab";
/// What the app keeps: the comments of bots do not show.
const BOTS_HIDDEN: &str = "hide-bots";
/// The right column's width, and the least of the left one beside it, in pixels.
const SIDE_WIDTH: u32 = 288;
const MAIN_WIDTH: u32 = 656;

/// A tab of an item's view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ItemTab {
    #[default]
    Conversation,
    Commits,
    Checks,
    Files,
}

impl ItemTab {
    const ALL: [Self; 4] = [Self::Conversation, Self::Commits, Self::Checks, Self::Files];

    fn id(self) -> &'static str {
        match self {
            Self::Conversation => "conversation",
            Self::Commits => "commits",
            Self::Checks => "checks",
            Self::Files => "files",
        }
    }

    fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tab| tab.id() == id)
    }

    /// An issue has only its conversation.
    fn is_of(self, kind: Kind) -> bool {
        kind == Kind::Pulls || self == Self::Conversation
    }

    /// The one that shows of an item when this one was asked for.
    fn shown(self, kind: Kind) -> Self {
        if self.is_of(kind) { self } else { Self::default() }
    }

    fn part(self, item: &Item) -> Tab {
        let (label, icon, badge) = match self {
            Self::Conversation => ("会話", "messages-square", None),
            Self::Commits => {
                let count = item.commits_total.unwrap_or(item.commits.len() as u64);
                ("コミット", "git-commit", Some(count))
            }
            Self::Checks => ("チェック", "list-checks", Some(item.checks.len() as u64)),
            Self::Files => ("ファイル", "file-diff", item.changed_files),
        };
        let tab = Tab::new(self.id(), label).icon(icon);
        badge.into_iter().fold(tab, |tab, count| tab.badge(count.to_string()))
    }
}

gasho_plugin::part_static! {
    /// The tab each item showed last: owner/name, and its number.
    static LAST_TABS: RefCell<BTreeMap<(String, u32), ItemTab>> = RefCell::default();
}

/// How the person looks at the item.
struct Looks {
    tab: ItemTab,
    /// The tab the params without one stand for: the one the item showed last when the screen opened.
    opened: ItemTab,
    /// How many entries of the conversation show.
    entries: usize,
    /// The jobs whose log is open.
    jobs: BTreeSet<u64>,
    files: files::Shown,
    /// The texts that are being written over; one comment at a time.
    edits: BTreeMap<What, Edit>,
    /// What the device has a draft of, to be opened again once its text was read: with the hash it was started from.
    drafts: Vec<(What, String)>,
    /// The lists that were opened.
    lists: BTreeSet<List>,
    search: Option<Search>,
    new_label: Option<NewLabel>,
    /// The labels the item had as their list opened: what the person changes there is told from them.
    labels_had: Option<Vec<String>>,
    /// How the button closes an issue.
    reason: CloseReason,
    /// The repository to move the issue to, once the person says so again.
    moving: Option<String>,
    merging: Merging,
    /// The dialog that asks whether to remove the worktree.
    removing: Option<Asking>,
}

impl Default for Looks {
    fn default() -> Self {
        Self {
            tab: ItemTab::default(),
            opened: ItemTab::default(),
            entries: PAGE,
            jobs: BTreeSet::new(),
            files: files::Shown::default(),
            edits: BTreeMap::new(),
            drafts: Vec::new(),
            lists: BTreeSet::new(),
            search: None,
            new_label: None,
            labels_had: None,
            reason: CloseReason::Completed,
            moving: None,
            merging: Merging::default(),
            removing: None,
        }
    }
}

impl Looks {
    fn at(place: &Place, context: &ViewContext) -> Self {
        let last = place.item().and_then(|(repo, number)| {
            let key = (repo.to_owned(), number);
            LAST_TABS.with(|all| all.borrow().get(&key).copied())
        });
        let opened = last.unwrap_or_default();
        let mut looks = Self {
            tab: opened,
            opened,
            drafts: edit::drafts(place, &context.drafts),
            ..Self::default()
        };
        if let Some(tab) = tab_param(context) {
            looks.picked(place, tab);
        }
        looks
    }

    fn picked(&mut self, place: &Place, tab: ItemTab) {
        self.tab = tab;
        if let Some((repo, number)) = place.item() {
            LAST_TABS.with(|all| all.borrow_mut().insert((repo.into(), number), tab));
        }
    }
}

fn tab_param(context: &ViewContext) -> Option<ItemTab> {
    ItemTab::of(&context.param(TAB)?)
}

pub struct ItemView {
    instance: String,
    context: Context,
    place: RefCell<Rc<Place>>,
    reading: Reading,
    looks: RefCell<Looks>,
    /// While somebody sees it.
    open: RefCell<Option<Open>>,
    /// While it shows an item.
    viewing: RefCell<Option<Viewing>>,
    /// What puts back the changes made here, as long as their messages may show.
    undos: RefCell<Undos>,
}

impl View for ItemView {
    fn new(instance: String, context: Context) -> Self {
        let place = Place::of(&context.get(), None);
        let view = Self {
            reading: Reading::new(&instance, &context, &place),
            looks: RefCell::new(Looks::at(&place, &context.get())),
            place: RefCell::new(Rc::new(place)),
            open: RefCell::new(None),
            viewing: RefCell::new(None),
            undos: RefCell::default(),
            instance,
            context,
        };
        view.seen();
        view
    }

    fn update(&self, before: &ViewContext) {
        let last = self.place();
        let context = self.context.get();
        let place = Rc::new(Place::of(&context, Some(&last)));
        self.reading.update(&self.context, &place);
        if (&place.repo, place.number) != (&last.repo, last.number) {
            self.looks.replace(Looks::at(&place, &context));
        } else if context.param(TAB) != before.param(TAB) {
            let mut looks = self.looks.borrow_mut();
            let tab = tab_param(&context).unwrap_or(looks.opened);
            looks.picked(&place, tab);
        }
        self.place.replace(place);
        self.seen();
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        self.open_drafts();
        let context = self.context.get();
        self.scoped(|s| {
            let shown = Shown {
                entries: s.looks.entries,
                hide_bots: context.app.kept(BOTS_HIDDEN).is_some(),
            };
            let root = screen(t, s, context.app.narrow, s.looks, shown);
            // Where it was scrolled, what was folded and written is of the item.
            root.key(format!("{}#{}", s.repo(), s.place.number.unwrap_or_default()))
        })
    }

    async fn handle(&self, event: UiEvent, screen: Screen) -> Result<(), PluginError> {
        let place = self.place();
        let Some(event) = act::of_here(event, &place)? else {
            return Ok(());
        };
        match (event.action.as_str(), &event.value) {
            (RELOAD, _) => {
                self.reading.reload(&place);
                let worktree = self.context.get().worktree.as_ref().and_then(OfWorktree::of);
                worktree.iter().for_each(|of| reads::outdate_tabs(|k| k == of));
            }
            (merge::AGAIN, _) => self.reading.reload_merge(),
            (HIDE_BOTS, _) => screen.keep(BOTS_HIDDEN, Some("1")),
            (SHOW_BOTS, _) => screen.keep(BOTS_HIDDEN, None),
            (PICK_TAB, EventValue::Text(id)) => {
                if let Some(tab) = ItemTab::of(id) {
                    self.look(|looks| looks.picked(&place, tab));
                    self.name_tab(&screen, tab);
                }
            }
            (action, value) => {
                if self.act(&event, &screen).await? {
                    return Ok(());
                }
                let open = matches!(value, EventValue::Flag(true));
                if let Some(job) = action.strip_prefix(RELOAD_LOG).and_then(|n| n.parse().ok()) {
                    self.reading.reload_log(&place, job);
                } else {
                    self.look(|looks| self.does(looks, &event, open));
                }
            }
        }
        Ok(())
    }
}

impl ItemView {
    fn place(&self) -> Rc<Place> {
        self.place.borrow().clone()
    }

    /// Does something with all that the screen is drawn from.
    fn scoped<R>(&self, does: impl FnOnce(&Scope<'_>) -> R) -> R {
        let place = self.place();
        let looks = self.looks.borrow();
        let page = self.reading.page(&self.context, &place, &looks);
        let context = self.context.get();
        let of = context.worktree.as_ref().and_then(OfWorktree::of);
        let tabs = of.and_then(|of| reads::known_tabs(&of).value);
        let tabs: Vec<Summary> = tabs.iter().flat_map(|i| i.in_order()).cloned().collect();
        let doing = place.item().map(|(repo, number)| change::doing(repo, number));
        does(&Scope {
            place: &place,
            page: &page,
            tabs: &tabs,
            worktree: context.worktree.as_ref(),
            doing: &doing.unwrap_or_default(),
            looks: &looks,
            room: Default::default(),
        })
    }

    /// Opens the boxes the device has a draft for, once what they write over was read.
    fn open_drafts(&self) {
        if self.looks.borrow().drafts.is_empty() {
            return;
        }
        let there = self.scoped(|s| {
            let item = s.page.item.value.as_deref()?;
            let is_read = s.page.meta.value.is_some();
            let of = |(what, started): &(What, String)| {
                let now = edit::now(s, item, what)?;
                Some((what.clone(), Edit::again(now, started)))
            };
            let drafts = s.looks.drafts.iter();
            // Whose the comments are comes after the item.
            let (now, later): (Vec<_>, Vec<_>) =
                drafts.partition(|(what, _)| is_read || !matches!(what, What::Comment(_)));
            let later: Vec<_> = later.into_iter().cloned().collect();
            Some((now.into_iter().filter_map(of).collect::<Vec<_>>(), later))
        });
        let Some((now, later)) = there else {
            return;
        };
        let mut looks = self.looks.borrow_mut();
        looks.drafts = later;
        // The newest first: of the comments, only that one.
        for (what, edit) in now {
            let is_other =
                matches!(what, What::Comment(_)) && looks.edits.keys().any(|k| matches!(k, What::Comment(_)));
            if !is_other {
                looks.edits.entry(what).or_insert(edit);
            }
        }
    }

    /// Changes how the person looks at it, and draws it.
    fn look(&self, change: impl FnOnce(&mut Looks)) {
        change(&mut self.looks.borrow_mut());
        gasho_plugin::invalidate(&self.instance);
    }

    fn does(&self, looks: &mut Looks, event: &UiEvent, open: bool) {
        let key = event.key.as_deref();
        match event.action.as_str() {
            SHOW_OLDER => looks.entries += PAGE,
            LOG => {
                if let Some(job) = job_of(key) {
                    match open {
                        true => looks.jobs.insert(job),
                        false => looks.jobs.remove(&job),
                    };
                }
            }
            action => {
                let files = self.reading.files();
                looks
                    .files
                    .does(action, key, open, files.as_deref().map_or(&[], Vec::as_slice));
            }
        }
    }

    /// Has the address name the tab, with no step to go back, beside the params it has: Gasho shows a worktree tab as
    /// chosen while the view has every param of it.
    fn name_tab(&self, screen: &Screen, tab: ItemTab) {
        let context = self.context.get();
        let Some(worktree) = &context.worktree else {
            return;
        };
        let others = context.params.iter().filter(|(name, _)| name != TAB).cloned();
        let params: Vec<_> = others.chain([(TAB.into(), tab.id().into())]).collect();
        screen.replace_worktree_view(&worktree.machine, &worktree.path, place::VIEW, &params);
    }

    /// Whether somebody sees it now, and of what.
    fn seen(&self) {
        let place = self.place();
        let is_viewing = |v: &Viewing| v.is_of(place.item());
        if !self.viewing.borrow().as_ref().is_some_and(is_viewing) {
            let viewing = place
                .item()
                .map(|(repo, number)| Viewing::new(repo, number, &self.instance));
            drop(self.viewing.replace(viewing));
        }
        let item = place.item().filter(|_| self.context.get().app.visible);
        if self.open.borrow().as_ref().is_some_and(|open| open.is_of(item)) {
            return;
        }
        // The new one first: the tab of the same item stays without a number.
        let open = item.map(|(repo, number)| Open::new(repo, number));
        drop(self.open.replace(open));
    }
}

/// The part's views: of an item, and under the settings.
pub enum Views {
    Item(Box<ItemView>),
    Settings(SettingsView),
}

impl View for Views {
    fn new(instance: String, context: Context) -> Self {
        let is_settings = context.get().slot == "settings";
        match is_settings {
            true => Self::Settings(SettingsView::new(instance, context)),
            false => Self::Item(Box::new(ItemView::new(instance, context))),
        }
    }

    fn update(&self, before: &ViewContext) {
        match self {
            Self::Item(view) => view.update(before),
            Self::Settings(view) => view.update(before),
        }
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        match self {
            Self::Item(view) => view.render(t),
            Self::Settings(view) => view.render(t),
        }
    }

    async fn handle(&self, event: UiEvent, screen: Screen) -> Result<(), PluginError> {
        match self {
            Self::Item(view) => view.handle(event, screen).await,
            Self::Settings(view) => view.handle(event, screen).await,
        }
    }
}

/// Something the screens go by changed.
pub fn changed(what: &str) {
    match what {
        "settings" => reads::settings_changed(),
        "sessions" => merged::sessions_changed(),
        _ => {}
    }
}

/// The tabs of a worktree, or nothing for the other lists of Gasho's.
pub fn contributions(place: &str, worktree: Option<&Worktree>) -> gasho_plugin::tree::WitTree {
    match worktree {
        Some(worktree) if place == "worktree-tabs" => tabs::contribution(worktree),
        _ => gasho_plugin::tree::nothing(),
    }
}

fn screen<'t>(t: &'t Tree, s: &Scope<'_>, narrow: bool, looks: &Looks, shown: Shown) -> NodeRef<'t> {
    let (place, read) = (s.place, &s.page.item);
    let item = read.value.as_deref();
    let asked = place.kind.unwrap_or(Kind::Issues);
    let kind = item.map_or(asked, |i| i.kind);
    head(t, s, kind);
    let mut parts = Vec::new();
    let say = |tone: Tone, words: String| t.callout(tone, words, [] as [NodeRef<'_>; 0]);
    if place.number.is_none() {
        parts.push(say(Tone::Danger, "番号が正しくありません。".into()));
    } else if place.repo.is_none() {
        let words = "この worktree のリポジトリは GitHub にありません。";
        parts.push(say(Tone::Neutral, words.into()));
    }
    if let Some(error) = &read.error {
        let again = t.button("読み直す", s.to(RELOAD)).when(read.reading, NodeRef::busy);
        parts.push(t.callout(Tone::Danger, error, [again]));
    }
    if let Some(item) = item.filter(|i| place.kind.is_some_and(|k| k != i.kind)) {
        let name = kind_name(item.kind);
        let words = format!("#{} は {name} なので、{name} として出しています。", item.number);
        parts.push(say(Tone::Neutral, words));
    }
    match item {
        Some(item) if narrow => parts.push(one_column(t, s, item, looks, shown)),
        Some(item) => parts.push(two_columns(t, s, item, looks, shown)),
        None if read.reading => parts.push(t.progress("読み込み中")),
        None => {}
    }
    t.column(parts)
}

/// The kind, the number and the repository, with the way to GitHub and the button that reads again.
fn head(t: &Tree, s: &Scope<'_>, kind: Kind) {
    let (place, read) = (s.place, &s.page.item);
    let number = place.number.map_or("?".into(), |n| n.to_string());
    let repo = place.repo.as_deref().unwrap_or("GitHub のリポジトリがありません");
    let url = read.value.as_ref().map(|i| i.url.clone()).or_else(|| {
        let (repo, number) = place.item()?;
        let folder = if kind == Kind::Issues { "issues" } else { "pull" };
        Some(format!("https://github.com/{repo}/{folder}/{number}"))
    });
    let link = url.map(|url| t.button("GitHub", Target::url(url)).icon("external-link").ghost());
    let again = read.reload_button(t, &s.to(RELOAD));
    let again = if place.item().is_none() {
        again.disabled()
    } else {
        again
    };
    t.header(format!("{} #{number} · {repo}", kind_name(kind)))
        .actions(link.into_iter().chain([again]));
}

/// The title, the state, and who made it when.
fn title<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> Vec<NodeRef<'t>> {
    let state = look(item.kind, item.state, item.draft, item.state_reason).badge(t);
    let small = |words: String| t.text(words).small();
    let made = [
        state,
        small(format!("{} が", who(item.author.as_deref()))),
        ago(t, &item.created_at),
        small("に作成".into()),
        small("更新".into()),
        ago(t, &item.updated_at),
    ];
    let what = What::Title;
    let title = match s.looks.edits.get(&what) {
        Some(edit) => edit::form(t, s, item, &what, edit),
        None => {
            let change = t.button("", s.to(what.act(edit::EDIT))).icon("pencil").ghost();
            let title = t.text(s.doing.text(&what, &item.title)).heading();
            t.row([title, change.tooltip("題を変える")]).spread()
        }
    };
    let actions = t.row(state::actions(t, s, item));
    let mut parts = vec![title, t.row([line(t, made), actions]).spread()];
    parts.extend(state::made(t, s));
    parts
}

fn one_column<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item, looks: &Looks, shown: Shown) -> NodeRef<'t> {
    let mut parts = title(t, s, item);
    parts.extend(rows::all(t, s, item));
    parts.extend(merge_of(t, s, item));
    parts.push(tabs_of(t, s, item, looks, shown));
    parts.extend(s.page.item.loaded_at(t));
    t.column(parts)
}

/// The right column stays in view as the left one scrolls.
fn two_columns<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item, looks: &Looks, shown: Shown) -> NodeRef<'t> {
    t.fill();
    let mut parts = title(t, s, item);
    parts.extend(rows::beside_title(t, s, item));
    parts.extend(merge_of(t, s, item));
    let side = rows::side(t, s, item);
    parts.push(tabs_of(t, s, item, looks, shown));
    parts.extend(s.page.item.loaded_at(t));
    t.split(t.column(parts), side)
        .side_width(SIDE_WIDTH)
        .main_width(MAIN_WIDTH)
}

/// The merge of an open pull request; of a merged one, what became needless with it.
fn merge_of<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> Option<NodeRef<'t>> {
    merge::section(t, s, item).or_else(|| merged::section(t, s, item))
}

fn tabs_of<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item, looks: &Looks, shown: Shown) -> NodeRef<'t> {
    let tab = looks.tab.shown(item.kind);
    // Only the tab that shows: the others may be large.
    let child = match tab {
        ItemTab::Conversation => conversation::conversation(t, s, item, shown),
        ItemTab::Commits => commits::commits(t, item),
        ItemTab::Checks => checks::checks(t, s, item, &looks.jobs),
        ItemTab::Files => files::files(t, s, item, &looks.files),
    };
    let tabs = ItemTab::ALL.into_iter().filter(|t| t.is_of(item.kind));
    let tabs = tabs.map(|of| {
        let part = of.part(item);
        if of == tab { part.child(child) } else { part }
    });
    t.tabs(tab.id(), tabs).on_change(s.to(PICK_TAB))
}
