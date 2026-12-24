// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The files of the git repositories on this working server, read only (WIT files; the permission "files.read"): those in
//! a folder that has a `.git`, and those in the git folder it names. Outside them, a plugin opens only its data-dir
//! ([`crate::files`]). Since plugin API 2.1.
//!
//! In a test, they are those [`FakeHost::repository_file`] was given, in no real folder, and those of the folders
//! [`FakeHost::repositories_on_disk`] was given, on disk.

#[cfg(unix)]
#[path = "repository_files_on_disk.rs"]
mod disk;

use std::collections::{BTreeMap, HashMap};

use crate::bindings::daemon::gasho::plugin::files as wit;
use crate::error::PluginError;
use crate::testing::{FakeHost, current, not_permitted};

pub use wit::{FileInfo, FileKind, FolderEntry};

/// What is at `path` (an absolute path), a link itself rather than what it leads to: none when nothing is there.
pub async fn stat(path: &str) -> Result<Option<FileInfo>, PluginError> {
    match current() {
        Some(f) => f.read_files(path, Fake::stat).await,
        None => wit::stat(path.to_owned()).await,
    }
}

/// What a folder holds, by name: 10,000 entries at most.
pub async fn read_folder(path: &str) -> Result<Vec<FolderEntry>, PluginError> {
    match current() {
        Some(f) => f.read_files(path, Fake::read_folder).await,
        None => wit::read_folder(path.to_owned()).await,
    }
}

/// The text of a file: 1 MB at most. What is not UTF-8 in it is U+FFFD.
pub async fn read_text(path: &str) -> Result<String, PluginError> {
    match current() {
        Some(f) => f.read_files(path, Fake::read_text).await,
        None => wit::read_text(path.to_owned()).await,
    }
}

/// `path` with its links followed.
pub async fn real_path(path: &str) -> Result<String, PluginError> {
    match current() {
        Some(f) => f.read_files(path, |files, path| files.real(path)).await,
        None => wit::real_path(path.to_owned()).await,
    }
}

// ---- the fake ----

// As gasho-daemon has them (wasm_plugins/files.rs), with its words.
const OUTSIDE: &str = "git のリポジトリの外のファイルは、プラグインから読めません。";
const NOT_ABSOLUTE: &str = "ファイルは、/ から始まるパスで指定してください。";
const NOTHING: &str = "ファイルがありません。";
const NOT_A_FILE: &str = "ふつうのファイルではないので、読めません。";
const NOT_A_FOLDER: &str = "フォルダーではありません。";
const TOO_LARGE: &str = "1 MB より大きいファイルは、プラグインから読めません。";
const FAILED: &str = "ファイルを読めませんでした。";
const MAX_TEXT: usize = 1 << 20;
const MAX_ENTRIES: usize = 10_000;
/// How many links a path may lead through.
const MAX_LINKS: usize = 40;

enum Node {
    Folder,
    File(String),
    Link(String),
}

struct Entry {
    node: Node,
    /// When it was written, by the test's clock.
    modified: u64,
    /// Which write it is of.
    written: u64,
}

/// The files of a test, by their absolute path, with each folder above them ("/" is "").
#[derive(Default)]
pub(crate) struct Fake {
    entries: BTreeMap<String, Entry>,
    failing: HashMap<String, PluginError>,
    written: u64,
    read: Vec<String>,
    #[cfg(unix)]
    disk: disk::Disk,
}

