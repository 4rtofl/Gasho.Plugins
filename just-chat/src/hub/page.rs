// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The page: the chats of all working servers at the side, and one of them or the first screen of a new one beside them.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gasho_plugin::PluginError;
use gasho_plugin::daemons::{self, WorkingServer};
use gasho_plugin::reads::{Watch, WatchAll};
use gasho_plugin::tasks::Stop;
use gasho_plugin::time::{now, sleep};
use gasho_plugin::tree::{NodeRef, SplitNarrow, Target, Tree, UiEvent};
use gasho_plugin::view::{Context, Screen, ViewContext};

use super::PAGE;
use super::agents;
use super::chats::{self, Around, ChatRef, Item, LISTS, List, side, sorted};
use super::new_chat::{NewChat, Place};
use super::servers::{self, CHOSEN, for_new_chats, is_ready};
use super::talk::{Talk, named_in};

/// The width of the list of chats, in pixels.
const SIDE: u32 = 288;
/// The least width of the main part, in pixels, where the screen is not narrow: both always show there.
const LEAST: u32 = 160;

/// What the main part shows.
#[derive(PartialEq)]
enum Main {
    Chat(ChatRef),
    Missing,
    Reading,
    New,
}

pub struct Page {
    instance: String,
    context: Context,
    lists: WatchAll<String, List>,
    chosen: Watch<(), Option<String>>,
    /// The chat that a page opened without choosing shows, until the person opens something else.
    first: RefCell<Option<ChatRef>>,
    /// The lists were read since it was opened: before, they may be from when a page was last open.
    is_settled: Cell<bool>,
    /// The chat that was removed here last: a page that still names it is as one opened without choosing.
    removed: RefCell<Option<ChatRef>>,
    /// Kept while it shows.
    new: RefCell<Option<Rc<NewChat>>>,
    /// Kept while it shows.
    talk: RefCell<Option<Rc<Talk>>>,
    over: Stop,
}

impl Page {
    pub fn new(instance: &str, context: Context) -> Self {
        let page = Self {
            instance: instance.into(),
            lists: LISTS.with(|l| l.watch_all(instance, &context, [])),
            chosen: CHOSEN.with(|c| c.watch(instance, &context, ())),
            context,
            first: RefCell::default(),
            is_settled: Cell::new(false),
            removed: RefCell::default(),
            new: RefCell::default(),
            talk: RefCell::default(),
            over: Stop::new(),
        };
        page.look();
        gasho_plugin::spawn(turn_days(
            page.instance.clone(),
            page.context.clone(),
            page.over.clone(),
        ));
        page
    }

    /// Looks at the working servers there are now.
    pub fn look(&self) -> Vec<WorkingServer> {
        let servers = servers::all();
        let ready = servers.iter().filter(|s| is_ready(s));
        self.lists.update(&self.context, ready.map(|s| s.machine.id.clone()));
        self.chosen.update(&self.context, ());
        servers
    }

    /// The chats of the working servers that are connected.
    fn items(&self, servers: &[WorkingServer]) -> Vec<Item> {
        let sessions = daemons::sessions();
        let mut items = Vec::new();
        for server in servers.iter().filter(|s| is_ready(s)) {
            let machine = &server.machine.id;
            let list = self.lists.latest(machine).value;
            let chats = list.map(|l| l.chats.clone()).unwrap_or_default();
            items.extend(chats.into_iter().map(|c| Item::new(machine, c, &sessions)));
        }
        sorted(items)
    }

    /// The list of the working server was read, or could not be: there is nothing to wait for.
    fn is_read(&self, machine: &String) -> bool {
        let list = self.lists.latest(machine);
        list.value.is_some() || list.error.is_some()
    }

    /// What the page shows, by its params: opened without any, the chat used last, or the first screen of a new one as
    /// long as there is no chat.
    fn main(&self, context: &ViewContext, servers: &[WorkingServer], items: &[Item]) -> Main {
        let mut ready = servers.iter().filter(|s| is_ready(s)).map(|s| &s.machine.id);
        let is_reading = |m: &String| !self.is_read(m) || !self.is_settled.get() && self.lists.latest(m).reading;
        if ready.clone().next().is_some() && !ready.clone().any(is_reading) {
            self.is_settled.set(true);
        }
        let first = &mut *self.first.borrow_mut();
        let of_params = context.param("chat").map(|id| ChatRef {
            machine: context.param("machine").unwrap_or_default(),
            id,
        });
        let is_new = context.param("new").is_some();
        let named = of_params.filter(|at| self.removed.borrow().as_ref() != Some(at));
        let chosen = if let Some(named) = named {
            *first = None;
            named
        } else if is_new {
            *first = None;
            return Main::New;
        } else {
            if first.is_none() {
                let is_used = self.new.borrow().as_ref().is_some_and(|n| n.is_used());
                if !is_used && ready.clone().any(is_reading) {
                    return Main::Reading;
                }
                *first = items.first().filter(|_| !is_used).map(|i| i.at.clone());
            }
            let Some(first) = first else { return Main::New };
            first.clone()
        };
        if items.iter().any(|i| i.at == chosen) {
            Main::Chat(chosen)
        } else if ready.any(|m| *m == chosen.machine) && is_reading(&chosen.machine) {
            // Or it was just made, and the list is read for it.
            Main::Reading
        } else {
            Main::Missing
        }
    }

    /// The chat that shows; the first screen, or nothing of the page's own, takes its place when none does.
    fn talk_of(&self, main: &Main) -> Option<Rc<Talk>> {
        let at = match main {
            Main::Chat(at) => Some(at),
            _ => None,
        };
        let mut talk = self.talk.borrow_mut();
        if let Some(left) = talk.take_if(|k| Some(&k.at) != at) {
            left.is_shown.set(false);
        }
        let new = || Rc::new(Talk::new(&self.instance, at.unwrap().clone(), true));
        at.map(|_| talk.get_or_insert_with(new).clone())
    }

