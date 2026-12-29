// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! git for github-review, run only in the clones found in the folders Gasho can start sessions in: a path from a browser
//! never reaches git. A review worktree is review-<repository>-<number> beside the primary checkout (review-<owner>-
//! <repository>-<number> when that name is taken; review-<number> before, still taken as one).

use std::collections::HashMap;

use gasho_plugin::daemon::files::{self, FileInfo, FileKind};
use gasho_plugin::git::{
    Options, Worktree, error_text, parse_github_url, parse_worktrees, resolve, review_number, review_paths, run, words,
};
use gasho_plugin::tasks::map_concurrent;
use gasho_plugin::{ExecError, PluginError, js};
use serde::Serialize;

/// How many git commands run at once over many folders. Starting git can take a third of a second, and a working server
/// can have a hundred folders: one after another, they took longer than a call may wait.
pub const PARALLEL_GIT: usize = 8;

pub fn same_repo(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// A repository of the folders, by its primary checkout.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RepoOption {
    pub path: String,
    /// OWNER/REPO of its origin. Only those on GitHub can be watched.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub github: Option<String>,
}

/// A clone of a repository on GitHub and its worktrees (the primary checkout first), with real paths.
#[derive(Clone)]
pub struct RepoClone {
    pub path: String,
    pub github: String,
    pub worktrees: Vec<Worktree>,
}

/// What finds a pull request's worktree in a clone.
#[derive(Clone, Copy)]
pub struct PrRef<'a> {
    pub number: u32,
    pub branch: &'a str,
    pub fork: bool,
}

/// The worktree of a pull request, as the page gets it.
#[derive(Clone, Serialize)]
pub struct PrWorktree {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// Made for the review, by its name.
    pub review: bool,
    /// Its folder is gone.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub missing: bool,
}

impl RepoClone {
    /// The pull requests that have a review worktree here, under any of its names.
    pub fn review_numbers(&self) -> Vec<u32> {
        let mut numbers = Vec::new();
        for w in &self.worktrees {
            if let Some(n) = review_number(&self.path, &self.github, &w.path)
                && !numbers.contains(&n)
            {
                numbers.push(n);
            }
        }
        numbers
    }

    /// The worktree of a pull request: its review worktree, or else (for one of the same repository) the worktree on its
    /// branch, which may be the primary checkout. One whose folder is gone comes too, to be made again or removed. A
    /// fork's branch name says nothing about a local branch.
    pub fn worktree_of(&self, pr: PrRef) -> Option<PrWorktree> {
        let place = |w: &Worktree, review| PrWorktree {
            path: w.path.clone(),
            branch: w.branch.clone().filter(|b| !b.is_empty()),
            review,
            missing: w.prunable,
        };
        let named = review_paths(&self.path, &self.github, pr.number)
            .iter()
            .find_map(|p| self.worktrees.iter().find(|w| w.path == *p));
        if let Some(w) = named {
            return Some(place(w, true));
        }
        if pr.fork {
            return None;
        }
        let on = || self.worktrees.iter().filter(|w| w.branch.as_deref() == Some(pr.branch));
        let there = on().find(|w| !w.prunable).or_else(|| on().next())?;
        Some(place(there, false))
    }
}

/// Reads with git in the folder `dir`: what it wrote.
pub async fn git(dir: &str, args: &[&str]) -> Result<String, ExecError> {
    run(dir, args.iter().copied(), Options::default()).await
}

/// Runs a git that changes something.
pub async fn write(dir: &str, args: &[&str], timeout_ms: u32) -> Result<(), ExecError> {
    let options = Options {
        write: true,
        timeout_ms,
        ..Options::default()
    };
    run(dir, args.iter().copied(), options).await.map(drop)
}

/// A step that changes something: a failure says which ("… が"), and git's words.
pub async fn step(what: &str, run: impl Future<Output = Result<(), ExecError>>) -> Result<(), PluginError> {
    let ran = run.await;
    ran.map_err(|e| PluginError::user(format!("{what}できませんでした：{}", words(&e))))
}

