// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What each item's screen showed, on this working server (seen.json in the plugin's data-dir): its marks
//! ([`crate::news`]), by owner/name#number, so that the item's worktree tab counts only what came after them. The file is
//! as the daemon.js of 1.12 wrote it.

use std::cell::RefCell;
use std::io;

use gasho_plugin::daemon::host;
use gasho_plugin::files;
use serde::{Serialize, Serializer};
use serde_json::Value;

use crate::news::Marks;
use crate::store::{in_order, js_number, log_io, time_of};

/// Items kept, at most: those whose marks changed longest ago go first.
const KEPT_MAX: usize = 2000;

#[derive(Clone, Serialize)]
struct Kept {
    marks: Marks,
    /// When they last changed (ms since the epoch).
    #[serde(serialize_with = "js_number")]
    at: f64,
}

#[derive(Serialize)]
struct File<'a> {
    #[serde(serialize_with = "in_order_of")]
    items: &'a [(String, Kept)],
}

fn in_order_of<S: Serializer>(entries: &&[(String, Kept)], s: S) -> Result<S::Ok, S::Error> {
    in_order(entries, s)
}

/// The file's items; None until it was read.
#[derive(Default)]
struct Store(Option<Vec<(String, Kept)>>);

gasho_plugin::part_static! {
    static STORE: RefCell<Store> = RefCell::default();
}

fn file() -> String {
    format!("{}/seen.json", host::data_dir())
}

fn read() -> io::Result<Vec<(String, Kept)>> {
    let kept = files::read_json(file())?.unwrap_or_default();
    let Value::Object(items) = kept.get("items").cloned().unwrap_or_default() else {
        return Ok(Vec::new());
    };
    let items = items.into_iter().filter(|(_, k)| k["marks"].is_object());
    Ok(items
        .map(|(key, k)| {
            let marks = Marks::read(&k["marks"]);
            (
                key,
                Kept {
                    marks,
                    at: time_of(&k["at"]),
                },
            )
        })
        .collect())
}

fn items<R>(f: impl FnOnce(&mut Vec<(String, Kept)>) -> R) -> R {
    STORE.with(|s| {
        f(s.borrow_mut().0.get_or_insert_with(|| {
            read().unwrap_or_else(|e| {
                log_io("read", &file(), &e);
                Vec::new()
            })
        }))
    })
}

/// An item's key.
pub fn key(repo: &str, number: u32) -> String {
    format!("{repo}#{number}")
}

pub fn get(key: &str) -> Option<Marks> {
    items(|all| all.iter().find(|(k, _)| k == key).map(|(_, kept)| kept.marks.clone()))
}

/// Takes the later of each mark, and writes the file when one moved: whether one did.
pub fn mark(key: &str, marks: &Marks, now: u64) -> bool {
    items(|all| {
        let at = now as f64;
        match all.iter_mut().find(|(k, _)| k == key) {
            Some((_, kept)) => {
                let marks = kept.marks.later(marks);
                if marks == kept.marks {
                    return false;
                }
                *kept = Kept { marks, at };
            }
            None => {
                let marks = marks.later(&Marks::default());
                all.push((key.into(), Kept { marks, at }));
            }
        }
        save(all);
        true
    })
}

/// Writes the file whole, with what it has now that `all` has not: as the worktrees' ([`crate::store`]).
fn save(all: &mut Vec<(String, Kept)>) {
    let on_disk = match read() {
        Ok(kept) => kept,
        Err(e) => return log_io("read", &file(), &e),
    };
    for (key, disk) in on_disk {
        match all.iter_mut().find(|(k, _)| *k == key) {
            Some((_, kept)) => kept.marks = kept.marks.later(&disk.marks),
            None => all.push((key, disk)),
        }
    }
    all.sort_by(|(_, a), (_, b)| b.at.total_cmp(&a.at));
    all.truncate(KEPT_MAX);
    if let Err(e) = files::write_json(file(), &File { items: all }) {
        log_io("write", &file(), &e);
    }
}
