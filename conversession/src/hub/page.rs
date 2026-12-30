// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The page: the meetings of all working servers at the side, and one of them or the form of a new one beside them.

use std::cell::RefCell;
use std::rc::Rc;

use gasho_plugin::PluginError;
use gasho_plugin::daemons::WorkingServer;
use gasho_plugin::reads::{Watch, WatchAll};
use gasho_plugin::tasks::Stop;
use gasho_plugin::time::{now, sleep};
use gasho_plugin::tree::{NodeRef, SplitNarrow, Target, Tree, UiEvent};
use gasho_plugin::view::{Context, Screen, ViewContext};

use super::PAGE;
use super::meetings::{self, Around, Item, LISTS, MeetingRef, side, sorted};
use super::new_meeting::{NewMeeting, Place};
use super::room::{After, Room, named_in};
use super::servers::{self, CHOSEN, for_new_meetings};
use crate::types::Listed;

/// The width of the list of meetings, in pixels.
const SIDE: u32 = 288;
/// The least width of the main part, in pixels, where the screen is not narrow: both always show there.
const LEAST: u32 = 160;

/// What a page opened without choosing shows, until the person opens something else.
#[derive(Clone)]
enum First {
    Meeting(MeetingRef),
    New,
}

/// What the main part shows.
enum Main {
    Meeting(MeetingRef),
    Missing,
    Reading,
    New,
}

pub struct Page {
    instance: String,
    context: Context,
    lists: WatchAll<String, Listed>,
    chosen: Watch<(), Option<String>>,
    first: RefCell<Option<First>>,
    /// Kept while the form shows.
    new: RefCell<Option<Rc<NewMeeting>>>,
    /// Kept while it shows.
    room: RefCell<Option<Rc<Room>>>,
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
            new: RefCell::default(),
            room: RefCell::default(),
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

    /// Looks at the working servers there are now, for where it shows now.
    pub fn look(&self) -> Vec<WorkingServer> {
        let servers = servers::all();
        self.lists.update(&self.context, servers::ready_ids(&servers));
        self.chosen.update(&self.context, ());
        if let Some(room) = &*self.room.borrow() {
            room.look(&self.context, server_of(&servers, &room.at));
        }
        servers
    }

    /// Those of a working server that is offline by now stay as they were read.
    fn items(&self, servers: &[WorkingServer]) -> Vec<Item> {
        let of = |server: &WorkingServer| {
            let machine = server.machine.id.clone();
            let list = self.lists.latest(&machine).value;
            let meetings = list.map(|l| l.meetings.clone()).unwrap_or_default();
            meetings.into_iter().map(move |meeting| Item {
                at: MeetingRef {
                    machine: machine.clone(),
                    id: meeting.id.clone(),
                },
                meeting,
            })
        };
        sorted(servers.iter().flat_map(of).collect())
    }

    /// The list of the working server was read, or could not be: there is nothing to wait for.
    fn is_read(&self, machine: &str) -> bool {
        let list = self.lists.latest(&machine.to_owned());
        list.value.is_some() || list.error.is_some()
    }

    /// What the page shows, by its params: opened without any, the newest meeting, or the form of a new one.
    fn main(&self, context: &ViewContext, servers: &[WorkingServer], items: &[Item]) -> Main {
        let is_listed = |m: &MeetingRef| items.iter().any(|i| i.at == *m);
        let ready = servers::ready_ids(servers);
        // From the lists read now, not from those kept since a page was last open.
        let is_reading = |m: &String| self.lists.latest(m).reading || !self.is_read(m);
        let first = &mut *self.first.borrow_mut();
        let of_params = context.param("meeting").map(|id| MeetingRef {
            machine: context.param("machine").unwrap_or_default(),
            id,
        });
        let chosen = if of_params.is_some() || context.param("new").is_some() || context.param("list").is_some() {
            *first = None;
            if context.param("new").is_some() || context.param("list").is_some() {
                return Main::New;
            }
            of_params
        } else {
            if first.is_none() && !ready.iter().any(is_reading) {
                let newest = items.first().map(|i| First::Meeting(i.at.clone()));
                *first = Some(newest.unwrap_or(First::New));
            }
            match first {
                Some(First::Meeting(m)) => Some(m.clone()),
                Some(First::New) => return Main::New,
                None => None,
            }
        };
        match chosen {
            None => Main::Reading,
            Some(m) if is_listed(&m) => Main::Meeting(m),
            // Or it was just started, and the list is read for it.
            Some(m) if ready.contains(&m.machine) && is_reading(&m.machine) => Main::Reading,
            Some(_) => Main::Missing,
        }
    }

    pub fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let context = self.context.get();
        let servers = self.look();
        let items = self.items(&servers);
        let main = self.main(&context, &servers, &items);
        if !matches!(main, Main::New) {
            self.new.replace(None);
        }
        let room = match &main {
            Main::Meeting(at) => Some(self.room_of(at, &servers)),
            _ => {
                self.room.replace(None);
                None
            }
        };
        t.fill();

