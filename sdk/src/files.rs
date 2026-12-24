// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The files a part keeps in its data-dir (`host::data_dir`), the only folder it can open.
//!
//! - They are written whole or not at all: a part that is stopped half way leaves the file as it was
//! - While a new version of the plugin takes over, the old one goes on for up to 130 s with the calls it has: read a
//!   file again before writing it, and write none only because the part starts
//! - Reading and writing wait for the disk without letting the part's other work go on: a read and the write that
//!   follows it, with no `.await` between, are not mixed with another call's. The host stops a part that waits in an
//!   export that is not async: use them in `call`, `run`, `handle` and in tasks ([`crate::spawn`]), not in `init`,
//!   `changed`, `contributions` and a view's `new`, `update` and `render`. With the fake host, these three panic when they
//!   do

use std::collections::hash_map::RandomState;
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;

use crate::text::from_json;

/// `path` with `end` after its name.
fn beside(path: &Path, end: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(end);
    name.into()
}

/// Writes `data` to `path` whole or not at all, through a file of its own renamed over it. Makes its folder.
pub fn write_whole(path: impl AsRef<Path>, data: impl AsRef<[u8]>) -> io::Result<()> {
    crate::testing::waits();
    let path = path.as_ref();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    // Another version of the plugin may write the same file now: each has its own.
    let own = RandomState::new().build_hasher().finish();
    let tmp = beside(path, &format!(".{own:016x}.tmp"));
    fs::write(&tmp, data)
        .and_then(|()| fs::rename(&tmp, path))
        .inspect_err(|_| {
            let _ = fs::remove_file(&tmp);
        })
}

/// Writes `value` to `path` as JSON, as the plugins of plugin API 1 do (`JSON.stringify(value, null, 2)` and a line
/// feed), whole or not at all ([`write_whole`]). A struct's fields come in its order; the keys of a
/// [`serde_json::Value`] in the order of the alphabet.
pub fn write_json(path: impl AsRef<Path>, value: &impl Serialize) -> io::Result<()> {
    let mut text = serde_json::to_vec_pretty(value)?;
    text.push(b'\n');
    write_whole(path, text)
}

/// The JSON in `path`: none when there is no such file. Half of a surrogate pair is read as U+FFFD ([`from_json`]).
///
/// A file that is not JSON is set aside ([`set_aside`]) with a line in the log, and taken for none: what is written next
/// does not lose it. An error is the system's (the file is there and cannot be read or set aside): write nothing then.
pub fn read_json(path: impl AsRef<Path>) -> io::Result<Option<Value>> {
    crate::testing::waits();
    let path = path.as_ref();
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    match from_json(&String::from_utf8_lossy(&bytes)) {
        Ok(v) => Ok(Some(v)),
        Err(e) => {
            let aside = set_aside(path)?;
            crate::log_error(&format!(
                "{} を JSON として読めなかったので、{} に移しました：{e}",
                path.display(),
                aside.display()
            ));
            Ok(None)
        }
    }
}

/// Renames a file that cannot be used to `<its name>.broken-<the time>`, beside it, so that nothing is written over it:
/// its new path.
pub fn set_aside(path: impl AsRef<Path>) -> io::Result<PathBuf> {
    crate::testing::waits();
    let path = path.as_ref();
    let first = beside(path, &format!(".broken-{}", crate::time::now()));
    let mut aside = first.clone();
    let mut n = 1;
    while fs::symlink_metadata(&aside).is_ok() {
        n += 1;
        aside = beside(&first, &format!("-{n}"));
    }
    fs::rename(path, &aside)?;
    Ok(aside)
}
