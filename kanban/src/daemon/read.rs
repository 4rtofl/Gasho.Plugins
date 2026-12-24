// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Reading a repository: its worktrees with git, and my open and closed pull requests with the GitHub CLI (gh) of the
//! working server. Only reads.

use gasho_plugin::daemon::github;

use gasho_plugin::futures::future::{join_all, join3};
use gasho_plugin::gh::{self, Tell};
use gasho_plugin::git::{self, Options, basename, parse_github_url, parse_worktrees, review_number_any_case};
use gasho_plugin::tasks::map_concurrent;
use gasho_plugin::text::{from_json, js_head, js_len, js_tail};
use gasho_plugin::{ExecError, js};
use serde_json::Value;

use crate::card::RepoOption;
use crate::daemon::board::{Material, RepoList, ReviewPr, Worktree, parse_closed, parse_prs, parse_reviews};
use crate::daemon::engine::text::locale_compare;

const PR_LIMIT: &str = "100";
const PR_FIELDS: &str = "number,title,url,headRefName,isDraft,updatedAt,isCrossRepository";
const CLOSED_FIELDS: &str = "number,headRefName,headRefOid,isCrossRepository,state,title,url";
/// How many folders git reads at once: a working server can have a hundred.
const PARALLEL_GIT: usize = 8;

/// What went wrong with a repository, for the person looking at the board.
pub type Told = String;

/// Why a call of gh failed, for the person looking at the board.
pub fn gh_error(e: &ExecError) -> Told {
    gh::failure(e, Tell::default()).message("GitHub から読み込めませんでした")
}

/// Why `text` is no JSON: in the words of JSON.parse of Node.js, where it is another text altogether.
pub fn json_error(text: &str, e: &serde_json::Error) -> String {
    const AROUND: usize = 10;
    if e.is_eof() {
        return "Unexpected end of JSON input".into();
    }
    let told = e.to_string();
    let line = text
        .split_inclusive('\n')
        .take(e.line().saturating_sub(1))
        .map(str::len)
        .sum::<usize>();
    let at = line + e.column().saturating_sub(1);
    let Some((before, token)) = text.get(..at).zip(text.get(at..).and_then(|t| t.chars().next())) else {
        return told;
    };
    if !told.starts_with("expected value") && !told.starts_with("expected ident") {
        return told;
    }
    let (at, len) = (js_len(before), js_len(text));
    let (from, to) = match len {
        0..=20 => (0, len),
        _ => (at.saturating_sub(AROUND), len.min(at + AROUND)),
    };
    let shown = js_head(&js_tail(text, len - from), to - from);
    let (left, right) = (if from > 0 { "..." } else { "" }, if to < len { "..." } else { "" });
    format!("Unexpected token '{token}', {left}\"{shown}\"{right} is not valid JSON")
}

/// The answer of gh as JSON.
fn answer_of(json: &str) -> Result<Value, Told> {
    from_json(json).map_err(|e| format!("GitHub から読み込めませんでした：{}", json_error(json, &e)))
}

// ---- names ----

/// gh's arguments that read the name GitHub has now for `repo`, as a clone's origin says it. GitHub's search, which `gh
/// pr list --author` reads, finds nothing by a name from before the repository or its owner was renamed;
/// `repository(owner:, name:)` still answers to it.
pub fn name_args(repo: &str) -> Vec<String> {
    let (owner, name) = repo.split_once('/').unwrap_or((repo, ""));
    [
        "api",
        "graphql",
        "-f",
        "query=query($o: String!, $n: String!) { repository(owner: $o, name: $n) { nameWithOwner } }",
        "-f",
        &format!("o={owner}"),
        "-f",
        &format!("n={name}"),
    ]
    .map(Into::into)
    .to_vec()
}

/// The name in the answer to [`name_args`]; none when GitHub did not find the repository.
pub fn parse_name(json: &str) -> Result<Option<String>, String> {
    let answer: Value = from_json(json).map_err(|e| json_error(json, &e))?;
    let name = answer["data"]["repository"]["nameWithOwner"].as_str();
    let part = |s: &str| !s.is_empty() && !s.contains(js::is_space) && !s.contains('/');
    let name = name.filter(|n| n.split_once('/').is_some_and(|(o, r)| part(o) && part(r)));
    Ok(name.map(Into::into))
}

