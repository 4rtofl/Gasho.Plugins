// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What is kept per worktree on this working server (worktrees.json in the plugin's data-dir): when Gasho last showed it,
//! and why it was not removed without asking once merged. The worktrees shown recently are the ones read again in the
//! background. The file is as the daemon.js of 1.12 wrote it.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::io;

use gasho_plugin::daemon::host::{self, LogLevel};
use gasho_plugin::gh::{json_num, text};
use gasho_plugin::{files, js};
use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;

/// Shown worktrees are written down at most this often, so that every look at a tab does not write the file.
const SEEN_WRITE_MS: f64 = 10.0 * 60_000.0;
/// Worktrees kept, at most: the ones shown longest ago go first.
const KEPT_MAX: usize = 500;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Kept {
    /// owner/name on GitHub.
    pub repo: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// When Gasho last showed the worktree's tabs (ms since the epoch).
    #[serde(serialize_with = "js_number")]
    pub seen_at: f64,
    /// The folder of its repository's main worktree, as the screen said: where its HEAD is found ([`crate::head`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo_dir: Option<String>,
    /// Why it was not removed without asking; it goes when the worktree has another repository or branch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_removed: Option<NotRemoved>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NotRemoved {
    pub problem: String,
    #[serde(serialize_with = "js_number")]
    pub at: f64,
}

/// A number as JavaScript writes it: 5, not 5.0.
pub fn js_number<S: Serializer>(n: &f64, s: S) -> Result<S::Ok, S::Error> {
    json_num(*n).serialize(s)
}

/// `Number(v) || 0` of a time in a file.
pub fn time_of(v: &Value) -> f64 {
    let n = match v {
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::String(t) => js::number(t),
        _ => 0.0,
    };
    if n.is_finite() { n } else { 0.0 }
}

/// Entries by their key, in the order given: the object that a file is.
pub fn in_order<S: Serializer, T: Serialize>(entries: &[(String, T)], s: S) -> Result<S::Ok, S::Error> {
    s.collect_map(entries.iter().map(|(key, v)| (key, v)))
}

#[derive(Serialize)]
struct File<'a> {
    #[serde(serialize_with = "in_order_of")]
    worktrees: &'a [(String, Kept)],
}

fn in_order_of<S: Serializer>(entries: &&[(String, Kept)], s: S) -> Result<S::Ok, S::Error> {
    in_order(entries, s)
}

/// Says in the log that `file` could not be read or written: no call fails for it, and what is kept stays in memory.
pub fn log_io(what: &str, file: &str, e: &io::Error) {
    host::log(LogLevel::Error, &format!("could not {what} {file}: {e}"));
}

fn file() -> String {
    format!("{}/worktrees.json", host::data_dir())
}

/// The worktrees of the file.
fn read() -> io::Result<Vec<(String, Kept)>> {
    let kept = files::read_json(file())?.unwrap_or_default();
    let Value::Object(worktrees) = kept.get("worktrees").cloned().unwrap_or_default() else {
        return Ok(Vec::new());
    };
    let own = |v: &Value| text(v).map(Into::into);
    let worktrees = worktrees.into_iter().filter_map(|(key, w)| {
        let not_removed = &w["notRemoved"];
        let kept = Kept {
            repo: own(&w["repo"])?,
            branch: own(&w["branch"]),
            seen_at: time_of(&w["seenAt"]),
            repo_dir: own(&w["repoDir"]),
            not_removed: own(&not_removed["problem"])
                .zip(not_removed["at"].as_f64())
                .map(|(problem, at)| NotRemoved { problem, at }),
        };
        Some((key, kept))
    });
    Ok(worktrees.collect())
}

#[derive(Default)]
struct Store {
    loaded: bool,
    /// By the worktree's top folder, in the order they came.
    worktrees: Vec<(String, Kept)>,
    /// When each was last shown, as the file has it.
    written: BTreeMap<String, f64>,
    /// Those forgotten since the file was last written.
    gone: BTreeSet<String>,
}

gasho_plugin::part_static! {
    static STORE: RefCell<Store> = RefCell::default();
}

/// `f` on the store, once its file was read.
fn store<R>(f: impl FnOnce(&mut Store) -> R) -> R {
    STORE.with(|s| {
        let s = &mut *s.borrow_mut();
        if !std::mem::replace(&mut s.loaded, true) {
            match read() {
                Ok(kept) => s.take(kept),
                Err(e) => log_io("read", &file(), &e),
            }
        }
        f(s)
    })
}

impl Store {
    fn get(&self, worktree: &str) -> Option<&Kept> {
        self.worktrees.iter().find(|(key, _)| key == worktree).map(|(_, w)| w)
    }

    fn set(&mut self, worktree: &str, kept: Kept) {
        match self.worktrees.iter_mut().find(|(key, _)| key == worktree) {
            Some((_, w)) => *w = kept,
            None => self.worktrees.push((worktree.into(), kept)),
        }
    }

