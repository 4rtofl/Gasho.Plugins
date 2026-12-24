// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The peeks that answered, kept by session in <data-dir>/answers/<id>.json, so that the panel shows them whenever and
//! wherever it is opened (README.md「答えを残す」). They go nowhere else. A plugin is not told when a session is gone: the
//! files of the sessions not peeked at for DAYS are removed.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::host;
use gasho_plugin::files::{set_aside, write_whole};
use gasho_plugin::text::from_json;
use gasho_plugin::time::now;
use gasho_plugin::view::Session;
use serde::Serialize;
use serde_json::{Number, Value, json};

use crate::peek::{NO_SESSION, checked_id, is_id};

/// The peeks kept for a session (the newest), and the days a session's are kept after its last peek. Not settings.
const MAX: usize = 50;
const DAYS: u64 = 30;

#[derive(Clone, Debug, Serialize)]
pub struct SavedPeek {
    /// The person's question; empty: only the built-in prompt.
    pub question: String,
    pub answer: String,
    pub at: Number,
}

#[derive(Serialize)]
struct Saved<'a> {
    peeks: &'a [SavedPeek],
}

enum File {
    Missing,
    /// Not of the shape this writes.
    Unreadable,
    /// The oldest first.
    Peeks(Vec<SavedPeek>),
}

fn dir_of(data_dir: &Path) -> PathBuf {
    data_dir.join("answers")
}

/// `id` is one that `is_id` lets go into a path.
fn file_of(data_dir: &Path, id: &str) -> PathBuf {
    dir_of(data_dir).join(format!("{id}.json"))
}

fn saved_of(v: &Value) -> Option<SavedPeek> {
    let text = |key: &str| v.get(key)?.as_str().map(str::to_owned);
    Some(SavedPeek {
        question: text("question")?,
        answer: text("answer")?,
        at: v.get("at")?.as_number()?.clone(),
    })
}

fn read(file: &Path) -> io::Result<File> {
    let bytes = match fs::read(file) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(File::Missing),
        bytes => bytes?,
    };
    let v: Value = from_json(&String::from_utf8_lossy(&bytes)).unwrap_or_default();
    Ok(match v.get("peeks").and_then(Value::as_array) {
        Some(peeks) => File::Peeks(peeks.iter().filter_map(saved_of).collect()),
        None => File::Unreadable,
    })
}

/// `history`: the saved peeks of the session of the call.
pub fn method(data_dir: &Path, params: &Value, session: Option<&Session>) -> Result<Value, PluginError> {
    let session = session.ok_or_else(|| PluginError::user(NO_SESSION))?;
    let id = checked_id(session)?;
    let earlier: Vec<String> = match params.get("previousSessionIds") {
        None => Vec::new(),
        Some(Value::Array(ids)) => ids.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
        Some(_) => return Err(PluginError::user("セッションの前の ID が正しくありません。")),
    };
    Ok(json!({ "peeks": history(data_dir, id, &earlier)? }))
}

/// The saved peeks of the session `id`, and of the ids it had before /clear or /resume, the newest MAX of them all, the
/// newest first. An id that is not of the shape of one is not read.
pub fn history(data_dir: &Path, id: &str, earlier: &[String]) -> Result<Vec<SavedPeek>, PluginError> {
    // Those of `id` first, also among peeks of the same time.
    let mut ids = Vec::new();
    for id in std::iter::once(id).chain(earlier.iter().map(String::as_str)) {
        if is_id(id) && !ids.contains(&id) {
            ids.push(id);
        }
    }
    let mut all = Vec::new();
    for id in ids {
        let file = file_of(data_dir, id);
        match read(&file).map_err(|e| PluginError::internal(format!("could not read {}: {e}", file.display())))? {
            File::Peeks(peeks) => all.extend(peeks),
            File::Missing | File::Unreadable => {}
        }
    }
    let at = |p: &SavedPeek| p.at.as_f64().unwrap_or_default();
    all.sort_by(|a, b| at(b).total_cmp(&at(a)));
    all.truncate(MAX);
    Ok(all)
}

/// Keeps a peek that answered, with the newest MAX of its session, and forgets the sessions gone stale meanwhile. A peek
/// that cannot be kept is still shown: the failure is only logged.
pub fn keep(data_dir: &Path, id: &str, peek: SavedPeek) {
    if let Err(e) = add(&file_of(data_dir, id), peek) {
        log(&format!("could not keep the peek of {id}: {e}"));
        return;
    }
    forget_stale(data_dir);
}

/// Without an await between reading and writing: two copies that answer at once do not write over each other.
fn add(file: &Path, peek: SavedPeek) -> io::Result<()> {
    let mut peeks = match read(file)? {
        File::Peeks(peeks) => peeks,
        File::Missing => Vec::new(),
        File::Unreadable => {
            let aside = set_aside(file)?;
            log(&format!(
                "{} could not be read: it is now {}",
                file.display(),
                aside.display()
            ));
            Vec::new()
        }
    };
    peeks.push(peek);
    let peeks = &peeks[peeks.len().saturating_sub(MAX)..];
    write_whole(file, serde_json::to_vec(&Saved { peeks })?)
}

/// When a file or a folder was last written, in milliseconds since 1970.
pub fn written_at(path: &Path) -> io::Result<u64> {
    let modified = fs::symlink_metadata(path)?.modified()?;
    Ok(modified.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64)
}

/// Removes the files of the sessions whose last peek is older than DAYS.
pub fn forget_stale(data_dir: &Path) {
    let Ok(entries) = fs::read_dir(dir_of(data_dir)) else {
        return;
    };
    let before = now().saturating_sub(DAYS * 24 * 60 * 60 * 1000);
    for file in entries.flatten().map(|e| e.path()) {
        let forgotten = written_at(&file).and_then(|at| if at < before { fs::remove_file(&file) } else { Ok(()) });
        if let Err(e) = forgotten {
            log(&format!("could not forget {}: {e}", file.display()));
        }
    }
}

fn log(message: &str) {
    host::log(host::LogLevel::Warn, message);
}
