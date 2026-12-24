// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the page of a working server shows: the repositories watched (kept in watched.json by their primary checkout),
//! the clones in the folders Gasho can start sessions in, and the pull requests the page lists, each with where it is
//! here.
//!
//! Listing the folders can take a minute on a busy working server: the answers use the list made last while it is made
//! again, and one listing runs at a time, for all who wait for it.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io::{self, ErrorKind};
use std::rc::Rc;

use gasho_plugin::daemon::github::{self, ReadOptions};
use gasho_plugin::daemon::host;
use gasho_plugin::tasks::{Stop, map_concurrent};
use gasho_plugin::text::js_len;
use gasho_plugin::time::now;
use gasho_plugin::{PluginError, js, part_static};
use serde::Serialize;
use serde_json::{Value, json};

use crate::daemon::gh::{self, Answer, Ask, Detail, Lookup, Place, PlaceCleanup, Pr, SEARCH_LIMIT, Scope};
use crate::daemon::git::{
    PARALLEL_GIT, PrRef, RepoClone, RepoOption, ReposRead, read_clone, repo_options, same_repo, worktrees_stamp,
};
use crate::daemon::kept::{self, log};
use crate::daemon::waiting::{Shared, Turns};
use crate::daemon::worktrees::Target;
use crate::daemon::{cleanups, session_removals, tidy};
use crate::search::{in_order, open_words};

/// Repositories watched on one working server, at most.
const MAX_REPOS: usize = 30;
/// The longest search, in characters.
const MAX_QUERY: usize = 200;
const WATCHED: &str = "watched.json";

const MINUTE: u64 = 60_000;
/// The repositories that can be watched are listed again when the folders change, or when the list is this old.
const OPTIONS_MAX_AGE_MS: u64 = 5 * MINUTE;
/// The same, for a person who chooses among them.
const OFFERED_MAX_AGE_MS: u64 = 30_000;
/// A repository's name on GitHub is read again when it was read this long ago.
const NAMES_MAX_AGE_MS: u64 = 60 * MINUTE;

/// The repositories of the folders, as they were listed.
struct Listed {
    at: u64,
    folders: Vec<String>,
    list: Rc<Vec<RepoOption>>,
    unread: Vec<String>,
}

#[derive(Default)]
struct State {
    options: Option<Rc<Listed>>,
    /// What the folders held when they were listed last, for those git fails in the next time.
    repos_read: Rc<ReposRead>,
    /// The listing that runs now: None from it when it was dropped before its end.
    listing: Option<Shared<Option<Rc<Listed>>>>,
    /// By the name an origin says (in lower case), the name GitHub has now, and when it was read.
    names: HashMap<String, (String, u64)>,
    /// By primary checkout, the stamp of the files git's list of worktrees comes from, and the clone it was read as.
    read: HashMap<String, (String, RepoClone)>,
}

part_static! {
    static STATE: RefCell<State> = RefCell::default();
    static STOP: Stop = Stop::new();
    /// One choice of the watched repositories after another, so that the file holds the last.
    static CHOOSING: Turns = Turns::default();
}

/// Lists the folders, for the first page not to wait for all of it.
pub async fn run() {
    let _ = repo_options_of(OPTIONS_MAX_AGE_MS, false).await;
}

/// What stops the work that goes on without calls.
pub fn stopping() -> Stop {
    STOP.with(Stop::clone)
}

/// Ends the listing that runs, and `run` with it.
pub fn stop() {
    STOP.with(Stop::stop);
}

fn held() -> Option<Rc<Listed>> {
    STATE.with(|s| s.borrow().options.clone())
}

/// A listing that runs. Dropped before its end (the part stopped, or the call it runs in was cancelled), those who wait
/// for it are told.
struct Running(Shared<Option<Rc<Listed>>>);

impl Drop for Running {
    fn drop(&mut self) {
        STATE.with(|s| s.borrow_mut().listing = None);
        self.0.give(None);
    }
}

