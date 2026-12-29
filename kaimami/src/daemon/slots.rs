// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The turns of the copies: how many run at a time (README.md「同時に覗いたとき」).

use std::cell::RefCell;
use std::rc::Rc;

use gasho_plugin::tasks::Stop;

/// The copies that run at a time: of one session, and in all. Not a setting.
const OF_SESSION: usize = 2;
const IN_ALL: usize = 4;

#[derive(Default)]
pub struct Slots(RefCell<State>);

#[derive(Default)]
struct State {
    next: u64,
    /// The sessions of the copies that run.
    running: Vec<String>,
    queue: Vec<Queued>,
}

struct Queued {
    id: u64,
    session: String,
    turn: Stop,
}

impl State {
    fn fits(&self, session: &str) -> bool {
        let of_session = self.running.iter().filter(|s| *s == session).count();
        self.running.len() < IN_ALL && of_session < OF_SESSION
    }
}

/// The place of a copy, running or in the queue, until it is dropped.
pub struct Place {
    slots: Rc<Slots>,
    id: u64,
    session: String,
    /// Told when its turn comes.
    pub turn: Stop,
}

impl Slots {
    /// A place for a copy of `session`: its turn is now when there is room.
    pub fn place(self: &Rc<Self>, session: &str) -> Place {
        let mut s = self.0.borrow_mut();
        s.next += 1;
        let (id, session, turn) = (s.next, session.to_owned(), Stop::new());
        if s.fits(&session) {
            s.running.push(session.clone());
            turn.stop();
        } else {
            s.queue.push(Queued {
                id,
                session: session.clone(),
                turn: turn.clone(),
            });
        }
        Place {
            slots: self.clone(),
            id,
            session,
            turn,
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut s = self.slots.0.borrow_mut();
        if !self.turn.is_stopped() {
            s.queue.retain(|q| q.id != self.id);
            return;
        }
        if let Some(at) = s.running.iter().position(|r| *r == self.session) {
            s.running.swap_remove(at);
        }
        // The first that fit now, in the order they came.
        while let Some(at) = s.queue.iter().position(|q| s.fits(&q.session)) {
            let next = s.queue.remove(at);
            s.running.push(next.session);
            next.turn.stop();
        }
    }
}
