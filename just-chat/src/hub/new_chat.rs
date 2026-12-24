// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The first screen of a new chat: a button for each agent, which starts a chat of it at once on the working server of
//! the settings; and that working server, with why a button cannot be pressed.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gasho_plugin::daemons::WorkingServer;
use gasho_plugin::tree::{Align, Gap, NodeRef, Target, Tone, Tree};
use serde_json::json;

use super::agents::{self, AGENTS, ChatAgent};
use super::chats::{self, ChatRef, LISTS, put};
use super::servers::{self, NO_SERVER};
use super::talk::{Opened, wait_for, words};
use super::{PAGE, talk};

/// Where a chat would be started.
pub struct Place<'s> {
    pub server: Option<&'s WorkingServer>,
    /// It is not known yet which one was chosen.
    pub is_reading: bool,
    /// The screen has no room for the buttons beside each other.
    pub is_narrow: bool,
}

pub struct NewChat {
    instance: String,
    /// The agent whose chat is being started.
    starting: Cell<Option<&'static str>>,
    error: RefCell<Option<String>>,
    /// The page shows it.
    pub is_shown: Cell<bool>,
}

impl NewChat {
    pub fn new(instance: &str) -> Self {
        Self {
            instance: instance.into(),
            starting: Cell::new(None),
            error: RefCell::default(),
            is_shown: Cell::new(true),
        }
    }

    /// The person started a chat here: it is starting, or why it did not start shows.
    pub fn is_used(&self) -> bool {
        self.starting.get().is_some() || self.error.borrow().is_some()
    }

    pub fn render<'t>(&self, t: &'t Tree, place: &Place<'_>) -> NodeRef<'t> {
        let head = t.empty("Just Chat").icon("message-circle").key("head");
        let Some(server) = place.server else {
            return t
                .column([head, t.text(NO_SERVER).muted().key("none")])
                .align(Align::Center);
        };
        let problem = servers::problem(server).filter(|_| !place.is_reading);
        let is_off = place.is_reading || problem.is_some();
        let of = |a: &ChatAgent| agents::problem(server, a.id).filter(|_| !is_off);
        let button = |a: &'static ChatAgent| {
            let is_starting = self.starting.get() == Some(a.id);
            let label = match is_starting {
                true => "起動しています…".into(),
                false => format!("{} でチャットを始める", a.start_name),
            };
            let why = problem.as_deref().or(of(a)).map(str::to_owned);
            let is_disabled = is_off || why.is_some() || self.starting.get().is_some();
            let button = t.button(label, "start").icon(a.id).key(a.id);
            let button = match why {
                Some(why) => button.tooltip(why),
                None => button,
            };
            button
                .when(is_disabled, NodeRef::disabled)
                .when(is_starting, NodeRef::busy)
        };
        let buttons = AGENTS.iter().map(button);
        let buttons = match place.is_narrow {
            true => t.column(buttons).align(Align::Center),
            false => t.row(buttons),
        };
        let small = |text: String| t.text(text).small().muted();
        let mut shown = vec![
            head,
            buttons.key("agents"),
            t.row([
                small(format!("{} で動きます ·", server.machine.name)),
                t.link_to("設定で変える", Target::gasho("settings")),
            ])
            .key("place"),
        ];
        if place.is_reading {
            shown.push(small("読み込み中…".into()).key("reading"));
        }
        let reasons: Vec<String> = match &problem {
            Some(why) => vec![why.clone()],
            None => AGENTS
                .iter()
                .filter_map(|a| Some(format!("{}：{}", a.start_name, of(a)?)))
                .collect(),
        };
        if !reasons.is_empty() {
            let lines = reasons.into_iter().map(small);
            shown.push(t.column(lines).align(Align::Center).gap(Gap::Small).key("reasons"));
        }
        if let Some(error) = &*self.error.borrow() {
            shown.push(t.text(&**error).tone(Tone::Danger).key("error"));
        }
        t.column(shown).align(Align::Center).gap(Gap::Large)
    }

    /// Starts a chat of the agent, which takes longer than an event may; it opens when the person still waits for it.
    pub fn start(self: Rc<Self>, machine: String, agent: &'static ChatAgent) {
        if self.starting.replace(Some(agent.id)).is_some() {
            return;
        }
        self.error.replace(None);
        gasho_plugin::invalidate(&self.instance);
        gasho_plugin::spawn(async move {
            let mut params = json!({ "agent": agent.id });
            if let Some(model) = agent.model {
                params["model"] = model.into();
            }
            let started = chats::call::<Opened>(&machine, "start", &params, Some("チャットを始める")).await;
            self.starting.set(None);
            match started {
                Ok(opened) => {
                    let at = ChatRef {
                        machine,
                        id: opened.chat.id.clone(),
                    };
                    wait_for(&at.machine, &opened.chat, &self.instance);
                    if let Some(warning) = opened.warning {
                        talk::warn(&at, warning);
                    }
                    put(&at.machine, opened.chat);
                    let screen = gasho_plugin::screen_of(&self.instance).filter(|_| self.is_shown.get());
                    if let Some(screen) = screen {
                        let params = at.params().map(|(n, v)| (n.to_owned(), v.to_owned()));
                        screen.open_page(PAGE, &params);
                    }
                }
                Err(e) => {
                    self.error.replace(Some(words(&e)));
                    LISTS.with(|l| l.reload(&machine));
                }
            }
            gasho_plugin::invalidate(&self.instance);
        });
    }
}
