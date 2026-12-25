// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! git, for the parts that read repositories: `git worktree list --porcelain`, the GitHub repository of a remote, the
//! names of the review worktrees that github-review makes (kanban and github-implement know them by their name), and
//! ([`run`], in the daemon part) running git and the words of its failures.
//!
//! What each function takes and gives is what the plugins' TypeScript did (sdk/tests/git.rs).

use crate::error::ExecError;
use crate::js;
use crate::text::js_head;

// ---- what git gives ----

/// A worktree of `git worktree list --porcelain`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Worktree {
    pub path: String,
    /// The commit it is on.
    pub head: Option<String>,
    /// None when its HEAD is detached.
    pub branch: Option<String>,
    pub detached: bool,
    pub bare: bool,
    pub locked: bool,
    /// git still has it, but its folder is gone.
    pub prunable: bool,
}

/// The worktrees of `git worktree list --porcelain`: the primary checkout first.
pub fn parse_worktrees(porcelain: &str) -> Vec<Worktree> {
    let mut all: Vec<Worktree> = Vec::new();
    for line in porcelain.split('\n') {
        if let Some(path) = line.strip_prefix("worktree ") {
            all.push(Worktree {
                path: path.into(),
                ..Worktree::default()
            });
            continue;
        }
        let Some(last) = all.last_mut() else { continue };
        if let Some(head) = line.strip_prefix("HEAD ") {
            last.head = Some(head.into());
        } else if let Some(branch) = line.strip_prefix("branch refs/heads/") {
            last.branch = Some(branch.into());
        } else {
            // "locked" and "prunable" may say why after a space.
            match line.split_once(' ').map_or(line, |(word, _)| word) {
                "locked" => last.locked = true,
                "prunable" => last.prunable = true,
                _ if line == "bare" => last.bare = true,
                _ if line == "detached" => last.detached = true,
                _ => {}
            }
        }
    }
    all
}

/// Whether `text` is a whole commit id as git writes it (40 to 64 hex digits, in lower case).
pub fn is_commit_id(text: &str) -> bool {
    (40..=64).contains(&text.len()) && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// OWNER/REPO of a GitHub remote (https, optionally with credentials, or ssh); never the URL itself, which may hold a
/// token.
pub fn parse_github_url(url: &str) -> Option<String> {
    const HOST: &str = "github.com";
    let url = js::trim(url);
    let part = |s: &str| !s.is_empty() && !s.contains(js::is_space);
    url.match_indices(HOST).find_map(|(at, _)| {
        let rest = url[at + HOST.len()..].strip_prefix([':', '/'])?;
        let (owner, repo) = rest.split_once('/')?;
        let repo = repo.strip_suffix('/').unwrap_or(repo);
        // A repository's name is never empty: ".git" alone is one.
        let repo = repo.strip_suffix(".git").filter(|r| !r.is_empty()).unwrap_or(repo);
        (part(owner) && part(repo) && !repo.contains('/')).then(|| format!("{owner}/{repo}"))
    })
}

// ---- review worktrees ----

/// The folder that holds `path` (an absolute path).
pub fn dirname(path: &str) -> &str {
    let path = path.trim_end_matches('/');
    match path.rfind('/') {
        Some(at) => match path[..at].trim_end_matches('/') {
            "" => "/",
            dir => dir,
        },
        None => "/",
    }
}

/// The last name of `path`.
pub fn basename(path: &str) -> &str {
    let path = path.trim_end_matches('/');
    path.rsplit('/').next().unwrap_or(path)
}

/// `path` from the folder `dir` (an absolute path), without "." and "..", as `path.resolve(dir, path)` of Node.js: git
/// answers with paths from the folder it ran in. It follows no links.
pub fn resolve(dir: &str, path: &str) -> String {
    let dir = if path.starts_with('/') { "" } else { dir };
    let mut names: Vec<&str> = Vec::new();
    for name in dir.split('/').chain(path.split('/')) {
        match name {
            "" | "." => {}
            ".." => drop(names.pop()),
            name => names.push(name),
        }
    }
    format!("/{}", names.join("/"))
}

/// The folder `name` beside `path`.
fn beside(path: &str, name: &str) -> String {
    format!("{}/{name}", dirname(path).trim_end_matches('/'))
}

/// The repository's name in a review worktree's name: REPO of OWNER/REPO, keeping only what GitHub allows in one
/// (letters, digits, ".", "-", "_"), so that the folder's name is safe whatever origin says.
pub fn repo_name(github: &str) -> String {
    let name = github.rsplit('/').next().unwrap_or_default();
    let kept: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .collect();
    kept.trim_start_matches('.').into()
}

/// OWNER of OWNER/REPO, kept to what GitHub allows in one (letters, digits, "-").
fn owner_name(github: &str) -> String {
    let owner = github.split('/').next().unwrap_or_default();
    owner
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect()
}

/// The name of the folder of a pull request's review worktree: `review-<repository>-<number>`.
pub fn review_name(github: &str, number: u32) -> String {
    match repo_name(github).as_str() {
        "" => format!("review-{number}"),
        repo => format!("review-{repo}-{number}"),
    }
}

/// The review worktree a pull request gets now, beside the primary checkout.
pub fn review_path(primary: &str, github: &str, number: u32) -> String {
    beside(primary, &review_name(github, number))
}

/// The one it gets when that name is taken, as by a clone of another owner's repository of the same name:
/// `review-<owner>-<repository>-<number>`.
pub fn owned_review_path(primary: &str, github: &str, number: u32) -> Option<String> {
    let (owner, repo) = (owner_name(github), repo_name(github));
    (!owner.is_empty() && !repo.is_empty()).then(|| beside(primary, &format!("review-{owner}-{repo}-{number}")))
}

/// The one made before the name held the repository's: `review-<number>`.
pub fn legacy_review_path(primary: &str, number: u32) -> String {
    beside(primary, &format!("review-{number}"))
}

/// Where a pull request's review worktree may be: the name it gets now first, then the one with the owner, then the
/// one from before.
pub fn review_paths(primary: &str, github: &str, number: u32) -> Vec<String> {
    let mut paths = vec![review_path(primary, github, number)];
    paths.extend(owned_review_path(primary, github, number));
    paths.push(legacy_review_path(primary, number));
    paths
}

/// What a review worktree's name says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReviewFolder<'a> {
    /// `<repository>` or `<owner>-<repository>`; None in a name from before (`review-<number>`).
    pub repo: Option<&'a str>,
    /// The pull request's; 0 is none.
    pub number: u32,
}