// ---- the repositories that can be watched ----

/// `path` in the folder `dir`, without "." and "..".
fn resolve(dir: &str, path: &str) -> String {
    let whole = if path.starts_with('/') {
        path.to_owned()
    } else {
        format!("{dir}/{path}")
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in whole.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()),
            part => parts.push(part),
        }
    }
    format!("/{}", parts.join("/"))
}

async fn git<const N: usize>(dir: &str, args: [&str; N]) -> Result<String, ExecError> {
    git::run(dir, args, Options::default()).await
}

/// What git said: none when it said no itself (a folder of no repository, a name that is not there), which is an answer
/// too; or why it did not come to an answer, for the person looking at the board.
async fn told<const N: usize>(dir: &str, args: [&str; N]) -> Result<Option<String>, Told> {
    match git(dir, args).await {
        Ok(out) => Ok(Some(out)),
        Err(e) if e.exit_code.is_some() => Ok(None),
        Err(e) => Err(failure(&e)),
    }
}

/// Why git did not tell of a repository.
fn failure(e: &ExecError) -> Told {
    let why = match e {
        e if e.killed => "git が時間内に終わりませんでした。".into(),
        e if e.not_found => "working server に git がありません。".into(),
        e => first_line(e),
    };
    format!("Git の情報を読めませんでした：{why}")
}

fn first_line(e: &ExecError) -> String {
    e.message.split('\n').next().unwrap_or_default().into()
}

/// The primary checkout as git says it, in the folder `dir` of the repository whose common git folder is `common`; none
/// for a bare repository. Git gives a submodule's git folder itself, whose core.worktree says the folder.
async fn primary_of(dir: &str, common: &str) -> Result<Option<String>, Told> {
    let listed = git(dir, ["worktree", "list", "--porcelain"]).await;
    let listed = listed.map_err(|e| failure(&e))?;
    let primary = parse_worktrees(&listed).into_iter().next().filter(|p| !p.bare);
    let Some(primary) = primary.map(|p| p.path) else {
        return Ok(None);
    };
    if primary != common {
        return Ok(Some(primary));
    }
    match git(dir, ["--git-dir", common, "config", "--get", "core.worktree"]).await {
        Ok(set) if !js::trim(&set).is_empty() => Ok(Some(resolve(common, js::trim(&set)))),
        // Not set.
        Err(e) if e.exit_code != Some(1) => Err(failure(&e)),
        _ => Ok(Some(primary)),
    }
}

/// OWNER/REPO of the origin of the repository at `primary`.
async fn github_of(primary: &str) -> Result<Option<String>, Told> {
    let Some(url) = told(primary, ["remote", "get-url", "origin"]).await? else {
        return Ok(None);
    };
    if let Some(github) = parse_github_url(&url) {
        return Ok(Some(github));
    }
    // With another host that the person's config has in place of github.com (insteadOf): the URL as it is written.
    let url = told(primary, ["config", "--get", "remote.origin.url"]).await?;
    Ok(url.and_then(|url| parse_github_url(&url)))
}