    fn new_of(&self, main: &Main) -> Option<Rc<NewChat>> {
        let mut new = self.new.borrow_mut();
        if *main != Main::New {
            if let Some(left) = new.take() {
                left.is_shown.set(false);
            }
            return None;
        }
        let new = new.get_or_insert_with(|| Rc::new(NewChat::new(&self.instance)));
        Some(new.clone())
    }

    /// Goes on without the chat that was removed here.
    fn leave_removed(&self) {
        let removed = self.talk.borrow().as_ref().filter(|t| t.is_removed.get()).cloned();
        let Some(talk) = removed else { return };
        self.talk.replace(None);
        self.first.replace(None);
        self.removed.replace(Some(talk.at.clone()));
    }

    pub fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        self.leave_removed();
        let context = self.context.get();
        let servers = self.look();
        let items = self.items(&servers);
        let main = self.main(&context, &servers, &items);
        let talk = self.talk_of(&main);
        let new = self.new_of(&main);
        t.fill();

        // A narrow screen shows the chats, or what is open.
        let is_asked = context.param("new").is_some() || context.param("chat").is_some();
        let is_opened = context.param("list").is_none() && (is_asked || matches!(main, Main::Chat(_) | Main::Missing));
        let shows_main = is_opened || !context.app.narrow;
        let back = context.app.narrow.then(|| Target::page(PAGE).param("list", "1"));
        let head = |title: &str| {
            if let Some(back) = &back {
                t.header(title).back(back.clone());
            }
        };
        let main_part = match &main {
            // Nor is its conversation opened again for a list.
            _ if !shows_main => t.text(""),
            Main::Chat(at) => {
                let item = items.iter().find(|i| i.at == *at);
                let (item, talk) = item.zip(talk).expect("a chat that shows is listed");
                talk.look(item);
                let server = servers.iter().find(|s| s.machine.id == at.machine);
                talk.header(t, item, server.map_or(&at.machine, |s| &s.machine.name), back);
                talk.render(t, item)
            }
            Main::Missing => {
                head("チャット");
                let text = "このチャットは見つかりません。削除されたか、その working server がオフラインです。";
                t.text(text).muted()
            }
            Main::Reading => {
                head("チャット");
                t.text("読み込み中…").muted()
            }
            Main::New => {
                head("新しいチャット");
                let new = new.expect("the first screen of a new chat shows");
                new.render(t, &self.place(&servers))
            }
        };
        // A conversation scrolls by itself.
        let main_part = match main {
            Main::Chat(_) => main_part,
            _ => t.scroll(main_part, None).key("main"),
        };
        let around = Around {
            open: match &main {
                Main::Chat(at) if shows_main => Some(at),
                _ => None,
            },
            ..self.around(&context, &servers)
        };
        let side = side(t, &items, &around);
        t.split(main_part, side)
            .side_first()
            .side_width(SIDE)
            // Gasho's own sidebar may leave the page less than the app's least width: without a way back to the list, it
            // is to stay.
            .when(!context.app.narrow, |s| s.main_width(LEAST))
            .narrow(if is_opened {
                SplitNarrow::MainOnly
            } else {
                SplitNarrow::SideOnly
            })
    }

    fn around<'a>(&self, context: &ViewContext, servers: &'a [WorkingServer]) -> Around<'a> {
        let ready = || servers.iter().filter(|s| is_ready(s)).map(|s| &s.machine.id);
        Around {
            servers,
            errors: ready()
                .filter_map(|m| Some((m.clone(), self.lists.latest(m).error?)))
                .collect(),
            all_read: ready().all(|m| self.is_read(m)),
            open: None,
            now: now() as i64,
            utc_offset: context.app.utc_offset,
        }
    }

    /// Where a new chat is to be started.
    fn place<'s>(&self, servers: &'s [WorkingServer]) -> Place<'s> {
        let chosen = self.chosen.latest();
        Place {
            server: for_new_chats(servers, chosen.value.as_ref().and_then(|c| c.as_deref())),
            is_reading: chosen.value.is_none() && chosen.error.is_none(),
            is_narrow: self.context.get().app.narrow,
        }
    }

    pub async fn handle(&self, event: UiEvent, _screen: Screen) -> Result<(), PluginError> {
        // Not borrowed while something is asked for: the page is drawn meanwhile.
        if let Some((what, at)) = named_in(&event.action) {
            // The page may have gone on to another chat before the press on this one came.
            let shown = self.talk.borrow().clone().filter(|t| t.at == at);
            let talk = shown.unwrap_or_else(|| Rc::new(Talk::new(&self.instance, at, false)));
            let what = what.to_owned();
            return talk.handle(&what, event).await;
        }
        let new = self.new.borrow().clone();
        let agent = event.key.as_deref().and_then(agents::find);
        if let ("start", Some(new), Some(agent)) = (&*event.action, new, agent) {
            let servers = servers::all();
            if let Some(server) = self.place(&servers).server {
                new.start(server.machine.id.clone(), agent);
            }
        }
        Ok(())
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        self.over.stop();
    }
}

/// Draws the page again when another day begins for the person.
async fn turn_days(instance: String, context: Context, over: Stop) {
    loop {
        let wait = chats::until_tomorrow(now() as i64, context.get().app.utc_offset);
        if over.unless_stopped(sleep(wait)).await.is_none() {
            return;
        }
        gasho_plugin::invalidate(&instance);
    }
}