/// Lists the repositories in the folders again (once at a time).
fn relist(folders: Vec<String>) -> Shared<Option<Rc<Listed>>> {
    if let Some(running) = STATE.with(|s| s.borrow().listing.clone()) {
        return running;
    }
    let shared = Shared::new();
    let before = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.listing = Some(shared.clone());
        s.repos_read.clone()
    });
    let running = Running(shared.clone());
    // Its own task: it goes on when the call that asked for it has answered.
    gasho_plugin::spawn(async move {
        let stop = STOP.with(Stop::clone);
        let Some(repos) = stop.unless_stopped(repo_options(&folders, &before)).await else {
            return;
        };
        if !repos.unread.is_empty() {
            log("git could not read", repos.unread.join(", "));
        }
        let listed = Rc::new(Listed {
            at: now(),
            folders,
            list: Rc::new(repos.list),
            unread: repos.unread,
        });
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.options = Some(listed.clone());
            s.repos_read = Rc::new(repos.read);
        });
        running.0.give(Some(listed));
    });
    shared
}

/// The repositories that can be watched. A list of the same folders younger than `max_age` is used as it is; an older
/// one, or one of other folders, is listed again. With `stale`, the old list is used meanwhile, so that the answer does
/// not wait for git in every folder; otherwise (or without a list) this waits for the new one.
async fn repo_options_of(max_age: u64, stale: bool) -> Rc<Vec<RepoOption>> {
    let held = held();
    let folders = host::folders();
    if let Some(o) = held.as_ref().filter(|o| o.folders == folders)
        && now().saturating_sub(o.at) < max_age
    {
        return o.list.clone();
    }
    let mut listing = relist(folders);
    if let Some(o) = held.filter(|_| stale) {
        return o.list.clone();
    }
    loop {
        if let Some(o) = listing.get().await {
            return o.list.clone();
        }
        if STOP.with(Stop::is_stopped) {
            return Rc::default();
        }
        listing = relist(host::folders());
    }
}

/// What the "対象リポジトリ" dialog offers: listed again first when the folders changed; else at most 30 seconds old, or
/// behind the answer.
pub async fn offered() -> Value {
    let same = held().is_some_and(|o| o.folders == host::folders());
    json!(*repo_options_of(OFFERED_MAX_AGE_MS, same).await)
}

// ---- the watched repositories ----

#[derive(Default)]
struct Watched {
    /// As chosen, by their primary checkout.
    paths: Vec<String>,
    /// The file is not JSON: they start from none, and the page says so. Choosing them again writes it anew.
    broken: bool,
}

impl Watched {
    fn read() -> io::Result<Self> {
        let held = kept::read(WATCHED)?;
        let paths = held.value["paths"].as_array().into_iter().flatten();
        let mut paths = once_each(paths.filter_map(Value::as_str));
        paths.truncate(MAX_REPOS);
        Ok(Self {
            paths,
            broken: held.broken,
        })
    }

    /// The same, for what would be wrong from none: a choice made from none would be saved over them.
    fn known() -> Result<Self, PluginError> {
        Self::read().map_err(|e| {
            let why = match e.kind() {
                ErrorKind::IsADirectory => "EISDIR: illegal operation on a directory, read".into(),
                ErrorKind::PermissionDenied => {
                    let path = kept::path(WATCHED);
                    format!("EACCES: permission denied, open '{}'", path.display())
                }
                _ => e.to_string(),
            };
            PluginError::user(format!(
                "対象リポジトリを覚えたファイル（{WATCHED}）を読めません：{why}"
            ))
        })
    }

    /// None while the file cannot be read.
    fn or_none() -> Self {
        Self::read().unwrap_or_else(|e| {
            log("could not read the watched repositories", e);
            Self::default()
        })
    }
}

fn once_each<'a>(texts: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut seen = HashSet::new();
    texts.filter(|t| seen.insert(*t)).map(Into::into).collect()
}

/// The repositories watched, as chosen.
pub fn watching() -> Result<Value, PluginError> {
    Ok(Watched::known()?.paths.into())
}