/// The repositories in `folders` (those Gasho can start sessions in), one per repository however many of its worktrees
/// are there, by their primary checkout; those on GitHub first, as the others cannot be watched. Folders that are not in
/// a repository and bare repositories are left out. Only these can be watched: git runs in a repository's folder, so
/// never in one a browser made up.
pub async fn repo_options(folders: Vec<String>) -> RepoList {
    let commons = map_concurrent(folders, PARALLEL_GIT, |dir| async move {
        match told(&dir, ["rev-parse", "--git-common-dir"]).await {
            Ok(common) => Ok(common.map(|common| (resolve(&dir, js::trim(&common)), dir))),
            Err(why) => Err((dir, why)),
        }
    });
    let mut failed = Vec::new();
    let mut repos: Vec<(String, String)> = Vec::new();
    for common in commons.await {
        match common {
            Ok(Some((common, dir))) if !repos.iter().any(|(c, _)| *c == common) => repos.push((common, dir)),
            Ok(_) => {}
            Err(why) => failed.push(why),
        }
    }
    let found = map_concurrent(repos, PARALLEL_GIT, |(common, dir)| async move {
        let path = match primary_of(&dir, &common).await {
            Ok(path) => path?,
            Err(why) => return Some(Err((dir, why))),
        };
        Some(match github_of(&path).await {
            Ok(github) => Ok(RepoOption { path, github }),
            Err(why) => Err((path, why)),
        })
    });
    let mut options: Vec<RepoOption> = Vec::new();
    for option in found.await.into_iter().flatten() {
        match option {
            // One per primary checkout: a folder reached through a symbolic link names its .git folder by another path.
            Ok(option) => match options.iter_mut().find(|o| o.path == option.path) {
                Some(same) => *same = option,
                None => options.push(option),
            },
            Err(why) => failed.push(why),
        }
    }
    let name = |o: &RepoOption| o.github.clone().unwrap_or_else(|| o.path.clone());
    options.sort_by(|a, b| {
        let last = a.github.is_none().cmp(&b.github.is_none());
        last.then_with(|| locale_compare(&name(a), &name(b)))
    });
    RepoList { repos: options, failed }
}

// ---- one repository ----

/// The branch a rebase that stopped in the worktree `dir` puts back. Its HEAD stays detached until the rebase ends, and
/// `git worktree list` does not say the branch; `git branch` does: "(no branch, rebasing feat/5-x)".
async fn rebasing(dir: &str) -> Option<String> {
    // Not in a folder that git does not take for a worktree of its own.
    git(dir, ["rev-parse", "--absolute-git-dir"]).await.ok()?;
    // One a line, whatever the person's config says (column.ui).
    let listed = git(
        dir,
        ["branch", "--no-column", "--points-at", "HEAD", "--format=%(refname)"],
    )
    .await
    .ok()?;
    let branch = listed
        .lines()
        .find_map(|l| l.strip_prefix("(no branch, rebasing ")?.strip_suffix(')'))?;
    // While a rebase goes on from a detached HEAD, git says "detached HEAD" there.
    (!branch.is_empty() && !branch.contains(js::is_space)).then(|| branch.into())
}

/// A worktree whose rebase stopped keeps its branch, and so its pull request.
async fn tree(w: git::Worktree) -> Worktree {
    let rebased = if w.detached { rebasing(&w.path).await } else { None };
    Worktree {
        path: w.path,
        head: w.head.filter(|h| !h.is_empty()),
        detached: w.detached,
        rebasing: rebased.is_some(),
        branch: w.branch.filter(|b| !b.is_empty()).or(rebased),
    }
}

/// gh's arguments for the pull requests `numbers` of `repo`, whoever opened them: about 1 of GitHub's GraphQL points.
fn review_args(repo: &str, reviews: &[(u32, String)]) -> Vec<String> {
    let (owner, name) = repo.split_once('/').unwrap_or((repo, ""));
    let fields = reviews
        .iter()
        .map(|(n, _)| format!("pr{n}: pullRequest(number: {n}) {{ number title url state isDraft updatedAt }}"));
    let fields = fields.collect::<Vec<_>>().join(" ");
    vec![
        "api".into(),
        "graphql".into(),
        "-f".into(),
        format!(
            "query=query($owner: String!, $name: String!) {{ repository(owner: $owner, name: $name) {{ {fields} }} }}"
        ),
        "-f".into(),
        format!("owner={owner}"),
        "-f".into(),
        format!("name={name}"),
    ]
}

