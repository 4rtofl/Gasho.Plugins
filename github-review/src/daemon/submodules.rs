// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The submodules of a worktree, and the git folders that hold their commits: what a worktree takes with it when it is
//! removed, and `git status` in it does not tell.

use std::collections::HashSet;
use std::time::Duration;

use gasho_plugin::daemon::files::{self, FileKind, FolderEntry};
use gasho_plugin::daemon::process::{self, SpawnOptions};
use gasho_plugin::tasks::map_concurrent;
use gasho_plugin::time::with_timeout;
use gasho_plugin::{ExecError, PluginError};

use crate::daemon::git::{PARALLEL_GIT, failed, is_there};

/// The submodules of a worktree and those inside them, by their path from it.
#[derive(Default)]
pub struct Submodules {
    pub checked_out: Vec<String>,
    /// The folders of the others that hold files.
    pub strays: Vec<Stray>,
}

pub struct Stray {
    /// Its path and "/".
    pub folder: String,
    /// The files in it, by their path from it.
    pub files: Vec<String>,
}

/// The text of a path as git writes it on a line: as it is, or in quotes with what C escapes.
fn unquote(path: &str) -> String {
    let Some(quoted) = path.strip_prefix('"').and_then(|p| p.strip_suffix('"')) else {
        return path.into();
    };
    let mut bytes = quoted.bytes().peekable();
    let mut out = Vec::new();
    while let Some(b) = bytes.next() {
        if b != b'\\' {
            out.push(b);
            continue;
        }
        out.push(match bytes.next() {
            Some(b'a') => 7,
            Some(b'b') => 8,
            Some(b't') => b'\t',
            Some(b'n') => b'\n',
            Some(b'v') => 11,
            Some(b'f') => 12,
            Some(b'r') => b'\r',
            Some(d @ b'0'..=b'7') => {
                let mut byte = d - b'0';
                for _ in 0..2 {
                    if let Some(d) = bytes.next_if(|b| matches!(b, b'0'..=b'7')) {
                        byte = byte.wrapping_mul(8) + (d - b'0');
                    }
                }
                byte
            }
            Some(other) => other,
            None => break,
        });
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The paths of the submodules in the index of the worktree `dir`. The index has a line for each file, more than git's
/// other answers: it is read a line at a time.
async fn in_index(dir: &str) -> Result<Vec<String>, ExecError> {
    let args = ["-C", dir, "ls-files", "--stage"].map(str::to_owned);
    let env = [("LC_ALL", "C"), ("GIT_OPTIONAL_LOCKS", "0")].map(|(k, v)| (k.into(), v.into()));
    let options = SpawnOptions {
        env: env.into(),
        ..SpawnOptions::default()
    };
    let read = async {
        let mut git = process::spawn("git", args.clone(), options)?.max_stdout(usize::MAX);
        let (mut paths, mut seen) = (Vec::new(), HashSet::new());
        while let Some(line) = git.next_line().await? {
            // "<mode> <id> <stage>\t<path>": one in conflict has several.
            if let Some((_, path)) = line.strip_prefix("160000 ").and_then(|l| l.split_once('\t')) {
                let path = unquote(path);
                if seen.insert(path.clone()) {
                    paths.push(path);
                }
            }
        }
        let status = git.wait().await;
        if status.success() {
            return Ok(paths);
        }
        Err(ExecError::exited(status.code.unwrap_or(-1), "", git.stderr()))
    };
    let read = with_timeout(Duration::from_secs(15), read).await;
    read.unwrap_or_else(|_| Err(ExecError::killed("git")))
        .map_err(|e| e.of_command("git", &args))
}

/// Those of the worktree `dir`, which is at `under` (with "/") of the worktree they are told from.
pub async fn submodules_in(dir: &str, under: &str) -> Result<Submodules, PluginError> {
    let paths = in_index(dir).await.map_err(failed)?;
    let found = map_concurrent(&paths, PARALLEL_GIT, |path| async move {
        let (at, folder) = (format!("{dir}/{path}"), format!("{under}{path}/"));
        let mut found = Submodules::default();
        // Nothing, or a file or a link in place of its folder: git status tells that, and only that goes.
        if files::stat(&at).await?.is_none_or(|f| f.kind != FileKind::Folder) {
            return Ok(found);
        }
        if is_there(&format!("{at}/.git")).await? {
            let mut inside = Box::pin(submodules_in(&at, &folder)).await?;
            inside.checked_out.insert(0, format!("{under}{path}"));
            return Ok(inside);
        }
        let mut files = Vec::new();
        files_in(&at, "", &mut files).await?;
        if !files.is_empty() {
            found.strays.push(Stray { folder, files });
        }
        Ok(found)
    });
    let mut all = Submodules::default();
    for found in found.await {
        let found: Submodules = found?;
        all.checked_out.extend(found.checked_out);
        all.strays.extend(found.strays);
    }
    Ok(all)
}

/// What a folder holds. An error when that may not be all of it: nothing is removed then.
async fn all_in(dir: &str) -> Result<Vec<FolderEntry>, PluginError> {
    const MOST: usize = 10_000;
    let entries = files::read_folder(dir).await?;
    if entries.len() >= MOST {
        return Err(PluginError::user(format!(
            "{dir} に {MOST} 個以上のファイルがあって、すべてを確かめられないので、片付けません。"
        )));
    }
    Ok(entries)
}

/// Puts the files in the folder `dir` and those inside it, by their path from it, after `under`.
async fn files_in(dir: &str, under: &str, into: &mut Vec<String>) -> Result<(), PluginError> {
    for e in all_in(dir).await? {
        let name = format!("{under}{}", e.name);
        if e.kind == FileKind::Folder {
            Box::pin(files_in(&format!("{dir}/{}", e.name), &format!("{name}/"), into)).await?;
        } else {
            into.push(name);
        }
    }
    Ok(())
}

/// A submodule's git folder, which holds its commits.
pub struct ModuleDir {
    /// The submodule's name (its path, unless .gitmodules says otherwise), after those it is inside.
    pub name: String,
    pub dir: String,
}

/// Puts the git folders of submodules in `modules` of a git folder, those of submodules not checked out now too.
pub async fn module_dirs(modules: &str, under: &str, into: &mut Vec<ModuleDir>) -> Result<(), PluginError> {
    if !is_there(modules).await? {
        return Ok(());
    }
    for e in all_in(modules).await? {
        if e.kind != FileKind::Folder {
            continue;
        }
        let (dir, name) = (format!("{modules}/{}", e.name), format!("{under}{}", e.name));
        let under = format!("{name}/");
        // A name may hold "/" (libs/sub): a folder that is no git folder holds others.
        let inside = if is_there(&format!("{dir}/HEAD")).await? {
            let inside = format!("{dir}/modules");
            into.push(ModuleDir { name, dir });
            inside
        } else {
            dir
        };
        Box::pin(module_dirs(&inside, &under, into)).await?;
    }
    Ok(())
}