/// Watches `paths` from now on: each a repository on GitHub that can be watched now, or one watched already.
pub async fn watch(paths: &Value) -> Result<Value, PluginError> {
    let turn = CHOOSING.with(Turns::enter);
    turn.come().await;
    let before = Watched::known()?;
    let texts = paths
        .as_array()
        .and_then(|p| p.iter().map(Value::as_str).collect::<Option<Vec<_>>>())
        .ok_or_else(|| PluginError::user("対象リポジトリの指定が正しくありません。"))?;
    let next = once_each(texts.into_iter());
    if next.len() > MAX_REPOS {
        return Err(PluginError::user(format!(
            "対象リポジトリは、1 台の working server に {MAX_REPOS} 個までです。"
        )));
    }
    let added: Vec<&String> = next.iter().filter(|p| !before.paths.contains(p)).collect();
    if !added.is_empty() {
        // What the dialog was offered, as it was: listing the folders again can take longer than this call may wait.
        let not_offered = |list: &[RepoOption]| -> Vec<&str> {
            let offered = |p: &str| list.iter().any(|o| o.github.is_some() && o.path == p);
            added.iter().map(|p| p.as_str()).filter(|p| !offered(p)).collect()
        };
        let mut bad = not_offered(&repo_options_of(OPTIONS_MAX_AGE_MS, true).await);
        if !bad.is_empty() {
            bad = not_offered(&repo_options_of(OFFERED_MAX_AGE_MS, false).await);
        }
        if !bad.is_empty() {
            return Err(PluginError::user(format!("選べない repo です：{}", bad.join("、"))));
        }
    }
    if before.broken || next != before.paths {
        kept::write(WATCHED, &json!({ "paths": next }))?;
    }
    Ok(next.into())
}

// ---- the clones ----

fn read_options(timeout_ms: u32, max_output: Option<u32>, fresh: bool) -> ReadOptions {
    ReadOptions {
        timeout_ms: Some(timeout_ms),
        max_output,
        max_age_seconds: fresh.then_some(0),
        ..ReadOptions::default()
    }
}

/// GitHub answers what it finds and fails for the rest, with the answer on gh's output.
fn has_answer(stdout: &str) -> bool {
    stdout.contains("\"data\"")
}

/// The repositories with the names GitHub has now: an origin may still say a name from before a repository or its owner
/// was renamed, which GitHub's search does not take and its pull requests do not say. One GitHub does not find, or when
/// GitHub cannot be read, keeps its origin's name.
async fn named(options: &[RepoOption]) -> Result<Vec<RepoOption>, PluginError> {
    let stale: Vec<String> = STATE.with(|s| {
        let names = &s.borrow().names;
        let is_stale = |r: &&str| {
            let read = names.get(&r.to_lowercase());
            read.is_none_or(|(_, at)| now().saturating_sub(*at) >= NAMES_MAX_AGE_MS)
        };
        once_each(options.iter().filter_map(|o| o.github.as_deref()).filter(is_stale))
    });
    if !stale.is_empty() {
        let json = match github::read(gh::names_args(&stale), read_options(20_000, None, false)).await {
            Ok(out) => Some(out.stdout),
            Err(e) if has_answer(&e.stdout) => Some(e.stdout),
            Err(e) => {
                log("could not read the names of the repositories on GitHub", e.message);
                None
            }
        };
        if let Some(json) = json {
            let found = gh::parse_names(&json, stale.len())?;
            STATE.with(|s| {
                let names = &mut s.borrow_mut().names;
                for (asked, name) in stale.into_iter().zip(found) {
                    // One GitHub does not find keeps its own name, until it is read again.
                    names.insert(asked.to_lowercase(), (name.unwrap_or(asked), now()));
                }
            });
        }
    }
    Ok(STATE.with(|s| {
        let names = &s.borrow().names;
        let name = |r: &String| names.get(&r.to_lowercase()).map_or(r, |(name, _)| name).clone();
        let named = options.iter().map(|o| RepoOption {
            path: o.path.clone(),
            github: o.github.as_ref().map(name),
        });
        named.collect()
    }))
}