/// The pull requests of the review worktrees; GitHub answers with the others when one of them is not there.
async fn read_reviews(repo: &str, reviews: &[(u32, String)], max_age: Option<u32>) -> Result<Vec<ReviewPr>, Told> {
    if reviews.is_empty() {
        return Ok(Vec::new());
    }
    let options = github::ReadOptions {
        repo: Some(repo.into()),
        timeout_ms: Some(30_000),
        max_age_seconds: max_age,
        ..github::ReadOptions::default()
    };
    let json = match github::read(review_args(repo, reviews), options).await {
        Ok(out) => out.stdout,
        Err(e) if js::trim(&e.stdout).starts_with('{') => e.stdout,
        Err(e) => return Err(gh_error(&e)),
    };
    Ok(parse_reviews(&answer_of(&json)?, reviews))
}

/// My pull requests in `state`.
async fn read_pulls(repo: &str, state: &str, fields: &str, max_age: Option<u32>) -> Result<Value, Told> {
    let args = [
        "pr", "list", "--repo", repo, "--author", "@me", "--state", state, "--limit", PR_LIMIT, "--json", fields,
    ];
    let options = github::ReadOptions {
        timeout_ms: Some(30_000),
        max_output: Some(32 * 1024 * 1024),
        max_age_seconds: max_age,
        ..github::ReadOptions::default()
    };
    let out = github::read(args, options).await.map_err(|e| gh_error(&e))?;
    answer_of(&out.stdout)
}

/// Reads one watched repository, `repo` on GitHub, whose primary checkout is `path`: its worktrees, my open and closed
/// pull requests, and those of its review worktrees. `max_age`: of what gasho-daemon kept of gh (none: its default).
pub async fn read_repo(path: &str, repo: &str, max_age: Option<u32>) -> Result<Material, Told> {
    let listed = git(path, ["worktree", "list", "--porcelain"])
        .await
        .map_err(|e| format!("Git の情報を読めませんでした：{}", first_line(&e)))?;
    let mut worktrees = parse_worktrees(&listed).into_iter();
    let primary = worktrees.next().ok_or("worktree の一覧を読めませんでした。")?;
    // By its folder: git gives a submodule's git folder there (primary_of).
    let primary = git::Worktree {
        path: path.into(),
        ..primary
    };
    let worktrees: Vec<git::Worktree> = worktrees.filter(|w| !w.prunable).collect();
    let reviews: Vec<(u32, String)> = worktrees
        .iter()
        .filter_map(|w| Some((review_number_any_case(path, repo, &w.path)?, w.path.clone())))
        .collect();
    let (open, closed, reviews) = join3(
        read_pulls(repo, "open", PR_FIELDS, max_age),
        read_pulls(repo, "closed", CLOSED_FIELDS, max_age),
        read_reviews(repo, &reviews, max_age),
    )
    .await;
    let (open, closed, reviews) = (open?, closed?, reviews?);
    let primary = tree(primary).await;
    let worktrees = join_all(worktrees.into_iter().map(tree)).await;
    Ok(Material {
        repo: repo.into(),
        primary,
        worktrees,
        prs: parse_prs(&open),
        closed: parse_closed(&closed),
        reviews,
    })
}

/// The name of a folder, for a repository that is not known.
pub fn folder_name(path: &str) -> String {
    basename(path).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    // As Node.js 24 says them.
    #[test]
    fn a_text_that_is_no_json_is_told_in_the_words_of_node() {
        for (text, told) in [
            ("", "Unexpected end of JSON input"),
            ("{\"a\":", "Unexpected end of JSON input"),
            ("odd", "Unexpected token 'o', \"odd\" is not valid JSON"),
            ("not JSON", "Unexpected token 'o', \"not JSON\" is not valid JSON"),
            (
                "HTTP 502\nline two is long enough, and more",
                "Unexpected token 'H', \"HTTP 502\nl\"... is not valid JSON",
            ),
            (
                "{\"a\": 1, \"b\": oops, \"c\": 2, \"d\": 3, \"e\": 4}",
                "Unexpected token 'o', ...\": 1, \"b\": oops, \"c\":\"... is not valid JSON",
            ),
        ] {
            let error = from_json::<Value>(text).unwrap_err();
            assert_eq!(json_error(text, &error), told);
        }
    }
}
