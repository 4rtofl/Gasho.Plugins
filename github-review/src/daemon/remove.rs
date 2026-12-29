// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Removing the review worktree of a pull request ("片付ける"): never with what would be lost, unless the person saw it.

use std::fmt::Write;

use gasho_plugin::daemon::files;
use gasho_plugin::daemon::github::{self, ReadOptions};
use gasho_plugin::git::{basename, parse_github_url, parse_worktrees, resolve, review_name, words};
use gasho_plugin::tasks::map_concurrent;
use gasho_plugin::{ExecError, PluginError, js};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::daemon::gh;
use crate::daemon::git::{PARALLEL_GIT, PrWorktree, RepoClone, failed, git, is_there, real_path, step, write};
use crate::daemon::submodules::{ModuleDir, Submodules, module_dirs, submodules_in};
use crate::daemon::worktrees::{Target, commit_id, has_here};

/// Files shown with "片付ける", at most: the rest are counted.
const SHOWN_FILES: usize = 50;

#[derive(Default)]
pub struct Remove<'a> {
    /// The `token` of an answer that listed what would be lost, which the person agreed to lose.
    pub agreed: Option<&'a str>,
    /// Only says what would go.
    pub check: bool,
    /// The worktree on the pull request's branch counts too, whatever its name (a merge asked to clean it up).
    pub any_name: bool,
}

/// What was removed, or would be (Removed of ../types.ts).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Removed {
    path: String,
    /// The local branch removed with it.
    #[serde(skip_serializing_if = "Option::is_none")]
    branch: Option<String>,
    /// False: not yet (only checked, or files would go that the person has not agreed to lose).
    removed: bool,
    /// What no commit holds and goes with the worktree, the first of it.
    files: Vec<String>,
    file_count: usize,
    /// What the person agrees to with `files`: they go only while they are the same.
    #[serde(skip_serializing_if = "Option::is_none")]
    token: Option<String>,
}

fn refuse<T>(why: String) -> Result<T, PluginError> {
    Err(PluginError::User(why))
}

fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n').filter(|l| !l.is_empty())
}

/// In the order of the texts of JavaScript, by UTF-16: the page may hold a token from the daemon part in TypeScript.
fn sort(texts: &mut [String]) {
    texts.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
}

/// Whether GitHub has a commit in a repository (OWNER/REPO); an error is why it cannot be read, for the person.
async fn on_github(repo: &str, commit: &str) -> Result<bool, String> {
    let options = ReadOptions {
        repo: Some(repo.into()),
        timeout_ms: Some(20_000),
        ..ReadOptions::default()
    };
    match github::read(gh::commit_args(repo, commit), options).await {
        Ok(out) => gh::parse_commit(&out.stdout, commit).map_err(|e| gh::unreadable(&e)),
        Err(e) => Err(gh::words(&e)),
    }
}

/// The commit a worktree was made at, which was then the pull request's head: the first entry of the reflog of its HEAD
/// (`reflog`, read in `dir`), which `git worktree add` writes without a message. None once git has let that entry
/// expire, as the first one left may be a commit made in the worktree; nor when the newest entry is not `tip` (when
/// given).
async fn made_at(dir: &str, reflog: &str, tip: Option<&str>) -> Option<String> {
    let log = ["log", "--walk-reflogs", "--format=%H %gs", reflog, "--"];
    let out = git(dir, &log).await.ok()?;
    let entries: Vec<&str> = lines(&out).map(|l| l.trim_end_matches(js::is_space)).collect();
    if let Some(tip) = tip
        && entries.first().is_none_or(|e| e.split(' ').next() != Some(tip))
    {
        return None;
    }
    commit_id(entries.last().copied()).map(Into::into)
}

/// The folder git keeps a linked worktree's own files in (its HEAD, its index, the git folders of its submodules):
/// worktrees/<id> of the clone's git folder. Once the worktree's folder is gone, the one that says it was there.
async fn admin_dir(clone: &RepoClone, wt: &PrWorktree) -> Result<String, PluginError> {
    if !wt.missing {
        let dir = git(&wt.path, &["rev-parse", "--absolute-git-dir"]).await;
        return Ok(js::trim(&dir.map_err(failed)?).into());
    }
    let linked = git(&clone.path, &["rev-parse", "--git-path", "worktrees"]).await;
    let linked = real_path(&resolve(&clone.path, js::trim(&linked.map_err(failed)?))).await;
    for entry in files::read_folder(&linked).await? {
        let own = format!("{linked}/{}", entry.name);
        // Relative to its own folder with worktree.useRelativePaths.
        let to = files::read_text(&format!("{own}/gitdir")).await.unwrap_or_default();
        let to = js::trim(&to);
        if !to.is_empty() && resolve(&own, to) == format!("{}/.git", wt.path) {
            return Ok(own);
        }
    }
    refuse(format!(
        "git に残っている {} の記録が読めないので、片付けません。",
        wt.path
    ))
}

