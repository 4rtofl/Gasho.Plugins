// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The screens, drawn from here: the tabs of a worktree ([`tabs`]) and the view of one issue or pull request. The view
//! has its title and state, the people, labels and links of it ([`rows`]), and its conversation ([`conversation`]).

mod conversation;
mod look;
mod model;
mod place;
mod reads;
mod refs;
mod rows;
pub mod tabs;
mod thread;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gasho_plugin::PluginError;
use gasho_plugin::tree::{NodeRef, Tab, Target, Tone, Tree, UiEvent};
use gasho_plugin::view::{Context, Screen, View, ViewContext, Worktree};

use self::conversation::{HIDE_BOTS, PAGE, SHOW_BOTS, SHOW_OLDER, Shown};
use self::look::{Scope, ago, kind_name, line, look, who};
use self::model::{Item, Summary};
use self::place::Place;
use self::reads::{OfWorktree, Reading};
use crate::gh::Kind;

const RELOAD: &str = "reload";
/// What the app keeps: the comments of bots do not show.
const BOTS_HIDDEN: &str = "hide-bots";
/// The right column's width, and the least of the left one beside it, in pixels.
const SIDE_WIDTH: u32 = 288;
const MAIN_WIDTH: u32 = 656;

pub struct ItemView {
    instance: String,
    context: Context,
    place: RefCell<Rc<Place>>,
    reading: Reading,
    /// How many entries of the conversation show, of the place.
    entries: Cell<usize>,
}

impl View for ItemView {
    fn new(instance: String, context: Context) -> Self {
        let place = Place::of(&context.get(), None);
        Self {
            reading: Reading::new(&instance, &context, &place),
            place: RefCell::new(Rc::new(place)),
            entries: Cell::new(PAGE),
            instance,
            context,
        }
    }

    fn update(&self, _before: &ViewContext) {
        let last = self.place();
        let place = Place::of(&self.context.get(), Some(&last));
        self.reading.update(&self.context, &place);
        if (&place.repo, place.number) != (&last.repo, last.number) {
            self.entries.set(PAGE);
        }
        self.place.replace(Rc::new(place));
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let place = self.place();
        let page = self.reading.page(&self.context, &place);
        let context = self.context.get();
        let shown = Shown {
            entries: self.entries.get(),
            hide_bots: context.app.kept(BOTS_HIDDEN).is_some(),
        };
        let of = context.worktree.as_ref().and_then(OfWorktree::of);
        let tabs = of.and_then(|of| reads::known_tabs(&of).value);
        let scope = Scope {
            place: &place,
            page: &page,
            tabs: &tabs
                .iter()
                .flat_map(|i| i.in_order())
                .cloned()
                .collect::<Vec<Summary>>(),
            room: Default::default(),
        };
        let root = screen(t, &scope, context.app.narrow, shown);
        // Where it was scrolled, what was folded and written is of the item.
        let number = place.number.unwrap_or_default();
        root.key(format!("{}#{number}", place.repo.as_deref().unwrap_or_default()))
    }

    async fn handle(&self, event: UiEvent, screen: Screen) -> Result<(), PluginError> {
        match event.action.as_str() {
            RELOAD => self.reading.reload(&self.place()),
            SHOW_OLDER => {
                self.entries.set(self.entries.get() + PAGE);
                gasho_plugin::invalidate(&self.instance);
            }
            HIDE_BOTS => screen.keep(BOTS_HIDDEN, Some("1")),
            SHOW_BOTS => screen.keep(BOTS_HIDDEN, None),
            _ => {}
        }
        Ok(())
    }
}

impl ItemView {
    fn place(&self) -> Rc<Place> {
        self.place.borrow().clone()
    }
}

/// The tabs of a worktree, or nothing for the other lists of Gasho's.
pub fn contributions(place: &str, worktree: Option<&Worktree>) -> gasho_plugin::tree::WitTree {
    match worktree {
        Some(worktree) if place == "worktree-tabs" => tabs::contribution(worktree),
        _ => gasho_plugin::tree::nothing(),
    }
}

fn screen<'t>(t: &'t Tree, s: &Scope<'_>, narrow: bool, shown: Shown) -> NodeRef<'t> {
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
        let again = t.button("読み直す", RELOAD).when(read.reading, NodeRef::busy);
        parts.push(t.callout(Tone::Danger, error, [again]));
    }
    if let Some(item) = item.filter(|i| place.kind.is_some_and(|k| k != i.kind)) {
        let name = kind_name(item.kind);
        let words = format!("#{} は {name} なので、{name} として出しています。", item.number);
        parts.push(say(Tone::Neutral, words));
    }
    match item {
        Some(item) if narrow => parts.push(one_column(t, s, item, shown)),
        Some(item) => parts.push(two_columns(t, s, item, shown)),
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
    let again = read.reload_button(t, RELOAD);
    let again = if place.item().is_none() {
        again.disabled()
    } else {
        again
    };
    t.header(format!("{} #{number} · {repo}", kind_name(kind)))
        .actions(link.into_iter().chain([again]));
}

/// The title, the state, and who made it when.
fn title<'t>(t: &'t Tree, item: &Item) -> [NodeRef<'t>; 2] {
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
    [t.text(&item.title).heading(), line(t, made)]
}

fn one_column<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item, shown: Shown) -> NodeRef<'t> {
    let mut parts = title(t, item).to_vec();
    parts.extend(rows::all(t, s, item));
    parts.push(tabs_of(t, s, item, shown));
    parts.extend(s.page.item.loaded_at(t));
    t.column(parts)
}

/// The right column stays in view as the left one scrolls.
fn two_columns<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item, shown: Shown) -> NodeRef<'t> {
    t.fill();
    let mut parts = title(t, item).to_vec();
    parts.extend(rows::beside_title(t, s, item));
    let side = rows::side(t, s, item);
    parts.push(tabs_of(t, s, item, shown));
    parts.extend(s.page.item.loaded_at(t));
    t.split(t.column(parts), side)
        .side_width(SIDE_WIDTH)
        .main_width(MAIN_WIDTH)
}

fn tabs_of<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item, shown: Shown) -> NodeRef<'t> {
    let conversation = conversation::conversation(t, s, item, shown);
    let tab = Tab::new("conversation", "会話")
        .icon("messages-square")
        .child(conversation);
    t.tabs("conversation", [tab])
}
