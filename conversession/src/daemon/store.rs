// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The files of the meetings: <data-dir>/meetings/<id>.json, one each.

use std::io::{self, ErrorKind};
use std::path::PathBuf;
use std::time::SystemTime;
use std::{fs, path::Path};

use gasho_plugin::files;
use gasho_plugin::text::from_json;

use crate::types::Meeting;

pub struct Store {
    pub meetings_dir: PathBuf,
    /// Where claude and codex run: empty.
    pub work_dir: PathBuf,
    /// Where agy runs.
    pub agy_dir: PathBuf,
}

/// Which state of a file this is.
pub type Stamp = (Option<SystemTime>, u64);

/// `/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/`, which is a safe name of a file too.
pub fn is_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(n, b)| match n {
            8 | 13 | 18 | 23 => b == b'-',
            _ => matches!(b, b'0'..=b'9' | b'a'..=b'f'),
        })
}

impl Store {
    pub fn new(data_dir: impl AsRef<Path>) -> Self {
        let dir = data_dir.as_ref();
        Self {
            meetings_dir: dir.join("meetings"),
            work_dir: dir.join("work"),
            agy_dir: dir.join("agy-minutes"),
        }
    }

    pub fn file_of(&self, id: &str) -> PathBuf {
        self.meetings_dir.join(format!("{id}.json"))
    }

    pub fn ensure_dirs(&self) -> io::Result<()> {
        fs::create_dir_all(&self.meetings_dir)?;
        fs::create_dir_all(&self.work_dir)
    }

    pub fn save(&self, meeting: &Meeting) -> io::Result<()> {
        files::write_json(self.file_of(&meeting.id), meeting)
    }

    /// The ids of the files that may be of meetings.
    pub fn ids(&self) -> io::Result<Vec<String>> {
        let entries = match fs::read_dir(&self.meetings_dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let names = entries.flatten().filter_map(|e| e.file_name().into_string().ok());
        let mut ids: Vec<String> = names
            .filter_map(|n| n.strip_suffix(".json").filter(|id| is_id(id)).map(str::to_owned))
            .collect();
        ids.sort_unstable();
        Ok(ids)
    }

    /// None when there is no such file.
    pub fn stamp(&self, id: &str) -> Option<Stamp> {
        let of = fs::metadata(self.file_of(id)).ok()?;
        Some((of.modified().ok(), of.len()))
    }

    /// The meeting in a file; none when it cannot be read as one. The file is left as it is.
    pub fn read(&self, id: &str) -> Option<Meeting> {
        let bytes = fs::read(self.file_of(id)).ok()?;
        let meeting: Meeting = from_json(&String::from_utf8_lossy(&bytes)).ok()?;
        (meeting.id == id).then_some(meeting)
    }

    pub fn remove(&self, id: &str) -> io::Result<()> {
        match fs::remove_file(self.file_of(id)) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

/// The code Node.js has for an error of the system ("ENOSPC"), which the person was told until now; for one that is not
/// here, the words and the number of the system.
pub fn code_of(e: &io::Error) -> String {
    let code = match e.kind() {
        ErrorKind::NotFound => "ENOENT",
        ErrorKind::PermissionDenied => "EACCES",
        ErrorKind::AlreadyExists => "EEXIST",
        ErrorKind::NotADirectory => "ENOTDIR",
        ErrorKind::IsADirectory => "EISDIR",
        ErrorKind::ReadOnlyFilesystem => "EROFS",
        ErrorKind::StorageFull => "ENOSPC",
        ErrorKind::QuotaExceeded => "EDQUOT",
        ErrorKind::FileTooLarge => "EFBIG",
        ErrorKind::OutOfMemory => "ENOMEM",
        ErrorKind::InvalidInput => "EINVAL",
        _ => return e.to_string(),
    };
    code.to_owned()
}
