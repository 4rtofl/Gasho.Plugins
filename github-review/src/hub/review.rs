// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The review page: what it shows is in page.rs, the dialog that chooses the repositories in repos.rs.

use std::cell::RefCell;
use std::rc::Rc;

use gasho_plugin::reads::WatchAll;
use gasho_plugin::text::js_head;
use gasho_plugin::tree::{EventValue, FieldValue, NodeRef, Tree, UiEvent};
use gasho_plugin::view::{Context, Screen, View, ViewContext};
use gasho_plugin::{PluginError, daemons, js};

use crate::hub::actions;
use crate::hub::batch::Batch;
use crate::hub::listing::{Item, Listing, MAX_QUERY};
use crate::hub::lists::{DEFAULT_QUERY, Key, LISTS, source};
use crate::hub::page::{self, Page};
use crate::hub::questions;
use crate::hub::repos::{self, Repos};
use crate::hub::servers::{Servers, WhyNone};
use crate::hub::templates;
use crate::hub::told::{self, Board, Told};
use crate::hub::work::WORK;

/// The id of the page, in gasho-plugin.json.
pub const ID: &str = "review";

/// The name the search words are kept under in the app.
const KEPT_QUERY: &str = "query";

pub struct Review(Rc<Shown>);

struct Shown {
    instance: String,
    context: Context,
    lists: WatchAll<Key, Listing>,
    why_none: WhyNone,
    /// The dialog that chooses the repositories, while it is open.
    repos: RefCell<Option<Rc<Repos>>>,
    batch: Batch,
}

/// The search words: the page's argument `q`, so that a link and the way back keep them; or, opened without it, those
/// searched for last in this app.
fn query_of(context: &ViewContext) -> String {
    context.param(page::QUERY).unwrap_or_else(|| kept_query(context))
}

/// The search words of the review page in this app, for the panel beside it.
pub fn kept_query(context: &ViewContext) -> String {
    context.app.kept(KEPT_QUERY).unwrap_or_else(|| DEFAULT_QUERY.into())
}

fn keys(context: &Context) -> Vec<Key> {
    let query = query_of(&context.get());
    let ready = Servers::now().ready;
    ready.into_iter().map(|s| (query.clone(), s.id)).collect()
}

impl Shown {
    fn look(&self) {
        self.lists.update(&self.context, keys(&self.context));
        self.why_none.update(&self.context);
    }

    fn draw_again(&self) {
        gasho_plugin::invalidate(&self.instance);
    }

    /// The dialog's repositories are asked of the working servers that are there now.
    fn ask_repos(&self) {
        let Some(open) = self.repos.borrow().clone() else {
            return;
        };
        let instance = self.instance.clone();
        open.ask(&Servers::now().ready, move || gasho_plugin::invalidate(&instance));
    }

    /// What there is to show now.
    fn page(&self) -> Page {
        let context = self.context.get();
        let query = query_of(&context);
        let servers = Servers::now();
        Page {
            sources: servers.ready.iter().map(|s| source(s, &query)).collect(),
            servers,
            sessions: daemons::sessions(),
            templates: templates::now(),
            query,
            now: gasho_plugin::time::now() as i64,
            utc_offset: context.app.utc_offset,
            narrow: context.app.narrow,
        }
    }

    fn item(&self, url: &str) -> Option<Item> {
        let page = self.page().items();
        let below = page.groups.into_iter().flat_map(|g| g.items);
        page.requested.into_iter().chain(below).find(|i| i.pr.url == url)
    }

    fn search(&self, words: &str, screen: &Screen) {
        let words = js_head(js::trim(words), MAX_QUERY);
        if words != query_of(&self.context.get()) {
            screen.keep(KEPT_QUERY, Some(&words));
            screen.replace_page(ID, &[(page::QUERY.into(), words)]);
        }
    }
}

impl Told for Shown {
    fn changed(&self, what: &str) {
        match what {
            "machines" => {
                self.look();
                self.ask_repos();
                self.draw_again();
            }
            // Where a review is goes by the sessions at work.
            "sessions" | "settings" | WORK => self.draw_again(),
            _ => {}
        }
    }

    fn board(&self) -> Option<Board> {
        Some(Board {
            instance: self.instance.clone(),
            is_page: true,
        })
    }
}

impl View for Review {
    fn new(instance: String, context: Context) -> Self {
        let lists = LISTS.with(|r| r.watch_all(&instance, &context, keys(&context)));
        let shown = Rc::new(Shown {
            why_none: WhyNone::new(&instance, &context),
            instance,
            context,
            lists,
            repos: RefCell::default(),
            batch: Batch::default(),
        });
        told::add(&shown);
        Self(shown)
    }

    fn update(&self, _before: &ViewContext) {
        self.0.look();
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let page = self.0.page();
        let shown = page.draw(t);
        let repos = self.0.repos.borrow();
        let dialog = repos.as_ref().map(|r| r.draw(t, &page.servers.ready));
        // The last one shows: a question goes before what the person is choosing.
        let parts = [
            Some(shown),
            dialog,
            self.0.batch.draw(t),
            questions::draw(t, &page.sessions),
        ];
        t.column(parts.into_iter().flatten())
    }

    async fn handle(&self, event: UiEvent, screen: Screen) -> Result<(), PluginError> {
        let shown = &self.0;
        let requested = || shown.page().items().requested;
        if questions::handle(&event)
            || shown.batch.handle(&event, &shown.instance, requested)
            || actions::handle(&event, &shown.instance, &screen, |url| shown.item(url))
        {
            return Ok(());
        }
        let open = shown.repos.borrow().clone();
        match (event.action.as_str(), event.value) {
            (page::SEARCH, EventValue::Form(fields)) => {
                let words = fields.into_iter().find_map(|(name, value)| match value {
                    FieldValue::Text(words) if name == page::QUERY => Some(words),
                    _ => None,
                });
                shown.search(&words.unwrap_or_default(), &screen);
            }
            (page::REFRESH, _) => shown.lists.reload(),
            (page::CHOOSE, _) => {
                shown.repos.replace(Some(Rc::default()));
                shown.ask_repos();
                shown.draw_again();
            }
            (repos::CLOSE, _) => {
                shown.repos.replace(None);
                shown.draw_again();
            }
            (repos::NARROW, EventValue::Text(words)) => {
                if let Some(open) = open {
                    open.narrow(words);
                    shown.draw_again();
                }
            }
            (repos::TICK, EventValue::Flag(on)) => {
                if let (Some(open), Some(key)) = (open, event.key) {
                    open.tick(&key, on);
                    shown.draw_again();
                }
            }
            (repos::SAVE, _) => {
                if let Some(open) = open.filter(|o| !o.is_saving()) {
                    save(Rc::clone(shown), open);
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// Saves what the dialog `open` chose, and closes it when all is saved. It may take longer than a handle does.
fn save(shown: Rc<Shown>, open: Rc<Repos>) {
    gasho_plugin::spawn(async move {
        let saved = open.save(&Servers::now().ready, || shown.draw_again()).await;
        let is_open = shown.repos.borrow().as_ref().is_some_and(|r| Rc::ptr_eq(r, &open));
        if saved && is_open {
            shown.repos.replace(None);
            shown.draw_again();
        }
    });
}
