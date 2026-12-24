// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Making the review worktree of a pull request, and what Claude Code would read in it. A pull request of the same
//! repository gets a local branch of its name that tracks origin's, so that the reviewer can push to it; one from a fork
//! is checked out at its head, detached, to read and test.

use gasho_plugin::daemon::files;
use gasho_plugin::git::{is_commit_id, owned_review_path, review_name, review_path, review_paths, words};
use gasho_plugin::text::{js_head, js_len};
use gasho_plugin::{ExecError, PluginError, js};
use serde::Serialize;

use crate::daemon::git::{PrRef, RepoClone, git, is_there, real_path, step, write};
use crate::daemon::remove::{self, Remove};

/// A pull request in the clone its worktree is made or removed in.
pub struct Target {
    pub clone: RepoClone,
    /// OWNER/REPO, as it was asked for.
    pub repo: String,
    pub number: u32,
    pub branch: String,
    pub fork: bool,
    /// The commit at its head, as GitHub has it now.
    pub head: Option<String>,
}

impl Target {
    pub fn pr(&self) -> PrRef<'_> {
        PrRef {
            number: self.number,
            branch: &self.branch,
            fork: self.fork,
        }
    }

    /// Fetches its head.
    pub async fn fetch(&self, dir: &str, timeout_ms: u32) -> Result<(), ExecError> {
        let head = format!("refs/pull/{}/head", self.number);
        write(dir, &["fetch", "origin", &head], timeout_ms).await
    }
}

/// A commit id as git and GitHub write it (SHA-1, or SHA-256), and never an option.
pub fn commit_id(text: Option<&str>) -> Option<&str> {
    text.filter(|t| is_commit_id(t) && matches!(t.len(), 40 | 64))
}

pub async fn has_here(dir: &str, commit: &str) -> bool {
    git(dir, &["cat-file", "-e", &format!("{commit}^{{commit}}")])
        .await
        .is_ok()
}

/// Whether git takes a name from GitHub as a branch, and never as an option.
fn is_branch_name(b: &str) -> bool {
    let bad = |c: char| js::is_space(c) || matches!(c, '~' | '^' | ':' | '?' | '*' | '[' | '\\' | '\0');
    !(b.is_empty()
        || js_len(b) > 250
        || b.starts_with(['-', '/'])
        || b.contains(bad)
        || ["..", "@{", "//"].iter().any(|w| b.contains(w))
        || b.ends_with(".lock")
        || b.ends_with('/'))
}

/// The worktree of a pull request, made or found (Created of ../types.ts).
#[derive(Serialize)]
pub struct Created {
    path: String,
    /// False: it was there already.
    created: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    branch: Option<String>,
    /// Why it was made otherwise than README says.
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
}

async fn made(dest: &str, branch: Option<&str>, note: Option<String>) -> Created {
    Created {
        path: real_path(dest).await,
        created: true,
        branch: branch.map(Into::into),
        note,
    }
}

const FETCH_MS: u32 = 60_000;
/// Of a git that only writes a setting or a branch.
const WRITE_MS: u32 = 15_000;
const ADDING: &str = "worktree を作ることが";

/// Forgets the pull request's worktree whose folder is gone, if there is one. Only once what the new one is made at has
/// been fetched: one whose branch went from origin, and whose head cannot be fetched either, would otherwise lose its
/// local branch, and still get no worktree.
async fn remove_gone(t: &Target, gone: Option<&str>) -> Result<(), PluginError> {
    let Some(path) = gone else { return Ok(()) };
    match remove::remove(t, &Remove::default()).await {
        Ok(_) => Ok(()),
        Err(PluginError::User(why)) => Err(PluginError::user(format!(
            "{path} のフォルダーは消えていますが、git に残っているものを片付けられないので、作り直しません。{why}"
        ))),
        Err(e) => Err(e),
    }
}

/// Makes it at the pull request's head, detached: at the commit GitHub says is its head, not FETCH_HEAD, which any other
/// fetch in the clone meanwhile (another pull request's worktree being made, an editor's) writes too. `failed`: why
/// origin's branch could not be fetched, when this is made instead.
async fn detached(t: &Target, dest: &str, gone: Option<&str>, failed: Option<&str>) -> Result<(), PluginError> {
    let cannot = |why: String| {
        PluginError::user(match failed {
            Some(f) => format!(
                "origin の {} を取ってくることができませんでした：{f}（{why}）",
                t.branch
            ),
            None => why,
        })
    };
    let (dir, number) = (&t.clone.path, t.number);
    let head = commit_id(t.head.as_deref()).ok_or_else(|| {
        cannot(format!(
            "Pull request #{number} の head の commit が分からないので、worktree を作りません。"
        ))
    })?;
    t.fetch(dir, FETCH_MS).await.map_err(|e| {
        cannot(format!(
            "Pull request の head を取ってくることができませんでした：{}",
            words(&e)
        ))
    })?;
    if !has_here(dir, head).await {
        return Err(cannot(format!(
            "Pull request #{number} の head が、GitHub から読んだあとに変わりました。もう一度作ってください。"
        )));
    }
    remove_gone(t, gone).await?;
    step(
        ADDING,
        write(dir, &["worktree", "add", "--detach", dest, head], FETCH_MS),
    )
    .await
}

