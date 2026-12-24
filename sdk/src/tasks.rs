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

/// Declares what the part keeps for as long as it runs, for all its calls, as `thread_local!` is written and used.
///
/// `thread_local!` itself does not do it: on wasm32-wasip3, each call of an export (`run`, a method, a render) has
/// thread-locals of its own, so that what one keeps there the others do not see. In a test, on this machine's CPU, it is
/// `thread_local!`: each test has its own.
///
/// The first value is made at the first use, and waits for nothing (no file, no command). Hold no borrow of a
/// [`RefCell`] in it across an `.await`.
///
/// ```
/// use std::cell::RefCell;
///
/// gasho_plugin::part_static! {
///     static SEEN: RefCell<Vec<String>> = RefCell::default();
/// }
/// SEEN.with(|seen| seen.borrow_mut().push("a".into()));
/// assert_eq!(SEEN.with(|seen| seen.borrow().len()), 1);
/// ```
#[macro_export]
macro_rules! part_static {
    ($($(#[$attr:meta])* $vis:vis static $name:ident: $type:ty = $init:expr;)+) => {
        $(
            #[cfg(target_family = "wasm")]
            $(#[$attr])*
            $vis static $name: $crate::tasks::PartStatic<$type> = $crate::tasks::PartStatic::new(|| $init);
        )+
        #[cfg(not(target_family = "wasm"))]
        ::std::thread_local! {
            $($(#[$attr])* $vis static $name: $type = $init;)+
        }
    };
}

/// What [`crate::part_static!`] declares in a component.
#[doc(hidden)]
#[cfg(target_family = "wasm")]
pub struct PartStatic<T: 'static>(std::cell::LazyCell<T>);

// SAFETY: a component has no threads that run at the same time: its calls take turns, and only where they wait. wit-bindgen
// keeps its own state so too.
#[cfg(target_family = "wasm")]
unsafe impl<T> Sync for PartStatic<T> {}

#[cfg(target_family = "wasm")]
impl<T> PartStatic<T> {
    pub const fn new(init: fn() -> T) -> Self {
        Self(std::cell::LazyCell::new(init))
    }

    pub fn with<R>(&'static self, f: impl FnOnce(&T) -> R) -> R {
        f(&self.0)
    }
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
