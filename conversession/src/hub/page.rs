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
use super::servers::{self, CHOSEN, for_new_meetings};
use crate::types::Listed;

/// The width of the list of meetings, in pixels.
const SIDE: u32 = 288;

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
        servers
    }

    fn items(&self, servers: &[WorkingServer]) -> Vec<Item> {
        let of = |machine: String| {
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
        sorted(servers::ready_ids(servers).into_iter().flat_map(of).collect())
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
            // From the lists read now, not from those kept since a page was last open.
            let is_reading = |m: &String| self.lists.latest(m).reading || !self.is_read(m);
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
            Some(m) if ready.contains(&m.machine) && !self.is_read(&m.machine) => Main::Reading,
            Some(_) => Main::Missing,
        }
    }

    pub fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let context = self.context.get();
        let servers = self.look();
        let items = self.items(&servers);
        let ready = servers::ready_ids(&servers);
        let main = self.main(&context, &servers, &items);
        if !matches!(main, Main::New) {
            self.new.replace(None);
        }
        t.fill();

        let narrow = context.app.narrow;
        // A narrow screen shows the meetings until one, or the form, is opened.
        let is_opened =
            context.param("list").is_none() && (context.param("new").is_some() || context.param("meeting").is_some());
        let back = || Target::page(PAGE).param("list", "1");
        let main_part = match &main {
            Main::Meeting(at) => {
                let topic = items.iter().find(|i| i.at == *at).map(|i| &*i.meeting.topic);
                if is_opened || !narrow {
                    let head = t.header(topic.unwrap_or_default());
                    if narrow {
                        head.back(back());
                    }
                }
                t.column([] as [NodeRef<'t>; 0])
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
        let around = Around {
            servers: &servers,
            errors: ready
                .iter()
                .filter_map(|m| Some((m.clone(), self.lists.latest(m).error?)))
                .collect(),
            all_read: ready.iter().all(|m| self.is_read(m)),
            open: match &main {
                Main::Meeting(at) => Some(at),
                _ => None,
            },
            now: now() as i64,
            utc_offset: context.app.utc_offset,
        };
        let main_part = t.scroll(main_part, None).key("main");
        t.split(main_part, side(t, &items, &around))
            .side_first()
            .side_width(SIDE)
            .narrow(if is_opened {
                SplitNarrow::MainOnly
            } else {
                SplitNarrow::SideOnly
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
        }
    }

    pub async fn handle(&self, event: UiEvent, screen: Screen) -> Result<(), PluginError> {
        // Not borrowed while the meeting is started: the page is drawn meanwhile.
        let Some(form) = self.new.borrow().clone() else {
            return Ok(());
        };
        let servers = servers::all();
        let machine = self.place(&servers).server.map(|s| s.machine.id.clone());
        form.handle(event, machine, &screen).await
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
        let wait = meetings::until_tomorrow(now() as i64, context.get().app.utc_offset);
        if over.unless_stopped(sleep(wait)).await.is_none() {
            return;
        }
        gasho_plugin::invalidate(&instance);
    }
}
