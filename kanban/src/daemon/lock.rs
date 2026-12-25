// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! One at a time, across `.await`: reading the folder, choosing the repositories.

use std::cell::RefCell;
use std::future::poll_fn;
use std::rc::Rc;
use std::task::{Poll, Waker};

#[derive(Default)]
struct Held {
    held: bool,
    waiting: Vec<Waker>,
}

/// Clones are the same one.
#[derive(Clone, Default)]
pub struct Lock(Rc<RefCell<Held>>);

/// Held until it is dropped.
pub struct Guard(Lock);

impl Lock {
    pub async fn lock(&self) -> Guard {
        poll_fn(|cx| {
            let mut held = self.0.borrow_mut();
            if held.held {
                held.waiting.push(cx.waker().clone());
                return Poll::Pending;
            }
            held.held = true;
            Poll::Ready(())
        })
        .await;
        Guard(self.clone())
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        let waiting = {
            let mut held = self.0.0.borrow_mut();
            held.held = false;
            std::mem::take(&mut held.waiting)
        };
        waiting.into_iter().for_each(Waker::wake);
    }
}