/// The clones of the repositories on GitHub, as they are now; a clone git cannot read is left out. One whose files git's
/// list of worktrees depends on are as they were (worktrees_stamp) is not read with git again.
async fn clones(options: &[RepoOption]) -> Vec<RepoClone> {
    let on = options.iter().filter_map(|o| Some((&o.path, o.github.as_ref()?)));
    let read = map_concurrent(on, PARALLEL_GIT, |(path, github)| async move {
        let stamp = worktrees_stamp(path).await;
        if let Some(stamp) = &stamp
            && let Some(clone) = STATE.with(|s| {
                let kept = &s.borrow().read;
                kept.get(path).filter(|(was, _)| was == stamp).map(|(_, c)| c.clone())
            })
        {
            let github = github.clone();
            return Some(RepoClone { github, ..clone });
        }
        match read_clone(path, github).await {
            Ok(clone) => {
                // The stamp is from before git read it: a change in between is read again next time.
                if let Some(stamp) = stamp {
                    let kept = (stamp, clone.clone());
                    STATE.with(|s| s.borrow_mut().read.insert(path.clone(), kept));
                }
                Some(clone)
            }
            Err(e) => {
                log(&format!("could not read the worktrees of {path}"), e.message);
                None
            }
        }
    });
    let read = read.await.into_iter().flatten().collect();
    // Those of folders no longer listed are forgotten: `options` may be some of them only (clone_of).
    STATE.with(|s| {
        let s = &mut *s.borrow_mut();
        let listed: HashSet<&str> = s
            .options
            .iter()
            .flat_map(|o| o.list.iter())
            .map(|o| o.path.as_str())
            .collect();
        s.read.retain(|path, _| listed.contains(path.as_str()));
    });
    read
}

/// The clone of `repo` to use: the one with the pull request's worktree, else the watched one, else the first by path.
/// The page and the making of a worktree choose alike, so that a worktree is made where the page looks for it.
fn choose<'a>(clones: &'a [RepoClone], watched: &[String], repo: &str, pr: Option<PrRef>) -> Option<&'a RepoClone> {
    let mut all: Vec<&RepoClone> = clones.iter().filter(|c| same_repo(&c.github, repo)).collect();
    all.sort_by(|a, b| js::locale_compare(&a.path, &b.path));
    let of_pr = all.iter().find(|c| pr.is_some_and(|pr| c.worktree_of(pr).is_some()));
    let chosen = of_pr.or_else(|| all.iter().find(|c| watched.contains(&c.path)));
    chosen.or(all.first()).copied()
}

/// The clone of `repo` (the name GitHub has now) as it is now, for `pr`. `wait`: when the list of the folders has no clone
/// of it, it is listed again first (a clone trusted since), as making or removing a worktree may wait for that.
async fn clone_of(repo: &str, pr: Option<PrRef<'_>>, wait: bool) -> Result<Option<RepoClone>, PluginError> {
    let watched = Watched::or_none().paths;
    let of = async |max_age, stale| {
        let mut options = named(&repo_options_of(max_age, stale).await).await?;
        options.retain(|o| o.github.as_deref().is_some_and(|g| same_repo(g, repo)));
        Ok::<_, PluginError>(options)
    };
    let mut options = of(OPTIONS_MAX_AGE_MS, true).await?;
    if options.is_empty() && wait {
        options = of(OFFERED_MAX_AGE_MS, false).await?;
    }
    Ok(choose(&clones(&options).await, &watched, repo, pr).cloned())
}

/// The clone of `repo` here, for a worktree of it.
pub async fn known_clone(repo: &str, pr: Option<PrRef<'_>>, wait: bool) -> Result<RepoClone, PluginError> {
    let clone = clone_of(repo, pr, wait).await?;
    clone.ok_or_else(|| {
        PluginError::user(format!(
            "この working server の、Claude Code が信頼しているフォルダーに、{repo} の clone がありません。"
        ))
    })
}

