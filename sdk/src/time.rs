// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The time of day, and waiting. With the fake host ([`crate::testing::FakeHost`]), both go by its clock, which only the
//! test moves ([`FakeHost::advance`], [`FakeHost::run_until`]).

use std::collections::BTreeMap;
use std::future::{Future, poll_fn};
use std::pin::{Pin, pin};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, SystemTime};

#[cfg(feature = "app")]
use crate::bindings::app::wasi::clocks::monotonic_clock;
#[cfg(feature = "daemon")]
use crate::bindings::daemon::wasi::clocks::monotonic_clock;
#[cfg(feature = "hub")]
use crate::bindings::hub::wasi::clocks::monotonic_clock;
use crate::testing::{FakeHost, current};

/// Now, in milliseconds since the Unix epoch (JavaScript's `Date.now()`; WIT types.timestamp).
pub fn now() -> u64 {
    let since_epoch = match current() {
        Some(f) => return now_of(&f),
        None => SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default(),
    };
    millis(since_epoch)
}

/// Now, by the clock of `host`.
pub(crate) fn now_of(host: &FakeHost) -> u64 {
    millis(host.0.borrow().clock.now)
}

fn millis(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

/// Waits for `duration`. The part's other work goes on.
pub async fn sleep(duration: Duration) {
    match current() {
        Some(f) => FakeSleep::new(f, duration).await,
        #[cfg(any(feature = "daemon", feature = "hub", feature = "app"))]
        None => monotonic_clock::wait_for(u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX)).await,
        #[cfg(not(any(feature = "daemon", feature = "hub", feature = "app")))]
        None => panic!("gasho-plugin: sleep needs a world: one of the features daemon, hub and app"),
    }
}

/// What [`with_timeout`] waited for took too long.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimedOut;

impl std::fmt::Display for TimedOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("timed out")
    }
}

impl std::error::Error for TimedOut {}

/// What `future` gives, when it does within `limit`; it is dropped, and so stopped, when it does not.
///
/// A command has its own limit, which stops all it started (`RunOptions::timeout_ms`): use that for `process::run`.
pub async fn with_timeout<F: Future>(limit: Duration, future: F) -> Result<F::Output, TimedOut> {
    let mut future = pin!(future);
    let mut late = pin!(sleep(limit));
    poll_fn(|cx| match future.as_mut().poll(cx) {
        Poll::Ready(out) => Poll::Ready(Ok(out)),
        Poll::Pending => late.as_mut().poll(cx).map(|()| Err(TimedOut)),
    })
    .await
}

/// The fake host's clock.
pub(crate) struct Clock {
    /// Since the Unix epoch.
    now: Duration,
    next: u64,
    /// What waits for it, by number: until when, and whom to wake.
    waits: BTreeMap<u64, (Duration, Waker)>,
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            // 2026-01-01T00:00:00Z
            now: Duration::from_secs(1_767_225_600),
            next: 0,
            waits: BTreeMap::new(),
        }
    }
}

impl FakeHost {
    /// Sets the clock ([`now`]) to `ms` since the Unix epoch: 2026-01-01T00:00:00Z until then. What waits goes on with
    /// the next [`FakeHost::advance`] or [`FakeHost::run_tasks`].
    pub fn now(&self, ms: u64) -> &Self {
        self.0.borrow_mut().clock.now = Duration::from_millis(ms);
        self.wake_due();
        self
    }

    /// Moves the clock on by `duration`. What waits for it ([`sleep`], [`with_timeout`]) goes on in the order of time,
    /// each at its own: the tasks the plugin started ([`crate::spawn`]), what the test started ([`FakeHost::start`]) and
    /// the scripts of commands. Called from an answer (`on_run`, …), it moves the clock alone, and what waits goes on
    /// after the answer.
    pub fn advance(&self, duration: Duration) {
        let until = self.0.borrow().clock.now.saturating_add(duration);
        if !self.is_polling() {
            self.turn();
            while self.go_to_next_wait(until) {
                self.turn();
            }
        }
        {
            let clock = &mut self.0.borrow_mut().clock;
            clock.now = clock.now.max(until);
        }
        self.wake_due();
        if !self.is_polling() {
            self.turn();
        }
    }

    /// Moves the clock to the first of what waits for it, when that is not after `until`.
    pub(crate) fn go_to_next_wait(&self, until: Duration) -> bool {
        {
            let clock = &mut self.0.borrow_mut().clock;
            match clock.waits.values().map(|(at, _)| *at).min() {
                Some(at) if at <= until => clock.now = clock.now.max(at),
                _ => return false,
            }
        }
        self.wake_due();
        true
    }

    fn wake_due(&self) {
        let due: Vec<Waker> = {
            let clock = &mut self.0.borrow_mut().clock;
            let now = clock.now;
            clock
                .waits
                .extract_if(.., |_, (at, _)| *at <= now)
                .map(|(_, (_, w))| w)
                .collect()
        };
        due.iter().for_each(Waker::wake_by_ref);
    }
}

/// [`sleep`], by the fake host's clock.
struct FakeSleep {
    host: FakeHost,
    until: Duration,
    id: u64,
}

impl FakeSleep {
    fn new(host: FakeHost, duration: Duration) -> Self {
        let (until, id) = {
            let clock = &mut host.0.borrow_mut().clock;
            clock.next += 1;
            (clock.now.saturating_add(duration), clock.next)
        };
        Self { host, until, id }
    }
}

impl Future for FakeSleep {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let clock = &mut self.host.0.borrow_mut().clock;
        if clock.now >= self.until {
            return Poll::Ready(());
        }
        clock.waits.insert(self.id, (self.until, cx.waker().clone()));
        Poll::Pending
    }
}

impl Drop for FakeSleep {
    fn drop(&mut self) {
        self.host.0.borrow_mut().clock.waits.remove(&self.id);
    }
}