/// Reads the name of a folder as a review worktree's; None when it is not one.
pub fn review_folder(name: &str) -> Option<ReviewFolder<'_>> {
    let rest = name.strip_prefix("review-")?;
    let (repo, number) = match rest.rsplit_once('-') {
        Some((repo, number)) => (Some(repo), number),
        None => (None, rest),
    };
    let named = repo.is_none_or(|r| !r.is_empty() && !r.contains(js::ends_line));
    let digits = (1..=9).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit());
    (named && digits)
        .then(|| number.parse().ok())?
        .map(|number| ReviewFolder { repo, number })
}

/// The pull request whose review worktree in the clone at `primary` of `github` is at `path`: github-review's, which
/// takes only the names it writes.
pub fn review_number(primary: &str, github: &str, path: &str) -> Option<u32> {
    let n = review_folder(basename(path))?.number;
    (n >= 1 && review_paths(primary, github, n).iter().any(|p| p == path)).then_some(n)
}

/// The same with the names in any case: kanban's, which has the repository's name from GitHub, where github-review
/// takes it from origin.
pub fn review_number_any_case(primary: &str, github: &str, path: &str) -> Option<u32> {
    let folder = review_folder(basename(path))?;
    let name = repo_name(github).to_lowercase();
    let named = folder.repo.is_none_or(|r| {
        let r = r.to_lowercase();
        r == name || r == format!("{}-{name}", owner_name(github).to_lowercase())
    });
    (folder.number >= 1 && named && dirname(path) == dirname(primary)).then_some(folder.number)
}

// ---- running git ----

/// How long git may run, and what it may write.
#[cfg(feature = "daemon")]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// Whether it changes something. A read takes no optional locks: `git status` would otherwise refresh the index.
    pub write: bool,
    pub timeout_ms: u32,
    /// In bytes, of each of stdout and stderr.
    pub max_output: u32,
}

#[cfg(feature = "daemon")]
impl Default for Options {
    /// A read of up to 15 seconds and 8 MiB.
    fn default() -> Self {
        Self {
            write: false,
            timeout_ms: 15_000,
            max_output: 8 * 1024 * 1024,
        }
    }
}

/// What git writes in the folder `dir`, with stable English output. A failure is in the words exec of plugin API 1 had
/// ([`ExecError::of_command`]).
#[cfg(feature = "daemon")]
pub async fn run<A: Into<String>>(
    dir: &str,
    args: impl IntoIterator<Item = A>,
    options: Options,
) -> Result<String, ExecError> {
    use crate::daemon::process;

    let mut all = vec!["-C".to_owned(), dir.to_owned()];
    all.extend(args.into_iter().map(Into::into));
    let mut env = vec![("LC_ALL".to_owned(), "C".to_owned())];
    if !options.write {
        env.push(("GIT_OPTIONAL_LOCKS".into(), "0".into()));
    }
    let run = process::RunOptions {
        env,
        timeout_ms: Some(options.timeout_ms),
        max_output: Some(options.max_output),
        ..process::RunOptions::default()
    };
    match process::run("git", all.clone(), run).await {
        Ok(out) => Ok(out.stdout),
        Err(e) => Err(e.of_command("git", &all)),
    }
}

/// What a failed git wrote and how it ended, raw.
pub fn error_text(e: &ExecError) -> String {
    format!("{}\n{}", e.stderr, e.message)
}

/// git's own words for a failure, for the person: its first line that says an error, or else its first.
pub fn words(e: &ExecError) -> String {
    if e.killed {
        return "git が時間内に終わりませんでした。".into();
    }
    let text = error_text(e);
    let lines = || {
        text.split('\n')
            .map(js::trim)
            .filter(|l| !l.is_empty() && !l.starts_with("Command failed") && !l.starts_with("hint:"))
    };
    let line = lines()
        .find(|l| l.starts_with("fatal:") || l.starts_with("error:"))
        .or_else(|| lines().next());
    js_head(line.unwrap_or("原因が分かりません"), 300)
}
