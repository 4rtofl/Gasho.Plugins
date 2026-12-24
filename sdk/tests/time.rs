// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Waiting and the time of day (time), and several waits at once (tasks), on the fake host's clock: no test here waits.

use std::cell::{Cell, RefCell};
use std::future::pending;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gasho_plugin::tasks::{Stop, map_concurrent};
use gasho_plugin::testing::{FakeHost, block_on};
use gasho_plugin::time::{self, TimedOut, sleep, with_timeout};

const MINUTE: Duration = Duration::from_secs(60);

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

#[test]
fn a_wait_ends_only_when_the_clock_is_moved() {
    let real = Instant::now();
    let host = FakeHost::new();
    host.now(1_000_000);
    let waited = host.start(async {
        sleep(MINUTE).await;
        time::now()
    });
    assert!(!waited.is_done());
    host.advance(Duration::from_millis(59_999));
    assert!(!waited.is_done());
    host.advance(Duration::from_millis(1));
    assert!(waited.is_done());
    assert_eq!(waited.take(), Some(1_060_000));
    assert!(real.elapsed() < secs(10), "it waited for real");
}

#[test]
fn what_is_due_goes_on_in_the_order_of_time() {
    let host = FakeHost::new();
    host.now(0);
    let seen: Rc<RefCell<Vec<(&str, u64)>>> = Rc::default();
    for (name, first, then) in [("a", 30, 30), ("b", 10, 25), ("c", 20, 60)] {
        let seen = seen.clone();
        gasho_plugin::spawn(async move {
            sleep(secs(first)).await;
            seen.borrow_mut().push((name, time::now()));
            sleep(secs(then)).await;
            seen.borrow_mut().push((name, time::now()));
        });
    }
    host.run_tasks();
    assert_eq!(host.pending_tasks(), 3, "they wait");
    host.advance(MINUTE);
    assert_eq!(
        *seen.borrow(),
        [
            ("b", 10_000),
            ("c", 20_000),
            ("a", 30_000),
            ("b", 35_000),
            ("a", 60_000)
        ]
    );
    assert_eq!(time::now(), 60_000);
    assert_eq!(host.pending_tasks(), 1);
    host.advance(MINUTE);
    assert_eq!(seen.borrow().last(), Some(&("c", 80_000)));
    assert_eq!(host.pending_tasks(), 0);
}

#[test]
fn a_loop_runs_once_a_period() {
    let host = FakeHost::new();
    let runs = Rc::new(Cell::new(0));
    let counted = runs.clone();
    host.start(async move {
        loop {
            counted.set(counted.get() + 1);
            sleep(secs(30)).await;
        }
    });
    assert_eq!(runs.get(), 1);
    host.advance(secs(95));
    assert_eq!(runs.get(), 4);
}

#[test]
fn run_until_moves_the_clock_by_itself() {
    let host = FakeHost::new();
    host.now(0);
    let out = host.run_until(async {
        for _ in 0..3 {
            sleep(MINUTE).await;
        }
        time::now()
    });
    assert_eq!(out, 180_000);
}

#[test]
#[should_panic(expected = "FakeHost::advance")]
fn block_on_does_not_move_the_clock() {
    let _host = FakeHost::new();
    block_on(sleep(secs(1)));
}

#[test]
fn a_limit_of_time_ends_what_takes_longer() {
    let host = FakeHost::new();
    host.now(0);
    assert_eq!(block_on(with_timeout(secs(1), async { 7 })), Ok(7));
    let dropped = Rc::new(Cell::new(false));
    struct Drops(Rc<Cell<bool>>);
    impl Drop for Drops {
        fn drop(&mut self) {
            self.0.set(true);
        }
    }
    let held = Drops(dropped.clone());
    let out = host.run_until(with_timeout(secs(5), async move {
        let _held = held;
        pending::<()>().await;
    }));
    assert_eq!(out, Err(TimedOut));
    assert!(dropped.get(), "what took too long is dropped");
    assert_eq!(time::now(), 5_000);
}

#[test]
fn as_many_at_once_as_the_limit_and_in_the_order_given() {
    let host = FakeHost::new();
    host.now(0);
    let running = Rc::new(Cell::new(0));
    let most = Rc::new(Cell::new(0));
    let out = host.run_until(map_concurrent(0..20_u64, 8, |n| {
        let (running, most) = (running.clone(), most.clone());
        async move {
            running.set(running.get() + 1);
            most.set(most.get().max(running.get()));
            // The first takes the longest.
            sleep(secs(20 - n)).await;
            running.set(running.get() - 1);
            n * 2
        }
    }));
    assert_eq!(out, (0..20).map(|n| n * 2).collect::<Vec<_>>());
    assert_eq!(most.get(), 8);
}

#[test]
fn a_stop_ends_what_waits_for_it() {
    let host = FakeHost::new();
    let stop = Stop::new();
    assert_eq!(block_on(stop.unless_stopped(async { 1 })), Some(1));
    let inner = stop.clone();
    let waited = host.start(async move { inner.unless_stopped(sleep(MINUTE)).await });
    assert!(!waited.is_done());
    stop.stop();
    host.run_tasks();
    assert_eq!(waited.take(), Some(None));
    assert!(stop.is_stopped());
    assert_eq!(
        block_on(stop.unless_stopped(async { 1 })),
        None,
        "nothing starts after it"
    );
}

#[test]
fn without_a_fake_clock_now_is_the_time_of_day() {
    // Made on another thread: this one has no fake host.
    let now = std::thread::spawn(time::now).join().unwrap();
    assert!(now > 1_700_000_000_000, "{now}");
}
