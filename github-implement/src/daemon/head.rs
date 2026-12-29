// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A worktree's HEAD commit, which tells the merged pull requests of its branch from those merged before from a branch of
//! the same name ([`crate::gh::Items::parse`]), and its branch. git runs only in a folder Gasho can start sessions in
//! (`host::folders`: those Claude Code trusts): the worktree's folders from the browser are only compared with them and
//! with what git lists. Claude Code trusts a repository's main worktree rather than each of its worktrees, so they are
//! mostly found in its list.

use std::collections::BTreeMap;

use gasho_plugin::daemon::host;
use gasho_plugin::daemon::process::{self, RunOptions};
use gasho_plugin::git::{is_commit_id, parse_worktrees};

/// `path` without the "/" at its end.
pub fn trim_slash(path: &str) -> &str {
    if path.len() > 1 {
        path.trim_end_matches('/')
    } else {
        path
    }
}

/// A worktree as git lists it.
#[derive(Clone, Debug)]
pub struct Listed {
    pub head: String,
    /// None when its HEAD is detached.
    pub branch: Option<String>,
}

/// The lists of one operation: one git run per repository however many of its worktrees are asked about.
#[derive(Default)]
pub struct Lists(BTreeMap<String, BTreeMap<String, Listed>>);

impl Lists {
    /// The worktree at `worktree`, whose main worktree is `repo_dir`; None when no folder of Gasho's lists it.
    pub async fn find(&mut self, worktree: &str, repo_dir: Option<&str>) -> Option<Listed> {
        let asked = [Some(worktree), repo_dir.filter(|d| !d.is_empty())];
        for folder in host::folders() {
            let dir = trim_slash(&folder);
            if !asked.iter().flatten().any(|a| trim_slash(a) == dir) {
                continue;
            }
            if !self.0.contains_key(dir) {
                self.0.insert(dir.into(), list(dir).await);
            }
            if let Some(w) = self.0[dir].get(trim_slash(worktree)) {
                return Some(w.clone());
            }
        }
        None
    }
}

/// The worktrees that git lists in `dir`, by their top folders; none when it fails, as the log says.
async fn list(dir: &str) -> BTreeMap<String, Listed> {
    let options = RunOptions {
        env: vec![("GIT_OPTIONAL_LOCKS".into(), "0".into())],
        timeout_ms: Some(10_000),
        ..RunOptions::default()
    };
    match process::run("git", ["-C", dir, "worktree", "list", "--porcelain"], options).await {
        Ok(out) => parse_worktrees(&out.stdout)
            .into_iter()
            .filter_map(|w| {
                let head = w.head.filter(|h| is_commit_id(h))?;
                let listed = Listed { head, branch: w.branch };
                Some((trim_slash(&w.path).to_owned(), listed))
            })
            .collect(),
        Err(e) => {
            crate::core::log(&format!("could not list the worktrees of {dir}"), &e);
            BTreeMap::new()
        }
    }
}
