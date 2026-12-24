// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Removing the worktree of a merged pull request, with the sessions in it and its local branch: what the screen says
//! before it ([`crate::screen`]), and doing it without asking once nobody has used it for "removeMergedMinutes" (a
//! setting; 0, the default, turns it off). That is never forced: uncommitted changes or commits that were not pushed keep
//! a worktree, and so do its sessions while they are used. Why it stayed shows on the screen of its pull request.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::time::Duration;

use gasho_plugin::daemon::host::{self, LogLevel};
use gasho_plugin::daemon::sessions;
use gasho_plugin::daemon::worktrees::{Changes, RemoveOptions, RemoveUnusedError, remove_unused};
use gasho_plugin::gh::num;
use gasho_plugin::time::{now, sleep};
use gasho_plugin::view::Session;
use serde::Deserialize;
use serde_json::json;

use crate::core::SHOWN_WITHIN_MS;
use crate::head::trim_slash;
use crate::store::NotRemoved;
use crate::{ops, store};

const ROUND: Duration = Duration::from_secs(60);
/// How long the apps have to ask for the tabs of the worktrees they show, once they were told to.
const ASKED_WITHIN: Duration = Duration::from_secs(5);
/// Only worktrees shown in the last day are looked at (the setting's max).
const MINUTES_MAX: f64 = 720.0;

gasho_plugin::part_static! {
    /// The worktrees that stayed the last time because something in them is used: their branch, and by what. Not in the
    /// file, as they are tried again each round.
    static IN_USE: RefCell<BTreeMap<String, (String, String)>> = RefCell::default();
}

/// A worktree of the operation "merged".
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Merged {
    path: String,
    branch: String,
    head: String,
    seen_at: f64,
    not_removed: Option<NotRemoved>,
}

/// None while the setting is off.
fn unused_for() -> Option<Duration> {
    let minutes = host::settings().get("removeMergedMinutes").and_then(num).unwrap_or(0.0);
    (minutes > 0.0).then(|| Duration::from_secs_f64(minutes.min(MINUTES_MAX) * 60.0))
}

/// Looks for worktrees to remove, for as long as the part runs: also while no app is open.
pub async fn rounds() {
    loop {
        sleep(ROUND).await;
        match unused_for() {
            Some(unused_for) => round(unused_for).await,
            None => IN_USE.with(|all| all.borrow_mut().clear()),
        }
    }
}

async fn round(unused: Duration) {
    let shown = store::shown_since(now().saturating_sub(SHOWN_WITHIN_MS));
    IN_USE.with(|all| all.borrow_mut().retain(|path, _| shown.iter().any(|(p, _)| p == path)));
    let params = json!({ "op": "merged", "unseenForMs": unused.as_millis() as u64 });
    let merged = ops::run(ops::Kind::Read, &params).await;
    let merged = merged.map(|all| Vec::<Merged>::deserialize(&all["worktrees"]).unwrap_or_default());
    let mut merged = match merged {
        Ok(merged) => merged,
        Err(e) => {
            let e = e.message();
            return host::log(LogLevel::Error, &format!("could not list the merged worktrees: {e}"));
        }
    };
    // One that was not removed waits until it is used again.
    merged.retain(|w| w.not_removed.as_ref().is_none_or(|n| n.at < last_used(w)));
    if merged.is_empty() {
        return;
    }
    // The apps ask for the tabs of the worktrees on their screens, which are then shown now ([`shows`]).
    gasho_plugin::refresh();
    sleep(ASKED_WITHIN).await;
    for w in merged {
        // The setting may have changed since, or the worktree may have been opened.
        let Some(unused) = unused_for() else {
            return;
        };
        if store::seen_at(&w.path) <= w.seen_at {
            remove(&w, unused).await;
        }
    }
}

/// When something in the worktree was last used, or Gasho last showed it.
fn last_used(w: &Merged) -> f64 {
    let sessions = sessions_in(&w.path);
    let last = sessions.iter().filter_map(|s| s.last_activity_at.max(s.started_at));
    last.map(|at| at as f64).fold(w.seen_at, f64::max)
}

/// gasho-daemon looks at the sessions once more, right before it ends them.
async fn remove(w: &Merged, unused: Duration) {
    let options = RemoveOptions {
        branch: Some(w.branch.clone()),
        force: false,
        pushed: vec![w.head.clone()],
    };
    let removed = remove_unused(&w.path, options, unused).await;
    if let Err(RemoveUnusedError::InUse(why)) = removed {
        IN_USE.with(|all| all.borrow_mut().insert(w.path.clone(), (w.branch.clone(), why)));
        return;
    }
    IN_USE.with(|all| all.borrow_mut().remove(&w.path));
    match removed {
        Ok(removed) => {
            store::forget(&w.path);
            if let Some(warning) = removed.warning {
                host::log(LogLevel::Warn, &format!("removed {}: {warning}", w.path));
            }
        }
        Err(RemoveUnusedError::HasChanges(changes)) => store::not_removed(&w.path, &changes_text(&changes), now()),
        Err(RemoveUnusedError::Failed(why) | RemoveUnusedError::InUse(why)) => {
            store::not_removed(&w.path, &why, now());
        }
    }
}

/// An app has the worktree on its screen now. It is written down beside the caller, which draws and cannot wait for a file.
pub fn shows(path: &str) {
    let (path, at) = (path.to_owned(), now());
    gasho_plugin::spawn(async move { store::touch(&path, at) });
}

/// Why the worktree of `branch` was not removed without asking the last time.
pub fn problem(path: &str, branch: &str) -> Option<String> {
    let used = IN_USE.with(|all| all.borrow().get(path).cloned());
    let used = used.filter(|(of, _)| of == branch).map(|(_, why)| why);
    used.or_else(|| store::problem(path, branch))
}

/// The sessions that end with the worktree: every one whose folder is it or inside it, those started outside Gasho too.
pub fn sessions_in(path: &str) -> Vec<Session> {
    let top = trim_slash(path);
    let is_in = |s: &Session| {
        let below = trim_slash(&s.cwd).strip_prefix(top);
        below.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    sessions::all().into_iter().filter(is_in).collect()
}

/// Why it was not removed, in a sentence: "未コミットの変更が 2 件と、push していない commit が 1 件あります。"
pub fn changes_text(c: &Changes) -> String {
    let counts = [
        (c.uncommitted, "未コミットの変更"),
        (c.unpushed, "push していない commit "),
    ];
    let some = counts.into_iter().filter(|(n, _)| *n > 0);
    let parts: Vec<String> = some.map(|(n, what)| format!("{what}が {n} 件")).collect();
    match parts.is_empty() {
        true => "消すと失われる変更があります。".into(),
        false => format!("{}あります。", parts.join("と、")),
    }
}
