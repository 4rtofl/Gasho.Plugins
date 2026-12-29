// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the daemon part answers (`list`, `options`), as the hub part reads it, and the page's rows from the lists of every
//! working server: a pull request once, with where it is on each working server that listed it (the clone of its
//! repository there, and its worktree), so that one with a worktree anywhere opens there. One without a clone on any
//! working server cannot get a worktree, and is left out (the page says how many). Each part shows at most
//! [`SEARCH_LIMIT`], the newest of every working server's, and counts the rest once however many working servers watch a
//! repository.

use std::collections::{HashMap, HashSet};

use serde::Deserialize;

use crate::search::{Dated, in_order};

/// Repositories one working server can watch.
pub const MAX_REPOS: usize = 30;
/// Search words, at most (in characters as JavaScript counts them).
pub const MAX_QUERY: usize = 200;
/// Pull requests each part of the page shows, at most (and reads per search).
pub const SEARCH_LIMIT: usize = 50;

/// A repository in the folders Gasho can start sessions in, by its primary checkout.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct RepoOption {
    /// Its primary checkout (a real path).
    pub path: String,
    /// OWNER/REPO on GitHub; none when its origin is not on GitHub (it cannot be watched).
    pub github: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    #[default]
    Open,
    Closed,
    Merged,
}

/// The checks of its head commit, as GitHub's list of pull requests shows them.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Checks {
    Success,
    Failure,
    Pending,
}

/// Its review decision.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Approved,
    ChangesRequested,
    ReviewRequired,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Mergeable,
    Changes,
}

/// The latest verdict I posted on a pull request.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Mark {
    pub verdict: Verdict,
    /// The head that was reviewed (lower case).
    pub sha: String,
    /// The comment that holds it.
    pub url: String,
    /// ISO 8601
    pub at: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Label {
    pub name: String,
    /// "d73a4a"
    pub color: Option<String>,
}

/// A worktree of a pull request on a working server.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct PrWorktree {
    /// Its top folder (a real path).
    pub path: String,
    /// None when HEAD is detached (a pull request from a fork).
    pub branch: Option<String>,
    /// One made for the review (by its name), which "片付ける" removes.
    pub review: bool,
    /// Its folder is gone, though git still has it.
    pub missing: bool,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum CleanupKind {
    #[default]
    Merge,
    SendBack,
}

/// "マージしてもらう" or "差し戻す" was asked with "終わったら片付ける".
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Cleanup {
    pub kind: CleanupKind,
    /// The head whose verdict it was asked of.
    pub sha: Option<String>,
    /// It was merged, or I requested changes on it, after it was asked.
    pub done: bool,
    /// Why it could not be removed.
    pub problem: Option<String>,
    /// Done, but it is not removed yet: what it waits for.
    pub waiting: Option<String>,
}

/// Where a pull request is on a working server.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Place {
    /// The primary checkout of the clone.
    pub primary: String,
    pub worktree: Option<PrWorktree>,
    pub cleanup: Option<Cleanup>,
    /// The sessions sent its review, posted or not.
    pub review_sessions: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Pr {
    /// OWNER/REPO of its base.
    pub repo: String,
    pub number: u32,
    pub title: String,
    pub url: String,
    pub state: State,
    pub draft: bool,
    pub author: Option<String>,
    /// ISO 8601
    pub created_at: Option<String>,
    /// ISO 8601
    pub updated_at: Option<String>,
    pub labels: Vec<Label>,
    pub checks: Option<Checks>,
    pub review: Option<Decision>,
    /// Comments and review comments.
    pub comments: u64,
    /// The branch of its head, in the repository its head is in.
    pub branch: String,
    /// Its head is in another repository (a fork).
    pub fork: bool,
    pub head_owner: Option<String>,
    /// The commit of its head.
    pub head: Option<String>,
    /// I opened it: GitHub lets me neither approve it nor request changes.
    pub own: bool,
    /// GitHub found a conflict with its base.
    pub conflict: bool,
    /// The maintainers may push to its head in the fork.
    pub can_modify: bool,
    pub mark: Option<Mark>,
    /// When I last requested changes on it (ISO 8601).
    pub changes_requested_at: Option<String>,
    /// Where the search words put it in the upper part, the smaller first: the same on every working server.
    pub order: Option<f64>,
    /// None when this working server has no clone of its repository.
    pub place: Option<Place>,
}

impl Dated for Pr {
    fn created_at(&self) -> Option<&str> {
        self.created_at.as_deref()
    }

    fn updated_at(&self) -> Option<&str> {
        self.updated_at.as_deref()
    }
}

/// The pull requests of one repository in the lower part of the page.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct RepoPrs {
    pub repo: String,
    /// Watched ("対象リポジトリ"); otherwise it is here for the review worktrees of its pull requests.
    pub watched: bool,
    /// Watched: those GitHub found for the search words.
    pub prs: Vec<Pr>,
    /// Watched: how many GitHub found for the search words.
    pub total: u64,
    /// Those here for their review worktree that the search did not find.
    pub kept: Vec<Pr>,
}

/// The page of one working server. What a daemon part of another version leaves out is as if there were none of it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Listing {
    /// The primary checkouts watched, as chosen.
    pub watched: Vec<String>,
    /// The open pull requests I am asked to review, and those I opened in the watched repositories.
    pub requested: Vec<Pr>,
    /// How many more GitHub found for the upper part than `requested` holds.
    pub requested_more: u64,
    pub repos: Vec<RepoPrs>,
    pub errors: Vec<String>,
}

/// Where a pull request is on one working server.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spot {
    /// The id of the working server.
    pub machine: String,
    pub place: Place,
}