/// A failure of git that says nothing to the person: for the log.
pub fn failed(e: ExecError) -> PluginError {
    if e.for_person {
        PluginError::user(e.message)
    } else {
        PluginError::internal(e.message)
    }
}

/// Whether there is anything at `path`, a link that leads nowhere too.
pub async fn is_there(path: &str) -> Result<bool, PluginError> {
    Ok(files::stat(path).await?.is_some())
}

/// `path` with its links followed; as it is when nothing is there.
pub async fn real_path(path: &str) -> String {
    match files::real_path(path).await {
        Ok(p) => p,
        Err(_) => resolve("/", path),
    }
}

/// What the folders held when they were listed, used again where git fails the next time.
#[derive(Default)]
pub struct ReposRead {
    /// By folder, its repository's common git dir; None when it is in none.
    commons: HashMap<String, Option<String>>,
    /// By common git dir, its repository; None when it is bare.
    repos: HashMap<String, Option<RepoOption>>,
}

pub struct Repos {
    pub list: Vec<RepoOption>,
    pub read: ReposRead,
    /// The folders (real paths) git failed in, with nothing read there before: what they hold is not known.
    pub unread: Vec<String>,
}

/// The folder of a repository's primary checkout, which `git worktree list` in `dir` says is `listed`. Git works that out
/// from where the common git dir is; a submodule's is in its superproject's .git/modules, and is listed itself then:
/// core.worktree says where the submodule is checked out.
async fn primary_checkout(dir: &str, common: &str, listed: &str) -> Result<String, ExecError> {
    if real_path(common).await != listed {
        return Ok(listed.into());
    }
    let worktree = match git(dir, &["--git-dir", common, "config", "--get", "core.worktree"]).await {
        Ok(out) => js::trim(&out).to_owned(),
        // Not set.
        Err(e) if e.exit_code == Some(1) => String::new(),
        Err(e) => return Err(e),
    };
    Ok(match worktree.as_str() {
        "" => listed.into(),
        w => resolve(common, w),
    })
}

/// The repository whose common git dir is `common`, read in `dir`; None when it is bare.
async fn repository(common: &str, dir: &str) -> Result<Option<RepoOption>, ExecError> {
    let trees = parse_worktrees(&git(dir, &["worktree", "list", "--porcelain"]).await?);
    let Some(primary) = trees.first().filter(|t| !t.bare) else {
        return Ok(None);
    };
    let checkout = primary_checkout(dir, common, &primary.path).await?;
    let github = match git(&checkout, &["remote", "get-url", "origin"]).await {
        Ok(url) => parse_github_url(&url),
        Err(e) if error_text(&e).contains("No such remote") => None,
        Err(e) => return Err(e),
    };
    let path = real_path(&checkout).await;
    Ok(Some(RepoOption { path, github }))
}