/// The pull request `repo`#`number` as GitHub has it now, and its clone here, for what is done to its worktree or sent to
/// a session there. `shown`: the address of the one the person pressed, when it must be that one.
pub async fn target(repo: &str, number: u32, shown: Option<&str>) -> Result<Target, PluginError> {
    let options = ReadOptions {
        repo: Some(repo.into()),
        ..read_options(20_000, None, true)
    };
    let read = github::read(gh::head_args(repo, number), options).await;
    let out = read.map_err(|e| PluginError::user(gh::words(&e)))?;
    let pr = gh::parse_head(&out.stdout).map_err(|e| PluginError::user(gh::unreadable(&e)))?;
    let pr = pr.ok_or_else(|| PluginError::user(format!("{repo} に Pull request #{number} はありません。")))?;
    if number != pr.number || shown.is_some_and(|url| url != pr.url) {
        return Err(PluginError::user(format!(
            "GitHub から読み直した {repo} の Pull request #{number} が、画面に出ているものと違うので、何もしていません。ページを更新してから、もう一度試してください。"
        )));
    }
    Ok(Target {
        clone: known_clone(repo, Some(pr.as_ref()), true).await?,
        repo: repo.into(),
        pr,
    })
}

// ---- the side panel ----

/// What the side panel shows of `repo`#`number` (the name GitHub has now), with where it is here. `fresh`: without what
/// gasho-daemon kept of gh.
pub async fn detail(repo: &str, number: u32, fresh: bool) -> Result<Detail, PluginError> {
    let options = read_options(20_000, Some(8 * 1024 * 1024), fresh);
    let read = github::read(gh::detail_args(repo, number), options).await;
    let out = read.map_err(|e| PluginError::user(gh::words(&e)))?;
    let mut detail = gh::parse_detail(&out.stdout)?
        .ok_or_else(|| PluginError::user(format!("{repo} に Pull request #{number} はありません。")))?;
    let pr = &detail.pr;
    let clone = clone_of(&pr.repo, Some(pr.as_ref()), false).await.unwrap_or_else(|e| {
        log(&format!("could not read the clone of {}", pr.repo), e.message());
        None
    });
    if let Some(clone) = clone {
        let sent = session_removals::all();
        let of_pr = sent
            .into_iter()
            .filter(|x| same_repo(&x.repo, &pr.repo) && x.number == pr.number);
        detail.pr.place = Some(Place {
            worktree: clone.worktree_of(pr.as_ref()),
            primary: clone.path,
            cleanup: None,
            finished_sessions: Vec::new(),
            review_sessions: of_pr.map(|x| x.session_id).collect(),
        });
    }
    Ok(detail)
}

// ---- the page ----

/// A repository's pull requests on the page.
#[derive(Serialize)]
struct RepoPrs {
    repo: String,
    watched: bool,
    prs: Vec<Pr>,
    /// How many the words find in it.
    total: i64,
    /// Those only shown for their review worktree here.
    kept: Vec<Pr>,
}

fn is_zero(n: &i64) -> bool {
    *n == 0
}

/// The page of this working server.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    watched: Vec<String>,
    requested: Vec<Pr>,
    #[serde(skip_serializing_if = "is_zero")]
    requested_more: i64,
    repos: Vec<RepoPrs>,
    /// Not shown, but with a worktree or sessions to remove now.
    hidden: Vec<Pr>,
    errors: Vec<String>,
}