/// Where the worktree is made: its name, or the one with the owner when that is taken. What is there is no worktree of
/// this clone's (it would have been found), and is not used.
async fn free_path(clone: &RepoClone, number: u32) -> Result<String, PluginError> {
    let mut names = vec![review_path(&clone.path, &clone.github, number)];
    names.extend(owned_review_path(&clone.path, &clone.github, number));
    for name in &names {
        // An error tells of something there that is in no repository.
        if let Ok(None) = files::stat(name).await {
            return Ok(name.clone());
        }
    }
    Err(PluginError::user(format!(
        "{} がもうあります。この repo の worktree ではないので、使いません。名前を変えるか消してから、もう一度作ってください。",
        names.join(" と ")
    )))
}

/// Makes the review worktree of a pull request in its clone, or finds the worktree it has. One of the same repository is
/// on a local branch of its name, tracking origin's (made now, or one there already that has nothing origin lacks). One
/// from a fork is at its head, detached; so is one whose branch is gone from origin (merged and deleted), and one whose
/// local branch has commits origin lacks (the author rewrote the branch, or they are someone's work), which stays as it
/// is. A worktree whose folder is gone is removed first, as "片付ける" removes it, whatever its name.
pub async fn create(t: &Target) -> Result<Created, PluginError> {
    let found = t.clone.worktree_of(t.pr());
    if let Some(there) = found.as_ref().filter(|w| !w.missing) {
        return Ok(Created {
            path: there.path.clone(),
            created: false,
            branch: there.branch.clone(),
            note: None,
        });
    }
    let gone = found.as_ref().map(|w| w.path.as_str());
    let dest = &free_path(&t.clone, t.number).await?;
    if t.fork {
        detached(t, dest, gone, None).await?;
        return Ok(made(dest, None, None).await);
    }

    let (dir, branch) = (&t.clone.path, t.branch.as_str());
    if !is_branch_name(branch) {
        let name = js_head(branch, 100);
        return Err(PluginError::user(format!("ブランチ名「{name}」を git で扱えません。")));
    }
    let (local, remote) = (format!("refs/heads/{branch}"), format!("refs/remotes/origin/{branch}"));
    let (local, remote) = (local.as_str(), remote.as_str());
    if let Err(e) = write(dir, &["fetch", "origin", &format!("+{local}:{remote}")], FETCH_MS).await {
        // GitHub keeps refs/pull/<number>/head after the branch is gone.
        let why = words(&e);
        detached(t, dest, gone, Some(&why)).await?;
        let note = format!(
            "origin の {branch} を取ってこられなかったので（{why}）、Pull request の head を detached HEAD で取ってきました。"
        );
        return Ok(made(dest, None, Some(note)).await);
    }
    remove_gone(t, gone).await?;

    // The upstream is set by hand: --track takes only a branch the clone fetches (not so in a clone of one branch).
    let track = || async {
        let set = async {
            write(dir, &["config", &format!("branch.{branch}.remote"), "origin"], WRITE_MS).await?;
            write(dir, &["config", &format!("branch.{branch}.merge"), local], WRITE_MS).await
        };
        let what = format!("ローカルの {branch} に origin の {branch} を追わせることが");
        step(&what, set).await
    };
    if git(dir, &["show-ref", "--verify", "--quiet", local]).await.is_err() {
        let add = ["worktree", "add", "--no-track", "-b", branch, dest, remote];
        step(ADDING, write(dir, &add, FETCH_MS)).await?;
        track().await?;
        return Ok(made(dest, Some(branch), None).await);
    }
    // A local branch of that name, on no worktree (else it was found above): moved up to origin's, unless it has commits
    // origin lacks. Those may be the author's from before a force push, or someone's work: neither is lost, nor pushed.
    if git(dir, &["merge-base", "--is-ancestor", local, remote]).await.is_err() {
        step(
            ADDING,
            write(dir, &["worktree", "add", "--detach", dest, remote], FETCH_MS),
        )
        .await?;
        let note = format!(
            "ローカルのブランチ {branch} に origin に無い commit があるので、そのままにして、origin の {branch} を detached HEAD で取ってきました。push するときは git push origin HEAD:{branch} です。"
        );
        return Ok(made(dest, None, Some(note)).await);
    }
    let up = ["branch", "--force", "--no-track", branch, remote];
    let what = format!("ローカルの {branch} を origin に合わせることが");
    step(&what, write(dir, &up, FETCH_MS)).await?;
    track().await?;
    step(ADDING, write(dir, &["worktree", "add", dest, branch], FETCH_MS)).await?;
    Ok(made(dest, Some(branch), None).await)
}

/// What Claude Code reads from the top of a session's folder as it starts: the project's settings (hooks, commands,
/// agents, skills…), its instructions, and its MCP servers.
const PROJECT_FILES: [&str; 4] = [".claude/", "CLAUDE.md", "CLAUDE.local.md", ".mcp.json"];

#[derive(Serialize)]
pub struct ProjectFiles {
    path: String,
    files: Vec<&'static str>,
}

/// Which of PROJECT_FILES the review worktree of a pull request has at its top, as Claude Code would find them now.
pub async fn project_files(clone: &RepoClone, number: u32) -> Result<ProjectFiles, PluginError> {
    let paths = review_paths(&clone.path, &clone.github, number);
    let is_worktree = |p: &String| clone.worktrees.iter().any(|w| w.path == *p);
    let Some(path) = paths.into_iter().find(is_worktree) else {
        let name = review_name(&clone.github, number);
        return Err(PluginError::user(format!(
            "Pull request #{number} のレビュー用の worktree（{name}）はありません。"
        )));
    };
    if !is_there(&path).await? {
        return Err(PluginError::user(format!("{path} がありません。")));
    }
    let mut files = Vec::new();
    for file in PROJECT_FILES {
        if is_there(&format!("{path}/{}", file.trim_end_matches('/'))).await? {
            files.push(file);
        }
    }
    Ok(ProjectFiles { path, files })
}