/// A row: a pull request, with where it is on every working server that listed it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    /// Without its `place`: that is one working server's.
    pub pr: Pr,
    pub spots: Vec<Spot>,
}

/// The pull requests of one repository in the lower part of the page.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub repo: String,
    /// Watched on some working server.
    pub watched: bool,
    /// Those the search found, then those kept for their review worktree.
    pub items: Vec<Item>,
    /// Watched: how many GitHub found for the search words.
    pub total: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageItems {
    pub requested: Vec<Item>,
    /// Of those read for the upper part, how many no working server has a clone of.
    pub requested_no_clone: usize,
    /// How many GitHub found for the upper part that were not read.
    pub requested_more: u64,
    pub groups: Vec<Group>,
    /// How many GitHub found for the watched repositories that the lower part does not show.
    pub watched_more: u64,
}

fn once<'a>(prs: impl IntoIterator<Item = &'a Pr>) -> Vec<&'a Pr> {
    let mut seen = HashSet::new();
    prs.into_iter().filter(|p| seen.insert(p.url.as_str())).collect()
}

/// Lists each in order, as one list in that order: of those ranked the same, or without a rank to compare, the earlier
/// list's comes first.
pub fn merge_ordered<T: Copy>(lists: &[Vec<T>], rank: impl Fn(T) -> Option<f64>) -> Vec<T> {
    let mut at = vec![0; lists.len()];
    let mut out = Vec::new();
    loop {
        let mut best: Option<(usize, T)> = None;
        for (k, list) in lists.iter().enumerate() {
            let Some(&x) = list.get(at[k]) else { continue };
            let sooner = |(_, b): (usize, T)| matches!((rank(x), rank(b)), (Some(r), Some(b)) if r < b);
            if best.is_none_or(sooner) {
                best = Some((k, x));
            }
        }
        let Some((k, x)) = best else { return out };
        out.push(x);
        at[k] += 1;
    }
}

/// The page's rows from the lists of the working servers (each by its id, in the order they are shown). `words`: the
/// search words, whose order the lower part keeps.
pub fn page_items(lists: &[(&str, &Listing)], words: &str) -> PageItems {
    // Every working server's spot of a pull request, whichever part of the page listed it there.
    let mut spots: HashMap<&str, Vec<Spot>> = HashMap::new();
    for (machine, listing) in lists {
        let lower = listing.repos.iter().flat_map(|r| r.prs.iter().chain(&r.kept));
        for pr in listing.requested.iter().chain(lower) {
            let Some(place) = &pr.place else { continue };
            let all = spots.entry(&pr.url).or_default();
            if all.iter().all(|s| s.machine != *machine) {
                all.push(Spot {
                    machine: (*machine).to_owned(),
                    place: place.clone(),
                });
            }
        }
    }
    // One without a clone anywhere has no spot, and no row.
    let placed = |prs: Vec<&Pr>| -> Vec<Item> {
        let item = |pr: &Pr| {
            let spots = spots.get(pr.url.as_str())?.clone();
            let pr = Pr {
                place: None,
                ..pr.clone()
            };
            Some(Item { pr, spots })
        };
        prs.into_iter().filter_map(item).collect()
    };

    // Working servers watch different repositories, so each lists some of mine the others do not.
    let upper: Vec<Vec<&Pr>> = lists.iter().map(|(_, l)| l.requested.iter().collect()).collect();
    let mut read = once(merge_ordered(&upper, |p| p.order));
    let unread = read.len().saturating_sub(SEARCH_LIMIT) as u64;
    read.truncate(SEARCH_LIMIT);
    let first = read.len();
    let requested = placed(read);

    struct Repo<'a> {
        repo: &'a str,
        key: String,
        watched: bool,
        prs: Vec<&'a Pr>,
        kept: Vec<&'a Pr>,
        total: u64,
    }
    let mut repos: Vec<Repo> = Vec::new();
    for r in lists.iter().flat_map(|(_, l)| &l.repos) {
        let key = r.repo.to_lowercase();
        let i = repos.iter().position(|g| g.key == key).unwrap_or_else(|| {
            repos.push(Repo {
                repo: &r.repo,
                key,
                watched: false,
                prs: Vec::new(),
                kept: Vec::new(),
                total: 0,
            });
            repos.len() - 1
        });
        let g = &mut repos[i];
        g.watched |= r.watched;
        g.prs.extend(&r.prs);
        g.kept.extend(&r.kept);
        // Working servers that watch it read the same search.
        g.total = g.total.max(r.total);
    }
    // The watched repositories first, as their working servers list them.
    repos.sort_by_key(|g| !g.watched);
    let found_urls: HashSet<&str> = repos.iter().flat_map(|g| &g.prs).map(|p| p.url.as_str()).collect();
    let mut found = in_order(once(repos.iter().flat_map(|g| g.prs.iter().copied())), words);
    found.truncate(SEARCH_LIMIT);
    let total: u64 = repos.iter().map(|g| g.total).sum();
    let watched_more = total.saturating_sub(found.len() as u64);
    let groups = repos.into_iter().map(|g| {
        let mut prs: Vec<&Pr> = found
            .iter()
            .copied()
            .filter(|p| p.repo.to_lowercase() == g.key)
            .collect();
        let kept = once(g.kept);
        prs.extend(kept.into_iter().filter(|p| !found_urls.contains(p.url.as_str())));
        Group {
            repo: g.repo.to_owned(),
            watched: g.watched,
            items: placed(prs),
            total: g.total,
        }
    });
    PageItems {
        requested_no_clone: first - requested.len(),
        requested,
        requested_more: lists.iter().map(|(_, l)| l.requested_more).max().unwrap_or(0) + unread,
        groups: groups.collect(),
        watched_more,
    }
}
