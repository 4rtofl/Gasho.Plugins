// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What an item's screen takes from the news of its worktree tab. What it showed counts no more ([`crate::seen`]); and
//! while somebody looks at it, its tab has no number, also not of what came since it was read.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use super::model::{Item, News};
use super::reads;
use crate::news::Marks;
use crate::seen;

/// owner/name#number ([`seen::key`]).
type Key = String;

gasho_plugin::part_static! {
    /// How many screens that somebody sees show each item.
    static OPEN: RefCell<BTreeMap<Key, usize>> = RefCell::default();
    /// The items with news when a tab of theirs was drawn last.
    static WITH_NEWS: RefCell<BTreeSet<Key>> = RefCell::default();
}

/// Somebody looks at the screen of an item, until it is dropped.
pub struct Open {
    repo: String,
    number: u32,
}

impl Open {
    pub fn new(repo: &str, number: u32) -> Self {
        OPEN.with(|all| *all.borrow_mut().entry(seen::key(repo, number)).or_default() += 1);
        redraw(repo, number);
        Self {
            repo: repo.into(),
            number,
        }
    }

    pub fn is_of(&self, item: Option<(&str, u32)>) -> bool {
        item == Some((&self.repo, self.number))
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        let key = seen::key(&self.repo, self.number);
        OPEN.with(|all| {
            let mut all = all.borrow_mut();
            match all.get_mut(&key) {
                Some(count) if *count > 1 => *count -= 1,
                _ => drop(all.remove(&key)),
            }
        });
        redraw(&self.repo, self.number);
    }
}

/// Has the tabs drawn again, when the one of this item has news.
fn redraw(repo: &str, number: u32) {
    if WITH_NEWS.with(|all| all.borrow().contains(&seen::key(repo, number))) {
        gasho_plugin::refresh();
    }
}

/// What its tab shows of the news it has.
pub fn on_tab(repo: &str, number: u32, news: Option<News>) -> Option<News> {
    let news = news.filter(|n| n.count() > 0);
    let key = seen::key(repo, number);
    let is_open = OPEN.with(|all| all.borrow().contains_key(&key));
    WITH_NEWS.with(|all| match news {
        Some(_) => all.borrow_mut().insert(key),
        None => all.borrow_mut().remove(&key),
    });
    news.filter(|_| !is_open)
}

/// A screen shows the item as it was just read.
pub fn seen(repo: &str, item: &Item) {
    let marks = Marks::latest_of(
        item.comments.iter().map(|c| &*c.created_at),
        item.reviews.iter().map(|r| &*r.submitted_at),
        item.checks_finished_at.iter().map(String::as_str),
    );
    let key = seen::key(repo, item.number);
    if seen::mark(&key, &marks, gasho_plugin::time::now()) {
        reads::news_seen(repo, item.number);
        redraw(repo, item.number);
    }
}
