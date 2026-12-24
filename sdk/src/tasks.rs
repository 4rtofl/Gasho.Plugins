// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Several waits at once, and stopping one from outside. A part runs on one thread, and its work takes turns where it
//! waits (`.await`): hold no borrow of a [`RefCell`] across one.
//!
//! [`crate::futures`] (the crate futures-util) has more: `future::join`, `future::join_all`, `future::select`, `stream`.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::future::{Future, poll_fn};
use std::pin::pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use futures_util::stream::{self, StreamExt};

/// Does `f` for every item, `limit` of them at a time: what each gave, in the order of the items. `f` is called for an
/// item only when its turn comes.
///
/// ```ignore
/// let views = map_concurrent(numbers, 8, |n| async move { github::read(["pr", "view", &n], options()).await }).await;
/// ```
pub async fn map_concurrent<T, F: Future>(
    items: impl IntoIterator<Item = T>,
    limit: usize,
    f: impl FnMut(T) -> F,
) -> Vec<F::Output> {
    let work = items
        .into_iter()
        .map(f)
        .enumerate()
        .map(|(n, one)| async move { (n, one.await) });
    let mut done: Vec<(usize, F::Output)> = stream::iter(work).buffer_unordered(limit.max(1)).collect().await;
    done.sort_unstable_by_key(|(n, _)| *n);
    done.into_iter().map(|(_, out)| out).collect()
}

#[derive(Default)]
struct Stopping {
    stopped: bool,
    next: u64,
    waiting: BTreeMap<u64, Waker>,
}

/// Tells work to stop from outside it (JavaScript's AbortController): clones are the same one. The work waits with
/// [`Stop::unless_stopped`].
#[derive(Clone, Default)]
pub struct Stop(Rc<RefCell<Stopping>>);

impl Stop {
    pub fn new() -> Self {
        Self::default()
    }

    /// Stops the work, now and from now on. It may be called anywhere, `changed` too: the work itself ends where it
    /// waits.
    pub fn stop(&self) {
        let waiting = {
            let mut s = self.0.borrow_mut();
            s.stopped = true;
            std::mem::take(&mut s.waiting)
        };
        waiting.values().for_each(Waker::wake_by_ref);
    }

    pub fn is_stopped(&self) -> bool {
        self.0.borrow().stopped
    }

    /// Waits until it is stopped.
    pub async fn stopped(&self) {
        let id = {
            let mut s = self.0.borrow_mut();
            s.next += 1;
            s.next
        };
        let waiting = Waiting { stop: self, id };
        poll_fn(|cx| waiting.poll(cx)).await;
    }

    /// What `future` gives; none when it is stopped first: `future` is dropped then, and so stopped.
    pub async fn unless_stopped<F: Future>(&self, future: F) -> Option<F::Output> {
        let mut stopped = pin!(self.stopped());
        let mut future = pin!(future);
        poll_fn(|cx| match stopped.as_mut().poll(cx) {
            Poll::Ready(()) => Poll::Ready(None),
            Poll::Pending => future.as_mut().poll(cx).map(Some),
        })
        .await
    }
}

/// One that waits for a [`Stop`], until it is dropped.
struct Waiting<'a> {
    stop: &'a Stop,
    id: u64,
}

impl Waiting<'_> {
    fn poll(&self, cx: &mut Context<'_>) -> Poll<()> {
        let mut s = self.stop.0.borrow_mut();
        if s.stopped {
            return Poll::Ready(());
        }
        s.waiting.insert(self.id, cx.waker().clone());
        Poll::Pending
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.stop.0.borrow_mut().waiting.remove(&self.id);
    }
}
