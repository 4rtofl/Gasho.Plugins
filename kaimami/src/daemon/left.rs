// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the daemon.js of KAIMAMI 1.2 and before left of the peeks it ended in the middle of: a folder each, in
//! <data-dir>/peeks/. What such a peek made outside the data-dir is out of this part's reach.

use std::fs;
use std::path::Path;
use std::time::Duration;

use gasho_plugin::daemon::host;
use gasho_plugin::time::{now, sleep};

use crate::history::written_at;

/// Longer than a daemon.js goes on once this part runs (130 s), and so than its last peek.
const LAST_PEEK: Duration = Duration::from_secs(180);

/// Removes peeks/: at once what no peek can be using, and the rest once the daemon.js before has ended.
pub async fn sweep(data_dir: &Path) {
    let dir = data_dir.join("peeks");
    let Ok(entries) = fs::read_dir(&dir) else { return };
    let before = now().saturating_sub(LAST_PEEK.as_millis() as u64);
    let (fresh, old): (Vec<_>, Vec<_>) = entries
        .flatten()
        .map(|e| e.path())
        .partition(|p| written_at(p).is_ok_and(|at| at > before));
    old.iter().for_each(|p| remove(p));
    if !fresh.is_empty() {
        sleep(LAST_PEEK).await;
    }
    remove(&dir);
}

fn remove(path: &Path) {
    if let Err(e) = fs::remove_dir_all(path) {
        host::log(
            host::LogLevel::Warn,
            &format!("could not remove {}: {e}", path.display()),
        );
    }
}
