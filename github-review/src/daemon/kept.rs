// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The files this plugin keeps in its own folder on the working server (the data-dir). The daemon.js of the versions
//! before may still run beside this part for a while: nothing of them is kept in memory, and each change reads the file,
//! changes it and writes it whole, without waiting in between.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{self, ErrorKind};
use std::{fs, path::PathBuf};

use gasho_plugin::PluginError;
use gasho_plugin::daemon::host::{self, LogLevel};
use gasho_plugin::{files, text};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

/// What a file holds: null for one that is not JSON, and that is `broken`.
#[derive(Default)]
pub struct Held {
    pub value: Value,
    pub broken: bool,
}

pub fn path(file: &str) -> PathBuf {
    PathBuf::from(host::data_dir()).join(file)
}

pub fn log(what: &str, e: impl std::fmt::Display) {
    host::log(LogLevel::Warn, &format!("github-review: {what}: {e}"));
}

/// An error is the system's: the file is there and cannot be read. What it holds is not known then, and nothing may be
/// written over it.
pub fn read(file: &str) -> io::Result<Held> {
    let bytes = match fs::read(path(file)) {
        Ok(b) => b,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Held::default()),
        Err(e) => return Err(e),
    };
    Ok(match text::from_json(&String::from_utf8_lossy(&bytes)) {
        Ok(value) => Held { value, broken: false },
        Err(e) => {
            log(&format!("{file} is broken; starting with none"), e);
            Held {
                broken: true,
                ..Held::default()
            }
        }
    })
}

pub fn write(file: &str, value: &impl Serialize) -> Result<(), PluginError> {
    files::write_json(path(file), value).map_err(|e| PluginError::internal(format!("could not write {file}: {e}")))
}

/// Entries kept in a file, at most.
const MOST: usize = 200;
const CLAIM_MS: u64 = 2 * 60_000;

/// A list kept in a file of its own, the oldest first.
pub trait Entry: Serialize + DeserializeOwned {
    const FILE: &'static str;
    /// The file is { <LIST>: [...] }.
    const LIST: &'static str;
    /// Of the same thing: one takes the place of the other.
    fn is_of(&self, other: &Self) -> bool;
}

/// The entries of `T`'s file; those that are not right are left out.
pub fn entries<T: Entry>() -> io::Result<Vec<T>> {
    let mut held = read(T::FILE)?.value;
    let list = held.get_mut(T::LIST).map(Value::take);
    let mut all: Vec<T> = Vec::new();
    for e in list.as_ref().and_then(Value::as_array).into_iter().flatten() {
        let Ok(e) = T::deserialize(e) else { continue };
        match all.iter_mut().find(|x| x.is_of(&e)) {
            Some(x) => *x = e,
            None => all.push(e),
        }
    }
    Ok(all)
}

/// The same, none while the file cannot be read.
pub fn entries_or_none<T: Entry>() -> Vec<T> {
    entries().unwrap_or_else(|e| {
        log(&format!("could not read {}", T::FILE), e);
        Vec::new()
    })
}

/// Changes the entries with `f`, which says whether there is anything to write: what it said. While the file cannot be
/// read, nothing is written.
pub fn change<T: Entry>(f: impl FnOnce(&mut Vec<T>) -> bool) -> Result<bool, PluginError> {
    let mut all = entries::<T>().map_err(|e| PluginError::internal(format!("could not read {}: {e}", T::FILE)))?;
    let changed = f(&mut all);
    if changed {
        write(T::FILE, &HashMap::from([(T::LIST, all)]))?;
    }
    Ok(changed)
}

/// Leaves out those `gone` says, and says whether there were any.
pub fn forget<T: Entry>(mut gone: impl FnMut(&T) -> bool) -> Result<bool, PluginError> {
    change(|all| {
        let before = all.len();
        all.retain(|e| !gone(e));
        all.len() < before
    })
}

/// Keeps an entry as the newest, in place of one of the same thing; the oldest is left out past [`MOST`].
pub fn keep<T: Entry>(entry: T) -> Result<(), PluginError> {
    change(|all| {
        all.retain(|e: &T| !e.is_of(&entry));
        all.push(entry);
        all.drain(..all.len().saturating_sub(MOST));
        true
    })
    .map(drop)
}

/// Pages that are about to remove something, by what it is and since when: the first to ask has it, until it is done or
/// the claim runs out, so that two pages open at the same time do not both try.
#[derive(Default)]
pub struct Claims(RefCell<HashMap<String, u64>>);

impl Claims {
    pub fn take(&self, key: &str) -> bool {
        let (mut claims, now) = (self.0.borrow_mut(), gasho_plugin::time::now());
        let free = claims.get(key).is_none_or(|at| now.saturating_sub(*at) >= CLAIM_MS);
        if free {
            claims.insert(key.into(), now);
        }
        free
    }

    pub fn drop(&self, key: &str) {
        self.0.borrow_mut().remove(key);
    }
}

/// A field that may be missing, but not null.
pub fn given<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}