fn user<T>(message: &str) -> Result<T, PluginError> {
    Err(PluginError::user(message))
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

impl Fake {
    fn put(&mut self, path: &str, node: Node, now: u64) {
        assert!(path.starts_with('/'), "{path} is not an absolute path");
        #[cfg(unix)]
        assert!(!self.disk.has(path), "{path} is read on disk: write it there");
        let path = path.trim_end_matches('/');
        self.failing.remove(path);
        self.written += 1;
        let written = self.written;
        let mut above = path;
        while !above.is_empty() {
            above = parent(above);
            self.entries.entry(above.to_owned()).or_insert(Entry {
                node: Node::Folder,
                modified: now,
                written,
            });
        }
        let entry = Entry {
            node,
            modified: now,
            written,
        };
        self.entries.insert(path.to_owned(), entry);
    }

    fn node(&self, path: &str) -> Option<&Node> {
        self.entries.get(path).map(|e| &e.node)
    }

    /// The test gave no file and no folder on disk.
    fn is_empty(&self) -> bool {
        #[cfg(unix)]
        if !self.disk.is_empty() {
            return false;
        }
        self.entries.is_empty()
    }

    /// `path` with the links of its folders followed, and its own when `last`: none when nothing is there.
    fn follow(&self, path: &str, last: bool) -> Result<Option<String>, PluginError> {
        if !path.starts_with('/') {
            return user(NOT_ABSOLUTE);
        }
        let mut left: Vec<String> = path.split('/').rev().map(str::to_owned).collect();
        let mut at = String::new();
        let mut links = 0;
        while let Some(name) = left.pop() {
            match name.as_str() {
                "" | "." => continue,
                ".." => {
                    at.truncate(parent(&at).len());
                    continue;
                }
                _ => {}
            }
            let next = format!("{at}/{name}");
            match self.node(&next) {
                Some(Node::Link(to)) if last || !left.is_empty() => {
                    links += 1;
                    if links > MAX_LINKS {
                        return user(FAILED);
                    }
                    if to.starts_with('/') {
                        at.clear();
                    }
                    left.extend(to.split('/').rev().map(str::to_owned));
                }
                Some(Node::Folder) => at = next,
                Some(_) if left.is_empty() => at = next,
                _ => return Ok(None),
            }
        }
        Ok(Some(at))
    }

    /// Whether `dir` is a git folder, or the folder of a repository, a worktree or a submodule.
    fn is_repository(&self, dir: &str) -> bool {
        let is_git = |dir: &str| {
            let has = |name: &str| self.node(&format!("{dir}/{name}")).is_some();
            has("HEAD") && (has("objects") || has("commondir"))
        };
        let git = format!("{dir}/.git");
        match self.node(&git) {
            Some(Node::File(text)) if text.starts_with("gitdir: ") => true,
            Some(Node::Folder) if is_git(&git) => true,
            _ => is_git(dir),
        }
    }

    fn check(&self, real: &str) -> Result<(), PluginError> {
        let mut dir = match self.node(real) {
            Some(Node::Folder) => real,
            _ => parent(real),
        };
        while !self.is_repository(dir) {
            if dir.is_empty() {
                return user(OUTSIDE);
            }
            dir = parent(dir);
        }
        Ok(())
    }

    fn real(&self, path: &str) -> Result<String, PluginError> {
        #[cfg(unix)]
        if self.disk.has(path) {
            return self.disk.real(path);
        }
        let Some(real) = self.follow(path, true)? else {
            return user(NOTHING);
        };
        self.check(&real)?;
        Ok(real)
    }

    fn kind(node: &Node) -> FileKind {
        match node {
            Node::Folder => FileKind::Folder,
            Node::File(_) => FileKind::File,
            Node::Link(_) => FileKind::Link,
        }
    }

    fn stat(&self, path: &str) -> Result<Option<FileInfo>, PluginError> {
        #[cfg(unix)]
        if self.disk.has(path) {
            return self.disk.stat(path);
        }
        let Some(real) = self.follow(path, false)? else {
            return Ok(None);
        };
        self.check(&real)?;
        Ok(self.entries.get(&real).map(|e| FileInfo {
            kind: Self::kind(&e.node),
            size: match &e.node {
                Node::Folder => 0,
                Node::File(text) | Node::Link(text) => text.len() as u64,
            },
            modified: e.modified,
            stamp: e.written.to_string(),
        }))
    }

    fn read_folder(&self, path: &str) -> Result<Vec<FolderEntry>, PluginError> {
        #[cfg(unix)]
        if self.disk.has(path) {
            return self.disk.read_folder(path);
        }
        let real = self.real(path)?;
        if !matches!(self.node(&real), Some(Node::Folder)) {
            return user(NOT_A_FOLDER);
        }
        let inside = format!("{real}/");
        let entries = self.entries.range(inside.clone()..);
        Ok(entries
            .map_while(|(path, e)| Some((path.strip_prefix(&inside)?, e)))
            .filter(|(name, _)| !name.contains('/'))
            .take(MAX_ENTRIES)
            .map(|(name, e)| FolderEntry {
                name: name.to_owned(),
                kind: Self::kind(&e.node),
            })
            .collect())
    }

    fn read_text(&self, path: &str) -> Result<String, PluginError> {
        #[cfg(unix)]
        if self.disk.has(path) {
            return self.disk.read_text(path);
        }
        match self.node(&self.real(path)?) {
            Some(Node::File(text)) if text.len() > MAX_TEXT => user(TOO_LARGE),
            Some(Node::File(text)) => Ok(text.clone()),
            _ => user(NOT_A_FILE),
        }
    }
}

/// The files of the repositories, in no real folder: until the first is given, reading them fails as without the
/// permission. As on gasho-daemon, only those in a repository are read ([`FakeHost::repository`]).
impl FakeHost {
    /// Makes `path` the folder of a git repository: with a `.git` that has a `HEAD` (of the branch main) and `objects`.
    pub fn repository(&self, path: &str) -> &Self {
        let git = format!("{}/.git", path.trim_end_matches('/'));
        self.repository_file(&format!("{git}/HEAD"), "ref: refs/heads/main\n")
            .repository_folder(&format!("{git}/objects"))
    }

    /// Writes a file, in the place of the one that was there, now by the test's clock. Makes its folders.
    pub fn repository_file(&self, path: &str, text: &str) -> &Self {
        self.put_file(path, Node::File(text.to_owned()))
    }

    /// Makes a folder.
    pub fn repository_folder(&self, path: &str) -> &Self {
        self.put_file(path, Node::Folder)
    }

    /// Makes a link that leads to `to`, from its folder when that is no absolute path.
    pub fn repository_link(&self, path: &str, to: &str) -> &Self {
        self.put_file(path, Node::Link(to.to_owned()))
    }

    /// Reads what is in the folder `root`, by its path as given or its real one, on disk: such as the temporary folder a
    /// test makes repositories in with git, whose later changes are seen. The rules are the same (of a repository, a
    /// worktree or a submodule, or in a git folder), for which no folder around `root` counts. Several can be given.
    ///
    /// Outside them there is what [`FakeHost::repository_file`] was given, which writes nothing in them.
    #[cfg(unix)]
    pub fn repositories_on_disk(&self, root: &std::path::Path) -> &Self {
        self.0.borrow_mut().files.disk.add(root);
        self
    }

    /// Removes a file, or a folder with what it holds.
    pub fn remove_repository_file(&self, path: &str) -> &Self {
        let inside = format!("{path}/");
        let entries = &mut self.0.borrow_mut().files.entries;
        entries.retain(|p, _| p != path && !p.starts_with(&inside));
        self
    }

    /// Whatever is asked of `path` fails with `error`, until it is written again ([`FakeHost::repository_file`]).
    pub fn fail_repository_file(&self, path: &str, error: PluginError) -> &Self {
        self.0.borrow_mut().files.failing.insert(path.to_owned(), error);
        self
    }

    /// The paths the plugin asked for, of any of the functions, in order.
    pub fn files_read(&self) -> Vec<String> {
        self.0.borrow().files.read.clone()
    }

    fn put_file(&self, path: &str, node: Node) -> &Self {
        let now = crate::time::now_of(self);
        self.0.borrow_mut().files.put(path, node, now);
        self
    }

    async fn read_files<T>(
        &self,
        path: &str,
        read: fn(&Fake, &str) -> Result<T, PluginError>,
    ) -> Result<T, PluginError> {
        self.0.borrow_mut().files.read.push(path.to_owned());
        self.delay().await;
        let files = &self.0.borrow().files;
        if files.is_empty() {
            return Err(PluginError::User(not_permitted("files.read")));
        }
        match files.failing.get(path) {
            Some(e) => Err(e.clone()),
            None => read(files, path),
        }
    }
}