/// The page: the open pull requests I am asked to review and those I opened in the watched repositories, the watched
/// repositories' (all narrowed by `words`, GitHub's search words), and those with a review worktree here that none lists
/// (closed ones, say), so they can be removed. `fresh`: without what gasho-daemon kept of gh.
pub async fn list(words: &Value, fresh: bool) -> Result<Listing, PluginError> {
    let q = js::trim(words.as_str().unwrap_or_default());
    if js_len(q) > MAX_QUERY || q.contains(['\r', '\n']) {
        return Err(PluginError::user(format!(
            "検索の語が正しくありません（{MAX_QUERY} 文字まで、1 行）。"
        )));
    }
    let options = named(&repo_options_of(OPTIONS_MAX_AGE_MS, true).await).await?;
    let clones = clones(&options).await;
    let watched = Watched::or_none();
    let mut errors: Vec<String> = Vec::new();
    if watched.broken {
        errors.push(format!(
            "対象リポジトリを覚えたファイル（{WATCHED}）が壊れていたので、空から始めました。「対象リポジトリ」で選び直してください。"
        ));
    }
    let watched_repos = watched_repos(&watched.paths, &options, &mut errors);
    let is_watched = |r: &str| watched_repos.iter().any(|w| same_repo(w, r));

    // repo:, org:, user: and owner: narrow the watched repositories (GitHub would take them with the watched ones as
    // "any of").
    let scope = Scope::of(q);
    let searched: Vec<String> = watched_repos.iter().filter(|r| scope.has(r)).cloned().collect();
    // The open pull requests with a review worktree in a repository that is not watched show when the words find them.
    let open = open_words(&scope.rest);
    let lookups = lookups(&clones);
    let kept_repos = lookups
        .iter()
        .map(|l| &l.repo)
        .filter(|r| !is_watched(r) && scope.has(r));
    let kept_repos: Vec<String> = kept_repos.cloned().collect();
    let kept = open
        .as_ref()
        .map(|open| gh::watched_queries(&kept_repos, js::trim(&format!("is:open {open}"))));
    let several = searched.len() > 1;
    let counted = searched.iter().filter(|_| several);
    let ask = Ask {
        watched: gh::watched_queries(&searched, &scope.rest),
        counts: counted.map(|r| gh::count_query(r, &scope.rest)).collect(),
        kept: kept.unwrap_or_default(),
        lookups,
        ..Ask::upper(q, &watched_repos)
    };
    let answer = Answer::parse(&read_page(&ask, fresh).await?, q, &ask)?;
    errors.extend(answer.errors.iter().map(|m| format!("GitHub：{m}")));

    let requested = &answer.requested.prs;
    let read: Vec<&Pr> = answer.watched.iter().flat_map(|w| &w.prs).collect();
    forget_cleaned_up(&clones, || {
        requested.iter().chain(read.iter().copied()).chain(&answer.lookups)
    });
    let places = Places {
        clones: &clones,
        watched: &watched.paths,
        cleanups: cleanups::all(),
        sent: session_removals::all(),
    };

    // The newest of all the watched repositories', however many searches they took. A repository's count comes from its
    // own search when the searches hold several.
    let mut seen = HashSet::new();
    let once = read.iter().copied().filter(|p| seen.insert(p.url.as_str())).collect();
    let mut found = in_order(once, q);
    found.truncate(SEARCH_LIMIT);
    let total = |repo: &str| {
        let i = searched.iter().position(|r| same_repo(r, repo));
        let count = |i: usize| match several {
            true => answer.counts.get(i).copied(),
            false => answer.watched.first().map(|w| w.total),
        };
        i.and_then(count).unwrap_or(0)
    };
    let mut repos: Vec<RepoPrs> = watched_repos
        .iter()
        .map(|repo| RepoPrs {
            repo: repo.clone(),
            watched: true,
            prs: found
                .iter()
                .filter(|p| same_repo(&p.repo, repo))
                .map(|p| places.row(p))
                .collect(),
            total: total(repo),
            kept: Vec::new(),
        })
        .collect();

    // What the searches read, past the first ones too: those count in their repository's total.
    let mut shown: HashSet<&str> = requested
        .iter()
        .chain(read.iter().copied())
        .map(|p| p.url.as_str())
        .collect();
    let listed: HashSet<&str> = requested
        .iter()
        .chain(found.iter().copied())
        .map(|p| p.url.as_str())
        .collect();
    let kept_all = answer.kept.iter().all(|k| k.all);
    let is_kept = |url: &String| answer.kept.iter().any(|k| k.urls.contains(url));
    let mut hidden = Vec::new();
    for pr in &answer.lookups {
        let row = places.row(pr);
        let Some(place) = &row.place else { continue };
        let review = place.worktree.as_ref().is_some_and(|w| w.review);
        if listed.contains(pr.url.as_str()) || !(review || place.cleanup.is_some()) {
            continue;
        }
        // An open one shows when the words find it: in a watched repository the search says (one past the first ones is
        // in its total), else the search of those repositories, when it read all it found.
        let not_found =
            || is_watched(&pr.repo) || open.is_none() || !scope.has(&pr.repo) || (kept_all && !is_kept(&pr.url));
        if shown.contains(pr.url.as_str()) || (pr.state == "open" && not_found()) {
            // Not shown, but its worktree is still removed once what was asked is done, and its sessions once they posted.
            if place.cleanup.as_ref().is_some_and(|c| c.done) || !place.finished_sessions.is_empty() {
                hidden.push(row);
            }
            continue;
        }
        shown.insert(&pr.url);
        match repos.iter_mut().find(|r| same_repo(&r.repo, &pr.repo)) {
            Some(group) => group.kept.push(row),
            None => repos.push(RepoPrs {
                repo: pr.repo.clone(),
                watched: false,
                prs: Vec::new(),
                total: 0,
                kept: vec![row],
            }),
        }
    }
    Ok(Listing {
        requested: requested.iter().map(|p| places.row(p)).collect(),
        requested_more: answer.requested.more,
        watched: watched.paths,
        repos,
        hidden,
        errors,
    })
}

