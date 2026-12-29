// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Waiting for each other, across `.await` and across calls.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::future::poll_fn;
use std::rc::Rc;
use std::task::{Poll, Waker};

/// What several wait for: the first value given goes to all of them. Clones are the same one.
pub struct Shared<T>(Rc<RefCell<(Option<T>, Vec<Waker>)>>);

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> Default for Shared<T> {
    fn default() -> Self {
        Self(Rc::new(RefCell::new((None, Vec::new()))))
    }
}

impl<T: Clone> Shared<T> {
    pub fn give(&self, value: T) {
        let waiting = {
            let mut s = self.0.borrow_mut();
            s.0.get_or_insert(value);
            std::mem::take(&mut s.1)
        };
        waiting.into_iter().for_each(Waker::wake);
    }

    pub async fn get(&self) -> T {
        poll_fn(|cx| {
            let (value, waiting) = &mut *self.0.borrow_mut();
            if let Some(value) = value {
                return Poll::Ready(value.clone());
            }
            if !waiting.iter().any(|w| w.will_wake(cx.waker())) {
                waiting.push(cx.waker().clone());
            }
            Poll::Pending
        })
        .await
    }
}

/// One at a time, in the order they came.
#[derive(Default)]
pub struct Turns(Rc<RefCell<Line>>);

#[derive(Default)]
struct Line {
    next: u64,
    waiting: VecDeque<(u64, Option<Waker>)>,
}

/// A place in the line, until it is dropped: whether its turn came or not.
pub struct Turn {
    line: Rc<RefCell<Line>>,
    id: u64,
}

impl Turns {
    /// Takes the last place in the line now; its turn has come once [`Turn::come`] ends.
    pub fn enter(&self) -> Turn {
        let mut line = self.0.borrow_mut();
        line.next += 1;
        let id = line.next;
        line.waiting.push_back((id, None));
        Turn {
            line: self.0.clone(),
            id,
        }
    }
}

impl Turn {
    pub async fn come(&self) {
        poll_fn(|cx| {
            let mut line = self.line.borrow_mut();
            if line.waiting.front().is_some_and(|(id, _)| *id == self.id) {
                return Poll::Ready(());
            }
            if let Some((_, waker)) = line.waiting.iter_mut().find(|(id, _)| *id == self.id) {
                *waker = Some(cx.waker().clone());
            }
            Poll::Pending
        })
        .await;
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let next = {
            let mut line = self.line.borrow_mut();
            line.waiting.retain(|(id, _)| *id != self.id);
            line.waiting.front_mut().and_then(|(_, waker)| waker.take())
        };
        if let Some(waker) = next {
            waker.wake();
        }
    }
}
