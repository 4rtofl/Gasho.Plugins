// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The worktrees Gasho showed in the last day are read again in the background, so that their tabs and screens open with
//! what GitHub has now: those shown in the last hour every "refreshSeconds" (a setting), the others only once
//! [`KEEP_MAX_SECONDS`] have passed since the background last read them, so that the ones not opened for a while take less
//! of GitHub's hourly limit. Their items are read every time, the rest of an item when its version changed or what was
//! read of it is that old ([`crate::core`]).

use std::collections::BTreeMap;
use std::time::Duration;

use gasho_plugin::futures::future::join3;
use gasho_plugin::gh::State;
use gasho_plugin::tasks::Stop;
use gasho_plugin::time::{now, sleep};

use crate::core::{
    ItemRead, KEEP_MAX_SECONDS, RECENT_MS, SHOWN_WITHIN_MS, keep_seconds, log, read_detail, read_items, refresh_seconds,
};
use crate::store::{self, Kept};
use crate::{removal, text_file};

/// When the setting is 0, which turns the reads off, it is looked at again after this.
const OFF_SECONDS: f64 = 60.0;
const DAY_SECONDS: f64 = 24.0 * 60.0 * 60.0;

gasho_plugin::part_static! {
    static STOP: Stop = Stop::new();
}

/// What goes on for as long as the part runs, until [`stop`].
pub async fn run() {
    let stop = STOP.with(Stop::clone);
    store::load();
    stop.unless_stopped(join3(text_file::sweep(), rounds(), removal::rounds()))
        .await;
}

/// Ends [`run`], also a round under way: a new version of the plugin takes over only once it has.
pub fn stop() {
    STOP.with(Stop::stop);
}

/// A round reads its worktrees one after another, and the wait for the next one starts when it ended.
async fn rounds() {
    // When a round last read each worktree. A worktree opened again is read by its tab as before, whatever this has.
    let mut read_at = BTreeMap::new();
    loop {
        let seconds = refresh_seconds();
        let wait = if seconds == 0.0 { OFF_SECONDS } else { seconds };
        sleep(Duration::from_secs_f64(wait.min(DAY_SECONDS))).await;
        if seconds != 0.0 {
            round(&mut read_at).await;
        }
    }
}

/// Reads again the worktrees due. A worktree is counted read at the round's start.
async fn round(read_at: &mut BTreeMap<String, u64>) {
    let now = now();
    let shown = store::shown_since(now.saturating_sub(SHOWN_WITHIN_MS));
    read_at.retain(|key, _| shown.iter().any(|(k, _)| k == key));
    for (key, w) in shown {
        let is_recent = now as f64 - w.seen_at <= RECENT_MS as f64;
        let is_old = |last: &u64| now - last >= KEEP_MAX_SECONDS as u64 * 1000;
        if is_recent || read_at.get(&key).is_none_or(is_old) {
            read_at.insert(key, now);
            read_again(&w).await;
        }
    }
}

/// Reads a worktree's items again, and each open one in full.
async fn read_again(w: &Kept) {
    let repo = &w.repo;
    let items = match read_items(repo, w.branch.as_deref(), keep_seconds(), None).await {
        Ok(items) => items,
        Err(e) => {
            let branch = w.branch.as_ref().map(|b| format!(" ({b})")).unwrap_or_default();
            return log(&format!("could not read {repo}{branch} again"), &e);
        }
    };
    let mut seen = Vec::new();
    for i in items.named.iter().chain(&items.pulls) {
        if i.state != State::Open || seen.contains(&(i.kind, i.number)) {
            continue;
        }
        seen.push((i.kind, i.number));
        let item = ItemRead {
            repo,
            number: i.number as u32,
            fresh: false,
        };
        if let Err(e) = read_detail(item, i.kind).await {
            log(&format!("could not read {repo}#{} again", i.number), &e);
        }
    }
}
