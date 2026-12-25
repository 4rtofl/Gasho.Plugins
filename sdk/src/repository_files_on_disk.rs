// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The files of the repositories a test has on disk ([`FakeHost::repositories_on_disk`]), read as gasho-daemon reads
//! them (its wasm_plugins/files.rs).
//!
//! [`FakeHost::repositories_on_disk`]: crate::testing::FakeHost::repositories_on_disk

use std::fs::{self, File, FileType, Metadata};
use std::io::{Error, ErrorKind, Read};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use super::{FAILED, FileInfo, FileKind, FolderEntry, MAX_ENTRIES, MAX_TEXT, NOT_A_FILE, NOT_A_FOLDER, NOTHING};
use super::{OUTSIDE, TOO_LARGE, user};
use crate::error::PluginError;

/// The folders the test named: each as it was given, and with its links followed.
#[derive(Default)]
pub(super) struct Disk(Vec<(PathBuf, PathBuf)>);

fn nothing(e: &Error) -> bool {
    matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

fn why(e: Error) -> PluginError {
    PluginError::user(if nothing(&e) { NOTHING } else { FAILED })
}

fn is_git_folder(dir: &Path) -> bool {
    dir.join("HEAD").symlink_metadata().is_ok() && (dir.join("objects").is_dir() || dir.join("commondir").is_file())
}

/// Whether `dir` is the folder of a repository, a worktree or a submodule.
fn has_git(dir: &Path) -> bool {
    let git = dir.join(".git");
    if git.is_dir() {
        return is_git_folder(&git);
    }
    // A file, not a link to one.
    let mut head = [0; 8];
    git.symlink_metadata().is_ok_and(|m| m.is_file())
        && File::open(&git)
            .and_then(|mut f| f.read_exact(&mut head))
            .is_ok_and(|()| &head == b"gitdir: ")
}

fn kind(t: FileType) -> FileKind {
    if t.is_symlink() {
        FileKind::Link
    } else if t.is_dir() {
        FileKind::Folder
    } else if t.is_file() {
        FileKind::File
    } else {
        FileKind::Other
    }
}

impl Disk {
    pub(super) fn add(&mut self, root: &Path) {
        let real = root.canonicalize();
        let real = real.unwrap_or_else(|e| panic!("{} cannot be read: {e}", root.display()));
        self.0.push((root.to_owned(), real));
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether `path` is read on disk.
    pub(super) fn has(&self, path: &str) -> bool {
        let path = Path::new(path);
        self.0
            .iter()
            .any(|(given, real)| path.starts_with(given) || path.starts_with(real))
    }

    /// Whether `real` (a path without links) is in a repository. Not one around the folders the test named: a temporary
    /// folder may be in the repository that is tested.
    fn check(&self, real: &Path, folder: bool) -> Result<(), PluginError> {
        let from = if folder { Some(real) } else { real.parent() };
        let inside = from.into_iter().flat_map(Path::ancestors).any(|dir| {
            let named = self.0.iter().any(|(_, root)| dir.starts_with(root));
            named && (has_git(dir) || is_git_folder(dir))
        });
        if inside { Ok(()) } else { user(OUTSIDE) }
    }

    fn follow(&self, path: &str) -> Result<(PathBuf, Metadata), PluginError> {
        let real = Path::new(path).canonicalize().map_err(why)?;
        let m = real.symlink_metadata().map_err(why)?;
        self.check(&real, m.is_dir())?;
        Ok((real, m))
    }

    pub(super) fn real(&self, path: &str) -> Result<String, PluginError> {
        let (real, _) = self.follow(path)?;
        real.into_os_string().into_string().or_else(|_| user(FAILED))
    }

    pub(super) fn stat(&self, path: &str) -> Result<Option<FileInfo>, PluginError> {
        let path = Path::new(path);
        // The links of the folders above it are followed, not the last one's.
        let itself = match (path.parent(), path.file_name()) {
            (Some(parent), Some(name)) => parent.canonicalize().map(|p| p.join(name)),
            _ => path.canonicalize(),
        };
        let (real, m) = match itself.and_then(|p| p.symlink_metadata().map(|m| (p, m))) {
            Ok(found) => found,
            // Nothing is there: told outside the repositories too.
            Err(e) if nothing(&e) => return Ok(None),
            Err(e) => return Err(why(e)),
        };
        self.check(&real, m.is_dir())?;
        let modified = m.mtime() * 1000 + m.mtime_nsec() / 1_000_000;
        Ok(Some(FileInfo {
            kind: kind(m.file_type()),
            size: m.len(),
            modified: modified.try_into().unwrap_or(0),
            stamp: format!(
                "{:x}-{:x}-{:x}-{}.{:09}-{}.{:09}",
                m.dev(),
                m.ino(),
                m.size(),
                m.mtime(),
                m.mtime_nsec(),
                m.ctime(),
                m.ctime_nsec()
            ),
        }))
    }

    pub(super) fn read_folder(&self, path: &str) -> Result<Vec<FolderEntry>, PluginError> {
        let (real, m) = self.follow(path)?;
        if !m.is_dir() {
            return user(NOT_A_FOLDER);
        }
        let entries = fs::read_dir(real).map_err(why)?.map(|e| {
            let e = e.map_err(why)?;
            Ok(FolderEntry {
                name: e.file_name().to_string_lossy().into_owned(),
                kind: e.file_type().map_or(FileKind::Other, kind),
            })
        });
        let mut entries = entries.collect::<Result<Vec<_>, PluginError>>()?;
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        entries.truncate(MAX_ENTRIES);
        Ok(entries)
    }

    pub(super) fn read_text(&self, path: &str) -> Result<String, PluginError> {
        let (real, m) = self.follow(path)?;
        if !m.is_file() {
            return user(NOT_A_FILE);
        }
        if m.len() > MAX_TEXT as u64 {
            return user(TOO_LARGE);
        }
        let bytes = fs::read(real).map_err(why)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
}