/// The repositories in `folders` (those Gasho can start sessions in), one per repository however many of its worktrees
/// are there, by their primary checkout. Folders that are not in a repository and bare repositories are left out. Where
/// git fails without saying so (too slow on a busy working server, say), what `before` found there is used.
pub async fn repo_options(folders: &[String], before: &ReposRead) -> Repos {
    let commons = map_concurrent(folders, PARALLEL_GIT, |dir| async move {
        let common = match git(dir, &["rev-parse", "--git-common-dir"]).await {
            Ok(out) => Some(resolve(dir, js::trim(&out))),
            // A folder gone is in none either.
            Err(e)
                if ["not a git repository", "cannot change to"]
                    .iter()
                    .any(|w| error_text(&e).contains(w)) =>
            {
                None
            }
            Err(_) => return Some((dir.clone(), before.commons.get(dir)?.clone())),
        };
        Some((dir.clone(), common))
    });
    let commons: HashMap<_, _> = commons.await.into_iter().flatten().collect();

    // One folder of each repository, however many of its worktrees are among the folders.
    let mut first: Vec<(&str, &str)> = Vec::new();
    for dir in folders {
        if let Some(Some(common)) = commons.get(dir)
            && !first.iter().any(|(c, _)| c == common)
        {
            first.push((common, dir));
        }
    }
    let repos = map_concurrent(first, PARALLEL_GIT, |(common, dir)| async move {
        let repo = match repository(common, dir).await {
            Ok(repo) => repo,
            Err(_) => before.repos.get(common)?.clone(),
        };
        Some((common.to_owned(), repo))
    });
    let repos: Vec<_> = repos.await.into_iter().flatten().collect();

    // Those on GitHub first: the others cannot be watched.
    let mut list: Vec<RepoOption> = repos.iter().filter_map(|(_, r)| r.clone()).collect();
    list.sort_by(|a, b| {
        let name = |o: &RepoOption| o.github.clone().unwrap_or_else(|| o.path.clone());
        a.github
            .is_none()
            .cmp(&b.github.is_none())
            .then_with(|| js::locale_compare(&name(a), &name(b)))
    });
    let repos: HashMap<_, _> = repos.into_iter().collect();
    let mut unread = Vec::new();
    for dir in folders {
        let known = match commons.get(dir) {
            None => false,
            Some(None) => true,
            Some(Some(common)) => repos.contains_key(common),
        };
        if !known {
            unread.push(real_path(dir).await);
        }
    }
    let read = ReposRead { commons, repos };
    Repos { list, read, unread }
}

/// What is at `path`, its links followed.
async fn stat(path: &str) -> Option<FileInfo> {
    let info = files::stat(path).await.ok()??;
    if info.kind != FileKind::Link {
        return Some(info);
    }
    files::stat(&files::real_path(path).await.ok()?).await.ok()?
}

/// What `git worktree list` of a clone depends on, read without starting git (which takes seconds for a few dozen clones
/// on a busy working server): each worktree's HEAD (the branch it is on), the files of the linked worktrees (one added,
/// removed or moved), and whether the folder each gitdir points to is there (git lists one removed by hand as prunable,
/// and writes nothing then). Git writes each file anew, so a change changes the file. None when the clone's .git is not a
/// folder (a submodule, --separate-git-dir): git is asked every time.
pub async fn worktrees_stamp(primary: &str) -> Option<String> {
    let dir = format!("{primary}/.git");
    if stat(&dir).await?.kind != FileKind::Folder {
        return None;
    }
    let of = |path: String| async move {
        stat(&path)
            .await
            .map_or_else(|| "-".into(), |i| format!("{}:{}:{}", i.stamp, i.modified, i.size))
    };
    let linked = format!("{dir}/worktrees");
    let names = files::read_folder(&linked).await.unwrap_or_default();
    let mut parts = vec![of(format!("{dir}/HEAD")).await, of(linked.clone()).await];
    let trees = map_concurrent(names, PARALLEL_GIT, |entry| {
        let own = format!("{linked}/{}", entry.name);
        async move {
            // gitdir holds the worktree's .git file, relative to its own folder with worktree.useRelativePaths.
            let to = files::read_text(&format!("{own}/gitdir")).await.unwrap_or_default();
            let there = match js::trim(&to) {
                "" => false,
                to => matches!(files::stat(&resolve(&own, to)).await, Ok(Some(_))),
            };
            let (head, gitdir) = (of(format!("{own}/HEAD")).await, of(format!("{own}/gitdir")).await);
            format!("{}|{head}|{gitdir}|{there}", entry.name)
        }
    });
    parts.extend(trees.await);
    Some(parts.join("|"))
}

/// The clone of the repository `github` at `path` as it is now: its worktrees, with real paths.
pub async fn read_clone(path: &str, github: &str) -> Result<RepoClone, ExecError> {
    let mut worktrees = parse_worktrees(&git(path, &["worktree", "list", "--porcelain"]).await?);
    for (i, w) in worktrees.iter_mut().enumerate() {
        // The first is the primary checkout, by its folder: git gives a submodule's git folder there (primary_checkout).
        w.path = if i == 0 { path.into() } else { real_path(&w.path).await };
    }
    Ok(RepoClone {
        path: path.into(),
        github: github.into(),
        worktrees,
    })
}