/// The commits that would be lost with something, and why GitHub could not be asked about them.
struct Lost {
    count: usize,
    unread: Option<String>,
}

/// How many commits would be lost with a submodule's git folder: those its HEAD, its branches, its stash or its linked
/// worktrees are on, that no branch of a remote reaches. A shallow clone's remote branches do not reach the commit it was
/// checked out at, nor does one deleted since: such a commit counts as pushed when GitHub has it in the submodule's
/// repository.
async fn lost_with(dir: &str) -> Result<Lost, ExecError> {
    // core.worktree may name a folder that is gone, where git would stop.
    let run = async |args: &[&str]| git(dir, &[&["--git-dir", dir, "--work-tree", dir], args].concat()).await;
    // Of a worktree linked to a git folder elsewhere, which stays, only its HEAD goes.
    let heads = if matches!(files::stat(&format!("{dir}/commondir")).await, Ok(Some(_))) {
        vec![run(&["rev-parse", "HEAD"]).await?]
    } else {
        let trees = parse_worktrees(&run(&["worktree", "list", "--porcelain"]).await?);
        let refs = run(&["for-each-ref", "--format=%(objectname)", "refs/heads", "refs/stash"]).await?;
        let heads = trees.into_iter().filter_map(|w| w.head);
        heads.chain(refs.split('\n').map(Into::into)).collect()
    };
    let mut tips: Vec<&str> = Vec::new();
    for head in &heads {
        if let Some(id) = commit_id(Some(js::trim(head)))
            && id.bytes().any(|b| b != b'0')
            && !tips.contains(&id)
        {
            tips.push(id);
        }
    }
    let lost = async |pushed: &[&str]| {
        let list = [&["rev-list"], &tips[..], &["--not", "--remotes"], pushed].concat();
        let out = run(&list).await?;
        Ok::<Vec<String>, ExecError>(lines(&out).map(Into::into).collect())
    };
    let mut found = Lost { count: 0, unread: None };
    if tips.is_empty() {
        return Ok(found);
    }
    let local = lost(&[]).await?;
    found.count = local.len();
    if local.is_empty() {
        return Ok(found);
    }
    let origin = run(&["remote", "get-url", "origin"]).await;
    let Some(repo) = origin.ok().as_deref().and_then(parse_github_url) else {
        return Ok(found);
    };
    let mut pushed = Vec::new();
    for tip in tips.iter().filter(|t| local.iter().any(|l| l == *t)) {
        match on_github(&repo, tip).await {
            Ok(true) => pushed.push(*tip),
            Ok(false) => {}
            Err(why) => {
                found.unread = Some(why);
                return Ok(found);
            }
        }
    }
    found.count = lost(&pushed).await?.len();
    Ok(found)
}

