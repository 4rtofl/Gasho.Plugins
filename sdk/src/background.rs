// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The work a part started ([`crate::spawn`]), run beside its `run` for as long as the part runs.
//!
//! wit-bindgen's spawn_local belongs to the export that calls it: it panics in one that is not async (a view's `new`,
//! `update`, `render` or end, `changed`, `contributions`), and the host may stop what it started with that export. So
//! `spawn` only puts the work in a queue, and the export `run`, which every host calls once after `init`, takes it from
//! there and goes on after the plugin's own `run` returned.

use std::cell::{Cell, RefCell};
use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::task::{Poll, Waker};

use futures_util::stream::{FuturesUnordered, StreamExt};

use crate::tasks::Stop;

pub(crate) type Task = Pin<Box<dyn Future<Output = ()>>>;

#[derive(Default)]
struct Background {
    queue: RefCell<Vec<Task>>,
    /// Of [`serve`], where it waits for more.
    waker: Cell<Option<Waker>>,
    stop: Stop,
}

crate::part_static! {
    static BACKGROUND: Background = Background::default();
}

/// Starts `task`, from anywhere in the part. Nothing starts once the part is stopped.
pub(crate) fn push(task: Task) {
    let waker = BACKGROUND.with(|b| {
        if b.stop.is_stopped() {
            return None;
        }
        b.queue.borrow_mut().push(task);
        b.waker.take()
    });
    if let Some(waker) = waker {
        waker.wake();
    }
}

/// Runs what [`push`] was given, until the part is stopped: what is under way is dropped here then, in an async export,
/// as the host wants it.
async fn serve() {
    let stop = BACKGROUND.with(|b| b.stop.clone());
    let mut tasks = FuturesUnordered::new();
    let work = poll_fn(|cx| {
        loop {
            // Before the queue is read: what is pushed from now on wakes this.
            BACKGROUND.with(|b| b.waker.set(Some(cx.waker().clone())));
            tasks.extend(BACKGROUND.with(|b| b.queue.take()));
            // One that ended may have started others; so may one that waits.
            let ended = matches!(tasks.poll_next_unpin(cx), Poll::Ready(Some(())));
            if !ended && BACKGROUND.with(|b| b.queue.borrow().is_empty()) {
                return Poll::<()>::Pending;
            }
        }
    });
    stop.unless_stopped(work).await;
}

/// The export `run`: the plugin's own, `part`, beside what it starts.
#[cfg(any(feature = "daemon", feature = "hub", feature = "app"))]
pub(crate) async fn beside<T>(part: impl Future<Output = T>) -> T {
    // It goes on after `part` returned. Dropping the handle leaves it running.
    drop(wit_bindgen::spawn_local(serve()));
    part.await
}

/// The end of the export `stop`.
#[cfg(any(feature = "daemon", feature = "hub", feature = "app"))]
pub(crate) fn stop() {
    BACKGROUND.with(|b| b.stop.stop());
}

#[cfg(all(test, any(feature = "daemon", feature = "hub", feature = "app")))]
mod tests {
    use std::pin::pin;
    use std::rc::Rc;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::task::{Context, Wake};

    use super::*;

    #[derive(Default)]
    struct Woken(AtomicBool);

    impl Wake for Woken {
        fn wake(self: Arc<Self>) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    // As in a component: no fake host.
    #[test]
    fn what_is_started_anywhere_runs_beside_run_and_ends_when_the_part_is_stopped() {
        let done = Rc::new(RefCell::new(Vec::new()));
        let note = |what: &'static str| {
            let done = done.clone();
            async move { done.borrow_mut().push(what) }
        };
        // Before run: in init, or in a view made first.
        crate::spawn(note("before"));
        assert!(done.borrow().is_empty());

        let woken = Arc::new(Woken::default());
        let waker = Waker::from(woken.clone());
        let mut serve = pin!(serve());
        let mut poll = || {
            woken.0.store(false, Ordering::Relaxed);
            serve.as_mut().poll(&mut Context::from_waker(&waker))
        };
        assert!(poll().is_pending());
        assert_eq!(done.take(), ["before"]);

        // From a function that waits for nothing, while run sleeps.
        let inner = note("inner");
        crate::spawn(async move { crate::spawn(inner) });
        assert!(woken.0.load(Ordering::Relaxed));
        assert!(poll().is_pending());
        assert_eq!(done.take(), ["inner"]);

        struct Dropped(Rc<RefCell<Vec<&'static str>>>);
        impl Drop for Dropped {
            fn drop(&mut self) {
                self.0.borrow_mut().push("dropped");
            }
        }
        let dropped = Dropped(done.clone());
        crate::spawn(async move {
            let _dropped = dropped;
            std::future::pending::<()>().await;
        });
        assert!(poll().is_pending());
        stop();
        // Not in stop itself, but where the part waits.
        assert!(done.borrow().is_empty() && woken.0.load(Ordering::Relaxed));
        assert!(poll().is_ready());
        assert_eq!(done.take(), ["dropped"]);
        crate::spawn(note("after"));
        assert!(done.borrow().is_empty());
    }
}