        let narrow = context.app.narrow;
        // A narrow screen shows the meetings, or what is open.
        let is_asked = context.param("new").is_some() || context.param("meeting").is_some();
        let is_opened = context.param("list").is_none() && (is_asked || matches!(main, Main::Meeting(_)));
        let back = || Target::page(PAGE).param("list", "1");
        // Before the log, which takes what room there is in the tree.
        let side = side(t, &items, &self.around(&context, &servers, &main));
        let main_part = match &main {
            Main::Meeting(at) => {
                let server = server_of(&servers, at).zip(room);
                let (server, room) = server.expect("a meeting that is listed is of a working server there is");
                let topic = items.iter().find(|i| i.at == *at).map(|i| &*i.meeting.topic);
                if is_opened || !narrow {
                    let title = topic.map(title_of).unwrap_or_default();
                    let head = room.header(t, t.header(title), server.online);
                    if narrow {
                        head.back(back());
                    }
                }
                room.render(t, server, &context.drafts)
            }
            Main::Missing => {
                if narrow && is_opened {
                    t.header("会議").back(back());
                }
                t.text("この会議は見つかりません。削除されたか、working server がオフラインです。")
                    .muted()
            }
            Main::Reading => t.text("読み込み中…").muted(),
            Main::New => {
                let mut form = self.new.borrow_mut();
                let form = form.get_or_insert_with(|| Rc::new(NewMeeting::new(&self.instance, &self.context)));
                let place = self.place(&servers);
                form.look(&self.context, place.server);
                if is_opened || !narrow {
                    let head = form.header(t, &place);
                    if narrow {
                        head.back(back());
                    }
                }
                form.render(t, &place)
            }
        };
        // The log of a meeting scrolls by itself.
        let main_part = match main {
            Main::Meeting(_) => main_part,
            _ => t.scroll(main_part, None).key("main"),
        };
        t.split(main_part, side)
            .side_first()
            .side_width(SIDE)
            // Gasho's own sidebar may leave the page less than the app's least width: without a way back to the list, it
            // is to stay.
            .when(!narrow, |s| s.main_width(LEAST))
            .narrow(if is_opened {
                SplitNarrow::MainOnly
            } else {
                SplitNarrow::SideOnly
            })
    }

    fn around<'a>(&self, context: &ViewContext, servers: &'a [WorkingServer], main: &'a Main) -> Around<'a> {
        let ready = servers::ready_ids(servers);
        Around {
            servers,
            errors: ready
                .iter()
                .filter_map(|m| Some((m.clone(), self.lists.latest(m).error?)))
                .collect(),
            all_read: ready.iter().all(|m| self.is_read(m)),
            open: match main {
                Main::Meeting(at) => Some(at),
                _ => None,
            },
            now: now() as i64,
            utc_offset: context.app.utc_offset,
        }
    }

    fn room_of(&self, at: &MeetingRef, servers: &[WorkingServer]) -> Rc<Room> {
        let kept = self.room.borrow().clone().filter(|r| r.at == *at);
        kept.unwrap_or_else(|| {
            let room = Rc::new(Room::new(&self.instance, &self.context, at.clone()));
            room.look(&self.context, server_of(servers, at));
            self.room.replace(Some(room.clone()));
            room
        })
    }

    /// Where a new meeting is to be held.
    fn place<'s>(&self, servers: &'s [WorkingServer]) -> Place<'s> {
        let chosen = self.chosen.latest();
        let server = for_new_meetings(servers, chosen.value.as_ref().and_then(|c| c.as_deref()));
        let active = server.and_then(|s| {
            let machine = s.machine.id.clone();
            let id = self.lists.latest(&machine).value?.active_meeting_id.clone()?;
            Some(MeetingRef { machine, id })
        });
        Place {
            server,
            is_reading: chosen.value.is_none() && chosen.error.is_none(),
            active,
            is_narrow: self.context.get().app.narrow,
        }
    }

    pub async fn handle(&self, event: UiEvent, screen: Screen) -> Result<(), PluginError> {
        // Not borrowed while something is asked for: the page is drawn meanwhile.
        let room = self.room.borrow().clone();
        if let Some((what, at)) = named_in(&event.action) {
            // The page may have gone on to another meeting before the press on this one came.
            let shown = room.filter(|r| r.at == at);
            let is_shown = shown.is_some();
            // What was still being written there holds up nothing any more.
            if !is_shown && matches!(what, "writing" | "written" | "hand") {
                return Ok(());
            }
            let room = shown.unwrap_or_else(|| Rc::new(Room::new(&self.instance, &self.context, at)));
            let what = what.to_owned();
            if room.handle(&what, event).await? == After::Removed && is_shown {
                self.first.replace(None);
                gasho_plugin::invalidate(&self.instance);
                screen.open_page(PAGE, &[]);
            }
            return Ok(());
        }
        if let Some(room) = room {
            let what = event.action.clone();
            room.handle(&what, event).await?;
            return Ok(());
        }
        let Some(form) = self.new.borrow().clone() else {
            return Ok(());
        };
        let servers = servers::all();
        let machine = self.place(&servers).server.map(|s| s.machine.id.clone());
        form.handle(event, machine, &screen).await
    }
}

fn server_of<'s>(servers: &'s [WorkingServer], at: &MeetingRef) -> Option<&'s WorkingServer> {
    servers.iter().find(|s| s.machine.id == at.machine)
}

/// The first line of a topic that says something, without the marks of a heading: a `#` that no space follows is of a
/// number (`#12`). A topic of one line is its own title.
fn title_of(topic: &str) -> &str {
    if !topic.contains('\n') {
        return topic;
    }
    let mut lines = topic.lines().map(|line| {
        let line = line.trim_start();
        let text = line.trim_start_matches('#');
        if text.is_empty() || text.starts_with(char::is_whitespace) {
            text.trim_start()
        } else {
            line
        }
    });
    lines.find(|l| !l.is_empty()).unwrap_or_default()
}

impl Drop for Page {
    fn drop(&mut self) {
        self.over.stop();
    }
}

/// Draws the page again when another day begins for the person.
async fn turn_days(instance: String, context: Context, over: Stop) {
    loop {
        let wait = meetings::until_tomorrow(now() as i64, context.get().app.utc_offset);
        if over.unless_stopped(sleep(wait)).await.is_none() {
            return;
        }
        gasho_plugin::invalidate(&instance);
    }
}
