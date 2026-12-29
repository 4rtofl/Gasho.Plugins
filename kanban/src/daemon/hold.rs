// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The board while Claude works on the board plugins (chats.rs): from a message sent till its session's turn ends, the
//! board plugins, what their `fetch` gave and their errors stay as they were when the work began, so that a file saved
//! half written neither moves a card nor shows an error. Then they are read again, and the cards move once. The
//! worktrees, the pull requests and the sessions go on as they are.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::time::{now, sleep};
use serde_json::Value;

use crate::card::{Cards, Problem, RepoError};
use crate::daemon::folder::{self, Plugins};
use crate::daemon::{chats, reader};

/// A message sent shows as work a moment later (Claude Code's hooks): the board waits that long (ms) for it.
const SENT_MS: u64 = 20_000;
/// The longest a message takes on its way: a session is started, once the person said whether to trust the folder.
const SENDING_MS: u64 = 3 * 60_000;
/// Once the work ended, the board waits that long (ms) at most for the reading that runs the new `fetch`.
const READING_MS: u64 = 10_000;
/// How often it is seen to while something is held, when no one asks for the board.
const LOOK: Duration = Duration::from_secs(10);

/// The board plugins as they were when the work began.
pub struct Held {
    pub version: String,
    pub plugins: Plugins,
    pub problems: Vec<Problem>,
    watched: Vec<String>,
    errors: Vec<RepoError>,
    /// By the primary checkout: the board plugin chosen, and what its `fetch` gave.
    repos: HashMap<String, (Option<String>, Option<Rc<Value>>)>,
}

impl Held {
    /// The board plugin of the repository of `primary`, and what its `fetch` gave; none for one watched since.
    pub fn of(&self, primary: &str) -> Option<&(Option<String>, Option<Rc<Value>>)> {
        self.repos.get(primary)
    }

    /// Puts back in `cards` what is not a card's.
    pub fn tell(&self, cards: &mut Cards) {
        cards.version = self.version.clone();
        cards.problems = self.problems.clone();
        let before = self.errors.iter().filter(|e| cards.watched.contains(&e.path));
        let before: Vec<RepoError> = before.cloned().collect();
        cards.errors.retain(|e| !self.watched.contains(&e.path));
        cards.errors.extend(before);
    }
}

/// A message on its way to the conversation of a board plugin, or sent.
struct Message {
    plugin: String,
    sent: bool,
    until: u64,
}

#[derive(Default)]
struct Hold {
    message: Option<Message>,
    held: Option<Rc<Held>>,
    /// The board plugin Claude works on, or did last.
    plugin: String,
    /// When the work ended.
    ended: Option<u64>,
    /// It is seen to (see_to).
    seen_to: bool,
}

gasho_plugin::part_static! {
    static HOLD: RefCell<Hold> = RefCell::default();
}

/// A message to `plugin` is on its way (its folder may still be to be made), or was `sent`.
pub fn wait(plugin: &str, sent: bool) {
    let until = now() + if sent { SENT_MS } else { SENDING_MS };
    let message = Message {
        plugin: plugin.into(),
        sent,
        until,
    };
    HOLD.with(|h| h.borrow_mut().message = Some(message));
    look();
}

/// The message to `plugin` did not go.
pub fn let_go(plugin: &str) {
    HOLD.with(|h| {
        let message = &mut h.borrow_mut().message;
        if message.as_ref().is_some_and(|m| m.plugin == plugin) {
            *message = None;
        }
    });
}

/// The board plugin Claude works on now.
fn working() -> Option<String> {
    let busy = chats::working();
    HOLD.with(|h| {
        let message = &mut h.borrow_mut().message;
        let over = |m: &Message| m.until <= now() || (m.sent && busy.as_ref() == Some(&m.plugin));
        if message.as_ref().is_some_and(over) {
            *message = None;
        }
        message.as_ref().map(|m| m.plugin.clone()).or(busy)
    })
}

fn board_plugins() -> Held {
    let (version, plugins, problems) = folder::now();
    let told = reader::told();
    let repos = reader::repos().into_iter().map(|(chosen, m)| {
        let name = reader::plugin_of(&chosen);
        let fetched = name.as_ref().and_then(|name| {
            let code = plugins.get(name)?.as_ref().ok()?;
            let hash = code.fetch.then_some(code.code.hash.as_str());
            reader::placing(&m.primary.path, name, hash)?.fetched
        });
        (m.primary.path.clone(), (name, fetched))
    });
    Held {
        repos: repos.collect(),
        version,
        plugins: plugins.clone(),
        problems,
        watched: told.watched,
        errors: told.errors,
    }
}

/// Whether the board plugins are kept as they were.
pub fn holds() -> bool {
    HOLD.with(|h| h.borrow().held.is_some())
}

/// Lets go of what is held once the work is over, also while no one looks at the board: the next work would hold what
/// was before this one.
async fn see_to() {
    loop {
        sleep(LOOK).await;
        crate::daemon::look().await;
        if look().is_none() {
            break;
        }
    }
    HOLD.with(|h| h.borrow_mut().seen_to = false);
}

/// The board plugin Claude works on, and the board plugins to place the cards with; none when nothing is held. The
/// folder was just looked at.
pub fn look() -> Option<(String, Rc<Held>)> {
    let working = working();
    let begun = (working.is_some() && !holds()).then(|| Rc::new(board_plugins()));
    let reading = reader::told().checking;
    let see = begun.is_some() && HOLD.with(|h| !std::mem::replace(&mut h.borrow_mut().seen_to, true));
    if see {
        gasho_plugin::spawn(see_to());
    }
    HOLD.with(|h| {
        let h = &mut *h.borrow_mut();
        h.held = begun.or(h.held.take());
        match working {
            Some(plugin) => (h.plugin, h.ended) = (plugin, None),
            None => {
                let ended = *h.ended.get_or_insert_with(now);
                if !reading || now().saturating_sub(ended) >= READING_MS {
                    (h.held, h.ended) = (None, None);
                }
            }
        }
        Some((h.plugin.clone(), h.held.clone()?))
    })
}