/// The names of the watched repositories, each once; why the others cannot be seen goes to `errors`.
fn watched_repos(paths: &[String], options: &[RepoOption], errors: &mut Vec<String>) -> Vec<String> {
    let unread = |path| held().is_some_and(|o| o.unread.contains(path));
    let mut repos: Vec<String> = Vec::new();
    for path in paths {
        let why = match options.iter().find(|o| o.path == *path) {
            Some(RepoOption { github: Some(repo), .. }) => {
                if !repos.iter().any(|r| same_repo(r, repo)) {
                    repos.push(repo.clone());
                }
                continue;
            }
            Some(_) => "origin が GitHub の repo ではないので、見られません。",
            None if unread(path) => "git で読めなかったので、見られません。",
            None => "Claude Code が信頼しているフォルダーの repo ではないので、見られません。",
        };
        errors.push(format!("{path}：{why}"));
    }
    repos
}

/// The pull requests to read by number: those with a review worktree, and those asked to be cleaned up, whatever their
/// worktree's name: a merged pull request leaves the lists.
fn lookups(clones: &[RepoClone]) -> Vec<Lookup> {
    let followed = cleanups::all();
    let mut lookups: Vec<Lookup> = Vec::new();
    for c in clones {
        let mut numbers = c.review_numbers();
        numbers.extend(
            followed
                .iter()
                .filter(|e| same_repo(&e.repo, &c.github))
                .map(|e| e.number),
        );
        for n in numbers {
            add_lookup(&mut lookups, &c.github, n);
        }
    }
    lookups
}

