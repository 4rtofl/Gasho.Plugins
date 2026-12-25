// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A text that gh reads from a file (--body-file, or -F <field>=@<file> of gh api): Linux takes 128 KiB at most per
//! argument, which a long Japanese body (3 bytes a character) is past. The files are in the data-dir, the only folder
//! the part can write to and gasho-daemon lets gh read from.

use std::fs;
use std::io;
use std::time::Duration;

use gasho_plugin::daemon::host;
use gasho_plugin::{ExecError, files, random_uuid, time};

const PREFIX: &str = "text-";
/// The version before, which goes on for up to 130 s while this one takes over, may still give gh a file of its own.
const LEFT_FOR: Duration = Duration::from_secs(180);

/// A file with a text, removed with this: also when the call that waits for gh is stopped.
pub struct TextFile(String);

impl TextFile {
    pub fn new(text: &str) -> Result<Self, ExecError> {
        let file = Self(format!("{}/{PREFIX}{}.md", host::data_dir(), random_uuid()));
        let failed = |e: io::Error| ExecError {
            message: format!("could not write {}: {e}", file.0),
            ..ExecError::exited(1, "", "")
        };
        files::write_whole(&file.0, text).map_err(failed)?;
        Ok(file)
    }

    pub fn path(&self) -> &str {
        &self.0
    }
}

impl Drop for TextFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Removes the files of a part that was stopped before it could, once no call of it can still run.
pub async fn sweep() {
    let entries = fs::read_dir(host::data_dir()).into_iter().flatten().flatten();
    let left = entries.filter(|e| e.file_name().to_string_lossy().starts_with(PREFIX));
    let left: Vec<_> = left.map(|e| e.path()).collect();
    if left.is_empty() {
        return;
    }
    time::sleep(LEFT_FOR).await;
    for file in left {
        let _ = fs::remove_file(file);
    }
}