/// Refuses while a commit of the worktree is neither on a branch of a remote, nor the pull request's head, nor the commit
/// the worktree was made at.
async fn check_commits(t: &Target, wt: &PrWorktree, admin: &str) -> Result<(), PluginError> {
    let path = &wt.path;
    // One whose folder is gone is read in the primary checkout, which has its HEAD as worktrees/<id>/HEAD.
    let there = t.clone.worktrees.iter().find(|w| w.path == *path);
    let (dir, tip, reflog) = if wt.missing {
        let tip = commit_id(there.and_then(|w| w.head.as_deref()));
        (&t.clone.path, tip, format!("worktrees/{}/HEAD", basename(admin)))
    } else {
        (path, Some("HEAD"), "HEAD".into())
    };
    let Some(tip) = tip else {
        return refuse(format!("{path} の HEAD が読めないので、片付けません。"));
    };
    if !wt.missing {
        // A submodule on another commit than its superproject says is listed later, with what changed in it.
        let status = [
            "status",
            "--porcelain",
            "--untracked-files=no",
            "--ignore-submodules=all",
        ];
        let changes = lines(&git(path, &status).await.map_err(failed)?).count();
        if changes > 0 {
            return refuse(format!(
                "{path} に未コミットの変更が {changes} 件あるので、片付けません。"
            ));
        }
    }
    // The pull request's head counts as pushed: its branch may be gone from origin once merged. One not here is fetched
    // first: the worktree may be on a later head than the one it was made at, whose commits would be taken for the
    // reviewer's.
    let (mut head, mut unfetched) = (commit_id(t.head.as_deref()), None);
    if let Some(oid) = head
        && !has_here(dir, oid).await
    {
        unfetched = t.fetch(dir, 30_000).await.err().map(|e| words(&e));
        if !has_here(dir, oid).await {
            head = None;
        }
    }
    let count = async |made: Option<&str>| {
        let mut list = vec!["rev-list", "--count", tip, "--not", "--remotes"];
        list.extend(head);
        list.extend(made);
        let out = git(dir, &list).await.map_err(failed)?;
        let count = js::trim(&out).parse::<u64>();
        count.map_err(|_| PluginError::internal(format!("git rev-list --count gave {out:?}")))
    };
    let mut ahead = count(None).await?;
    // The commit the worktree was made at counts as pushed only once GitHub is found to have it: a review worktree made
    // by hand on a commit never pushed would otherwise go, with its branch.
    let mut unread = None;
    if ahead > 0
        && let Some(made) = made_at(dir, &reflog, wt.missing.then_some(tip)).await
    {
        match on_github(&t.repo, &made).await {
            Ok(true) => ahead = count(Some(&made)).await?,
            Ok(false) => {}
            Err(why) => unread = Some(why),
        }
    }
    let unsure = |lead: String, why: &str| {
        refuse(format!(
            "{lead}、{path} の {ahead} 個の commit が push 済みかを確かめられません。片付けません：{why}"
        ))
    };
    match (ahead, unfetched, unread) {
        (0, ..) => Ok(()),
        (_, Some(why), _) => unsure(
            format!("Pull request #{} の head を取ってこられなかったので", t.number),
            &why,
        ),
        (_, _, Some(why)) => unsure("GitHub を読めなかったので".into(), &why),
        _ => refuse(format!(
            "{path} に、push していない commit が {ahead} 個あるので、片付けません。"
        )),
    }
}

/// Refuses while a submodule's git folder, which goes with the worktree, has a commit that was not pushed.
async fn check_module(path: &str, ModuleDir { name, dir }: &ModuleDir) -> Result<(), PluginError> {
    let Lost { count, unread } = lost_with(dir).await.map_err(|e| {
        PluginError::user(format!(
            "{path} の submodule {name} を git で読めないので、片付けません：{}",
            words(&e)
        ))
    })?;
    match unread {
        _ if count == 0 => Ok(()),
        Some(why) => refuse(format!(
            "GitHub を読めなかったので、{path} の submodule {name} の {count} 個の commit が push 済みかを確かめられません。片付けません：{why}"
        )),
        None => refuse(format!(
            "{path} の submodule {name} に、push していない commit が {count} 個あるので、片付けません。"
        )),
    }
}

/// What no commit holds, in the worktree and in each submodule, whose own `git status` tells: its state and its path. The
/// options say what to list whatever the settings (status.showUntrackedFiles=no hides untracked files,
/// submodule.<name>.ignore submodules). -z gives the names as they are, not quoted (日本語 メモ.txt).
async fn status(path: &str, tops: &[String], how: [&str; 2]) -> Result<Vec<(String, String)>, PluginError> {
    let of = map_concurrent(tops, PARALLEL_GIT, |top| async move {
        let args = [
            "status",
            "--porcelain",
            "-z",
            "--no-renames",
            "--ignore-submodules=dirty",
        ];
        let dir = if top.is_empty() {
            path.into()
        } else {
            format!("{path}/{top}")
        };
        let out = git(&dir, &[&args[..], &how].concat()).await;
        let out = out.map_err(failed)?;
        let files = out.split('\0').filter_map(|l| l.split_at_checked(3));
        Ok(files
            .map(|(state, file)| (state[..2].into(), format!("{top}{file}")))
            .collect())
    });
    let all: Result<Vec<Vec<_>>, PluginError> = of.await.into_iter().collect();
    Ok(all?.concat())
}

/// What the person agrees to lose.
struct Loose {
    files: Vec<String>,
    token: Option<String>,
}

