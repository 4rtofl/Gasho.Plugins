// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! One at a time, across `.await`, in the order they came: reading the folder, choosing the repositories, the work in a
//! worktree.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::future::poll_fn;
use std::rc::Rc;
use std::task::{Poll, Waker};

#[derive(Default)]
struct Line {
    next: u64,
    /// Those that hold it (the first) or wait for it, by when they came.
    turns: BTreeMap<u64, Option<Waker>>,
}

/// Clones are the same one.
#[derive(Clone, Default)]
pub struct Lock(Rc<RefCell<Line>>);

/// A place in the line of a [`Lock`], until it is dropped.
pub struct Turn {
    line: Rc<RefCell<Line>>,
    n: u64,
}

impl Lock {
    /// The next place in the line. It is taken now, and may be waited for later ([`Turn::come`]).
    pub fn turn(&self) -> Turn {
        let mut line = self.0.borrow_mut();
        line.next += 1;
        let n = line.next;
        line.turns.insert(n, None);
        Turn {
            line: self.0.clone(),
            n,
        }
    }

    /// Held until what it gives is dropped.
    pub async fn lock(&self) -> Turn {
        let turn = self.turn();
        turn.come().await;
        turn
    }
}

impl Turn {
    /// Waits until those before it are gone.
    pub async fn come(&self) {
        poll_fn(|cx| {
            let turns = &mut self.line.borrow_mut().turns;
            if turns.keys().next() == Some(&self.n) {
                return Poll::Ready(());
            }
            turns.insert(self.n, Some(cx.waker().clone()));
            Poll::Pending
        })
        .await;
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let next = {
            let turns = &mut self.line.borrow_mut().turns;
            turns.remove(&self.n);
            turns.values_mut().next().and_then(Option::take)
        };
        if let Some(waker) = next {
            waker.wake();
        }
    }
}
