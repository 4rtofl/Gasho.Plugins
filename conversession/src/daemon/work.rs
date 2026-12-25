// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The work that goes on beside the calls, which is waited for before the part is stopped.

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::time::Duration;

use gasho_plugin::daemon::process::Child;
use gasho_plugin::tasks::Stop;
use gasho_plugin::time::with_timeout;

gasho_plugin::part_static! {
    static RUNNING: Cell<usize> = Cell::new(0);
    /// Told once nothing runs.
    static ENDED: RefCell<Option<Stop>> = RefCell::new(None);
}

fn finish_one() {
    let left = RUNNING.with(|n| {
        n.set(n.get().saturating_sub(1));
        n.get()
    });
    if left == 0
        && let Some(ended) = ENDED.with(RefCell::take)
    {
        ended.stop();
    }
}

/// Counts `work` while it runs, so [`all_ended`] waits for it too.
pub async fn track<T>(work: impl Future<Output = T>) -> T {
    RUNNING.with(|n| n.set(n.get() + 1));
    let out = work.await;
    finish_one();
    out
}

/// Starts work that goes on by itself.
pub fn start(work: impl Future<Output = ()> + 'static) {
    RUNNING.with(|n| n.set(n.get() + 1));
    gasho_plugin::spawn(async move {
        work.await;
        finish_one();
    });
}

/// Tells a command to end, and lets it do so in its own time.
pub fn end(mut child: Child) {
    child.kill();
    start(async move {
        child.wait().await;
    });
}

/// Waits until all that was started has ended, or for `limit`.
pub async fn all_ended(limit: Duration) {
    if RUNNING.with(Cell::get) == 0 {
        return;
    }
    let ended = Stop::new();
    ENDED.with(|e| *e.borrow_mut() = Some(ended.clone()));
    let _ = with_timeout(limit, ended.stopped()).await;
}