/// What GitHub answers to the page's query; it is not asked for nothing.
async fn read_page(ask: &Ask, fresh: bool) -> Result<String, PluginError> {
    if ask.is_nothing() {
        return Ok(r#"{"data":{}}"#.into());
    }
    match github::read(ask.args(), read_options(30_000, Some(16 * 1024 * 1024), fresh)).await {
        Ok(out) => Ok(out.stdout),
        Err(e) if has_answer(&e.stdout) => Ok(e.stdout),
        Err(e) => Err(PluginError::user(gh::words(&e))),
    }
}

/// The pull requests to tidy up after: those with a worktree to clean up, and those of `sent`, as GitHub has them now,
/// each with where it is here.
pub async fn followed(sent: &[session_removals::SessionRemoval]) -> Result<Vec<Pr>, PluginError> {
    let options = named(&repo_options_of(OPTIONS_MAX_AGE_MS, true).await).await?;
    let clones = clones(&options).await;
    let watched = Watched::or_none().paths;
    let cleanups = cleanups::all();
    let waiting = cleanups.iter().filter(|c| c.waits()).map(|c| (&c.repo, c.number));
    let mut lookups: Vec<Lookup> = Vec::new();
    for (repo, number) in waiting.chain(sent.iter().map(|s| (&s.repo, s.number))) {
        add_lookup(&mut lookups, repo, number);
    }
    let ask = Ask {
        lookups,
        ..Ask::default()
    };
    let read = Answer::parse(&read_page(&ask, true).await?, "", &ask)?.lookups;
    forget_cleaned_up(&clones, || read.iter());
    let places = Places {
        clones: &clones,
        watched: &watched,
        cleanups: cleanups::all(),
        sent: sent.to_vec(),
    };
    Ok(read.iter().map(|p| places.row(p)).collect())
}

fn add_lookup(lookups: &mut Vec<Lookup>, repo: &str, number: u32) {
    let at = lookups
        .iter()
        .position(|l| same_repo(&l.repo, repo))
        .unwrap_or_else(|| {
            lookups.push(Lookup {
                repo: repo.into(),
                numbers: Vec::new(),
            });
            lookups.len() - 1
        });
    if !lookups[at].numbers.contains(&number) {
        lookups[at].numbers.push(number);
    }
}

/// Forgets the worktrees to clean up that are gone from every clone of their repository here. A worktree of another name
/// is found by the pull request's branch: one GitHub did not answer for (not in `read`) is kept until it does.
fn forget_cleaned_up<'a, I: Iterator<Item = &'a Pr>>(clones: &[RepoClone], read: impl Fn() -> I) {
    let pruned = cleanups::prune(|e| {
        let of: Vec<&RepoClone> = clones.iter().filter(|c| same_repo(&c.github, &e.repo)).collect();
        if of.is_empty() || of.iter().any(|c| c.review_numbers().contains(&e.number)) {
            return false;
        }
        let Some(pr) = read().find(|p| same_repo(&p.repo, &e.repo) && p.number == e.number) else {
            return false;
        };
        !of.iter()
            .any(|c| c.worktree_of(pr.as_ref()).is_some_and(|w| e.may_remove(&w, &c.path)))
    });
    if let Err(e) = pruned {
        log("could not forget the worktrees cleaned up", e.message());
    }
}

/// What tells where a pull request is here.
struct Places<'a> {
    clones: &'a [RepoClone],
    watched: &'a [String],
    cleanups: Vec<cleanups::Cleanup>,
    sent: Vec<session_removals::SessionRemoval>,
}

impl Places<'_> {
    fn row(&self, pr: &Pr) -> Pr {
        pr.at(self.of(pr))
    }

    fn of(&self, pr: &Pr) -> Option<Place> {
        let clone = choose(self.clones, self.watched, &pr.repo, Some(pr.as_ref()))?;
        let is_of = |repo: &str, number| number == pr.number && same_repo(repo, &pr.repo);
        let worktree = clone.worktree_of(pr.as_ref());
        let cleanup = worktree.as_ref().and_then(|w| {
            let asked = self.cleanups.iter();
            asked
                .clone()
                .find(|e| is_of(&e.repo, e.number) && e.may_remove(w, &clone.path))
        });
        let filled = |t: &Option<String>| t.clone().filter(|t| !t.is_empty());
        let reviews = || self.sent.iter().filter(|x| is_of(&x.repo, x.number));
        let posted = reviews().filter(|x| x.is_posted(pr.mark.as_ref()));
        Some(Place {
            primary: clone.path.clone(),
            cleanup: cleanup.map(|e| PlaceCleanup {
                kind: e.kind,
                sha: filled(&e.sha),
                at: e.at,
                done: e.is_done(pr),
                waiting: tidy::why_not_yet(e).filter(|_| e.waits()),
                problem: filled(&e.problem),
            }),
            worktree,
            finished_sessions: posted.map(|x| x.session_id.clone()).collect(),
            review_sessions: reviews().map(|x| x.session_id.clone()).collect(),
        })
    }
}