async fn loose(wt: &PrWorktree, submodules: &Submodules) -> Result<Loose, PluginError> {
    let mut tops = Vec::new();
    if !wt.missing {
        tops.push(String::new());
        tops.extend(submodules.checked_out.iter().map(|p| format!("{p}/")));
    }
    // A folder that holds only such files is one line (node_modules/), as is that of a submodule not checked out.
    let shown = status(&wt.path, &tops, ["--untracked-files=normal", "--ignored=traditional"]).await?;
    let shown = shown.into_iter().map(|(state, path)| match state.as_str() {
        "??" | "!!" => path,
        _ => format!("{path}（コミットしていない変更）"),
    });
    let strays = &submodules.strays;
    let mut files: Vec<String> = shown.chain(strays.iter().map(|s| s.folder.clone())).collect();
    if files.is_empty() {
        return Ok(Loose { files, token: None });
    }
    sort(&mut files);
    // The agreement holds while the files are the same, inside the folders listed as one line too (a folder git ignores,
    // such as node_modules/, stays one line: git does not look inside it).
    let all = status(&wt.path, &tops, ["--untracked-files=all", "--ignored=matching"]).await?;
    let inside = strays
        .iter()
        .flat_map(|s| s.files.iter().map(|f| format!("?? {}{f}", s.folder)));
    let mut all: Vec<String> = all
        .into_iter()
        .map(|(state, path)| format!("{state} {path}"))
        .chain(inside)
        .collect();
    sort(&mut all);
    let digest = Sha256::digest(all.join("\0"));
    let token = digest[..16].iter().fold(String::new(), |mut hex, b| {
        let _ = write!(hex, "{b:02x}");
        hex
    });
    Ok(Loose {
        files,
        token: Some(token),
    })
}

/// Removes the review worktree of a pull request and its local branch: never with uncommitted changes to the files git
/// tracks, or with a commit that was not pushed (check_commits). Its submodules' git folders go with it: never with a
/// commit of theirs that was not pushed (lost_with). Files git does not track (untracked or ignored, such as .env.local),
/// and in the submodules what is not committed too, go only once the person agreed to lose them, and while they are the
/// same. One whose folder is gone has no files to lose, and git forgets it, whatever its name. Never the primary
/// checkout.
pub async fn remove(t: &Target, how: &Remove<'_>) -> Result<Removed, PluginError> {
    let clone = &t.clone;
    let may_go = |w: &PrWorktree| w.path != clone.path && (w.review || w.missing || how.any_name);
    let Some(wt) = clone.worktree_of(t.pr()).filter(may_go) else {
        return refuse(format!(
            "Pull request #{} のレビュー用の worktree（{}）はありません。",
            t.number,
            review_name(&clone.github, t.number)
        ));
    };
    let admin = admin_dir(clone, &wt).await?;
    check_commits(t, &wt, &admin).await?;

    let submodules = if wt.missing {
        Submodules::default()
    } else {
        submodules_in(&wt.path, "").await?
    };
    let kept = format!("{admin}/modules");
    let mut modules = Vec::new();
    module_dirs(&kept, "", &mut modules).await?;
    // One cloned by hand keeps its git folder in itself.
    let own = map_concurrent(&submodules.checked_out, PARALLEL_GIT, async |name| {
        let dir = git(&format!("{}/{name}", wt.path), &["rev-parse", "--absolute-git-dir"]).await;
        Ok(ModuleDir {
            name: name.clone(),
            dir: js::trim(&dir.map_err(failed)?).into(),
        })
    });
    for module in own.await {
        let module: ModuleDir = module?;
        if !modules.iter().any(|m| m.dir == module.dir) {
            modules.push(module);
        }
    }
    let checked = map_concurrent(&modules, PARALLEL_GIT, |m| check_module(&wt.path, m));
    checked.await.into_iter().collect::<Result<(), _>>()?;

    let Loose { mut files, token } = loose(&wt, &submodules).await?;
    let file_count = files.len();
    files.truncate(SHOWN_FILES);
    let mut what = Removed {
        path: wt.path.clone(),
        branch: wt.branch.clone(),
        removed: false,
        files,
        file_count,
        token,
    };
    if how.check || (what.token.is_some() && how.agreed != what.token.as_deref()) {
        return Ok(what);
    }
    // Git never removes a worktree that has, or had, submodules without --force, even with nothing to lose in them.
    let force = what.token.is_some() || !modules.is_empty() || is_there(&kept).await?;
    let mut args = vec!["worktree", "remove"];
    if force {
        args.push("--force");
    }
    args.push(&wt.path);
    // Stopped halfway, git leaves some of the files: submodules make them many.
    step("worktree を消すことが", write(&clone.path, &args, 90_000)).await?;
    if let Some(branch) = &wt.branch {
        let what = format!("worktree は消しましたが、ローカルのブランチ {branch} を消すことが");
        step(&what, write(&clone.path, &["branch", "-D", branch], 15_000)).await?;
    }
    what.files.clear();
    what.removed = true;
    Ok(what)
}