    /// Takes what the file has and this has not, or shown later there.
    fn take(&mut self, kept: Vec<(String, Kept)>) {
        for (key, w) in kept {
            let newer = self.get(&key).is_none_or(|own| own.seen_at < w.seen_at);
            if newer && !self.gone.contains(&key) {
                self.written.insert(key.clone(), w.seen_at);
                self.set(&key, w);
            }
        }
    }

    fn is_long_unwritten(&self, worktree: &str, now: f64) -> bool {
        now - self.written.get(worktree).unwrap_or(&0.0) >= SEEN_WRITE_MS
    }

    /// Writes the file whole, over what it has now: while a new version of the plugin takes over, the old one may write it
    /// too. One that cannot be read is not written over. A write that fails (a full disk) is said in the log and fails no
    /// call: the next write has what is kept.
    fn save(&mut self) {
        match read() {
            Ok(kept) => self.take(kept),
            Err(e) => return log_io("read", &file(), &e),
        }
        self.worktrees.sort_by(|(_, a), (_, b)| b.seen_at.total_cmp(&a.seen_at));
        self.worktrees.truncate(KEPT_MAX);
        let worktrees = &self.worktrees;
        match files::write_json(file(), &File { worktrees }) {
            Ok(()) => {
                self.gone.clear();
                self.written = worktrees.iter().map(|(key, w)| (key.clone(), w.seen_at)).collect();
            }
            Err(e) => log_io("write", &file(), &e),
        }
    }
}

/// The worktrees shown since `since`, the latest first.
pub fn shown_since(since: u64) -> Vec<(String, Kept)> {
    let mut shown = store(|s| s.worktrees.clone());
    shown.retain(|(_, w)| w.seen_at >= since as f64);
    shown.sort_by(|(_, a), (_, b)| b.seen_at.total_cmp(&a.seen_at));
    shown
}

/// Gasho shows the worktree's tabs now: what it is, as the screen says.
pub fn seen(worktree: &str, repo: &str, branch: Option<&str>, now: u64, repo_dir: Option<&str>) -> Kept {
    let now = now as f64;
    store(|s| {
        let old = s.get(worktree).cloned();
        let same = old
            .as_ref()
            .is_some_and(|o| o.repo == repo && o.branch.as_deref() == branch);
        let (old_dir, not_removed) = old.map(|o| (o.repo_dir, o.not_removed)).unwrap_or_default();
        let dir = repo_dir.map(Into::into).or_else(|| old_dir.clone());
        let changed = !same || old_dir != dir;
        let w = Kept {
            repo: repo.into(),
            branch: branch.map(Into::into),
            seen_at: now,
            repo_dir: dir.filter(|d| !d.is_empty()),
            not_removed: not_removed.filter(|_| same),
        };
        s.gone.remove(worktree);
        s.set(worktree, w.clone());
        if changed || s.is_long_unwritten(worktree, now) {
            s.save();
        }
        w
    })
}

/// When Gasho last showed the worktree; 0 for one that is not kept.
pub fn seen_at(worktree: &str) -> f64 {
    store(|s| s.get(worktree).map_or(0.0, |w| w.seen_at))
}

/// Reads the file. The part does it before all else ([`crate::background::run`]): what draws cannot wait for a file.
pub fn load() {
    store(|_| ());
}

/// Why the worktree of `branch` was not removed without asking. It is asked while a screen is drawn: the file is not read
/// here ([`load`]).
pub fn problem(worktree: &str, branch: &str) -> Option<String> {
    STORE.with(|s| {
        let s = s.borrow();
        let kept = s.get(worktree).filter(|w| w.branch.as_deref() == Some(branch));
        kept.and_then(|w| w.not_removed.as_ref()).map(|n| n.problem.clone())
    })
}

/// It was not removed without asking, for this reason: it is not tried again until it is used after `at`.
pub fn not_removed(worktree: &str, problem: &str, at: u64) {
    store(|s| {
        let kept = s.worktrees.iter_mut().find(|(key, _)| key == worktree);
        let Some((_, w)) = kept else { return };
        w.not_removed = Some(NotRemoved {
            problem: problem.into(),
            at: at as f64,
        });
        s.save();
    });
}

/// The worktree is gone: nothing of it is kept, and the background no longer reads it.
pub fn forget(worktree: &str) {
    store(|s| {
        let before = s.worktrees.len();
        s.worktrees.retain(|(key, _)| key != worktree);
        if s.worktrees.len() < before {
            s.gone.insert(worktree.into());
            s.save();
        }
    });
}

/// An app shows the worktree now, without reading its items: only one kept already.
pub fn touch(worktree: &str, now: u64) {
    let now = now as f64;
    store(|s| {
        let kept = s.worktrees.iter_mut().find(|(key, _)| key == worktree);
        let Some((_, w)) = kept.filter(|(_, w)| w.seen_at < now) else {
            return;
        };
        w.seen_at = now;
        if s.is_long_unwritten(worktree, now) {
            s.save();
        }
    });
}
