// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What goes on in the worktree of a pull request, for which its row and its panel show no button that asks an Agent for
//! something: what was asked here is being done, or some session is at work there. Once that ends, GitHub is read again, as
//! only that tells how it went; until then the row goes on saying what was being done. One for every screen.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::future::Future;
use std::time::Duration;

use gasho_plugin::view::Session;

use crate::hub::detail::PrRef;
use crate::hub::listing::{CleanupKind, Item, Pr, State};
use crate::hub::progress::{Ask, AskKind, ask_of, progress_of, working, working_in};
use crate::hub::{detail, lists, told};

/// What was asked is being done for this long at least: a session's state comes a little after what it was sent, and the
/// session may have gone to rest already.
pub const SETTLE_MS: u64 = 20_000;
/// Once the work is over, the row waits this long at most for GitHub to be read again.
pub const RECHECK_MS: u64 = 30_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Underway {
    /// That was asked, and is being done.
    Asked(AskKind),
    /// A review was asked, or a session sent one is at work.
    Review,
    /// Some other session is at work there. What it does cannot be told, and whatever was sent now would wait for it.
    Session,
}

/// What a row's button sent, and when.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub kind: Underway,
    /// The head of the verdict it was asked of; for a review, that of the verdict before it, or the head it reviews.
    pub sha: String,
    /// In milliseconds since 1970.
    pub at: u64,
}

/// What was going on ended, and GitHub is being read for how it went.
#[derive(Clone, Debug, PartialEq)]
pub struct Recheck {
    pub kind: Underway,
    pub sha: String,
    pub ended: u64,
    /// GitHub was read since: the lists there are now are from after the end.
    pub is_read: bool,
}

/// What is known of a pull request's work, beside its item.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known {
    pub asked: Option<Asked>,
    pub recheck: Option<Recheck>,
    /// What went on when a screen looked last.
    pub going: Option<Underway>,
}

/// The work of a pull request, as its row and its panel show it.
#[derive(Clone, Debug, PartialEq)]
pub struct Work {
    pub ask: Option<Ask>,
    pub going: Option<Underway>,
    /// What to show in place of the buttons: what goes on, or what did until GitHub is read again.
    pub shown: Option<Underway>,
}

gasho_plugin::part_static! {
    static KNOWN: RefCell<BTreeMap<String, Known>> = RefCell::default();
}

fn sha_of(pr: &Pr) -> &str {
    pr.mark
        .as_ref()
        .map(|m| m.sha.as_str())
        .or(pr.head.as_deref())
        .unwrap_or_default()
}

/// A session sent the review of a pull request works on something in its worktree.
fn reviewing_in(item: &Item, sessions: &[Session]) -> bool {
    item.spots.iter().any(|s| {
        let sent = |x: &&Session| x.machine == s.machine && s.place.review_sessions.contains(&x.id);
        s.place
            .worktree
            .as_ref()
            .is_some_and(|w| working(sessions.iter().filter(sent), &w.path))
    })
}

/// What was asked of the verdict there is now, by `kind` and `sha`.
fn is_of(pr: &Pr, ask: Option<Ask>, kind: Underway, sha: &str) -> bool {
    let mark = pr.mark.as_ref();
    ask.is_some_and(|a| kind == Underway::Asked(a.kind)) && mark.is_some_and(|m| m.sha == sha)
}

/// What is under way in the worktree of a pull request. What was asked here last goes first, then a session sent a review,
/// then what the daemon part kept of an ask ("終わったら片付ける").
fn underway(item: &Item, sessions: &[Session], ask: Option<Ask>, asked: Option<&Asked>, now: u64) -> Option<Underway> {
    let pr = &item.pr;
    if pr.state != State::Open {
        return None;
    }
    let working = working_in(item, sessions);
    let is_done = |a: &Asked| working || now.saturating_sub(a.at) < SETTLE_MS;
    if let Some(a) = asked.filter(|a| is_done(a))
        && (a.kind == Underway::Review || is_of(pr, ask, a.kind, &a.sha))
    {
        return Some(a.kind);
    }
    if reviewing_in(item, sessions) {
        return Some(Underway::Review);
    }
    let followed = item.spots.iter().filter(|s| s.place.worktree.is_some()).find_map(|s| {
        let c = s.place.cleanup.as_ref().filter(|c| c.problem.is_none())?;
        let kind = match c.kind {
            CleanupKind::Merge => AskKind::Merge,
            CleanupKind::SendBack => AskKind::SendBack,
        };
        Some((Underway::Asked(kind), c.sha.as_deref()?))
    });
    match followed {
        Some((kind, sha)) if working && is_of(pr, ask, kind, sha) => Some(kind),
        _ => working.then_some(Underway::Session),
    }
}

/// What goes on until GitHub is read again, once the work is over. What was asked of a verdict is waited for while that
/// verdict stands.
fn rechecking(pr: &Pr, ask: Option<Ask>, recheck: Option<&Recheck>, now: u64) -> Option<Underway> {
    let r = recheck.filter(|r| !r.is_read && now.saturating_sub(r.ended) < RECHECK_MS)?;
    let waits = match r.kind {
        Underway::Asked(_) => is_of(pr, ask, r.kind, &r.sha),
        Underway::Review | Underway::Session => true,
    };
    (pr.state == State::Open && waits).then_some(r.kind)
}

/// The work of a pull request, from what is `known` of it.
pub fn work_of(item: &Item, sessions: &[Session], known: &Known, now: u64) -> Work {
    let ask = ask_of(&item.pr, progress_of(item, sessions));
    let going = underway(item, sessions, ask, known.asked.as_ref(), now);
    let shown = going.or_else(|| rechecking(&item.pr, ask, known.recheck.as_ref(), now));
    Work { ask, going, shown }
}

/// What ended since a screen looked last. What was asked while no screen looked at it since counts too: GitHub was not
/// read for that.
fn ended(item: &Item, work: &Work, known: &Known) -> Option<Underway> {
    if work.going.is_some() {
        return None;
    }
    let unseen = known.asked.as_ref().filter(|a| {
        let is_read = known.recheck.as_ref().is_some_and(|r| r.ended >= a.at);
        !is_read && (a.kind == Underway::Review || is_of(&item.pr, work.ask, a.kind, &a.sha))
    });
    known.going.or(unseen.map(|a| a.kind))
}

/// A screen shows `item`: its work now. When the work was seen to end, `read` reads GitHub again (once, however many screens
/// show it), and the screens are told when it has.
pub fn look<F>(item: &Item, sessions: &[Session], now: u64, read: impl FnOnce() -> F) -> Work
where
    F: Future<Output = ()> + 'static,
{
    let url = &item.pr.url;
    let known = known(url);
    let work = work_of(item, sessions, &known, now);
    let has_worktree = |s: &crate::hub::listing::Spot| s.place.worktree.as_ref().is_some_and(|w| !w.missing);
    let end = ended(item, &work, &known).filter(|_| item.spots.iter().any(has_worktree));
    if known.going != work.going {
        change(url, |k| k.going = work.going);
    }
    let Some(kind) = end else { return work };
    let recheck = Recheck {
        kind,
        sha: sha_of(&item.pr).to_owned(),
        ended: now,
        is_read: false,
    };
    change(url, |k| k.recheck = Some(recheck.clone()));
    let (reading, url) = (read(), url.clone());
    gasho_plugin::spawn(async move {
        reading.await;
        change(&url, |k| {
            // The work may have gone on meanwhile, and ended again: that reading is another.
            if k.recheck.as_ref() == Some(&recheck) {
                k.recheck = Some(Recheck {
                    is_read: true,
                    ..recheck
                });
            }
        });
        told::tell(WORK);
    });
    // Too late to wait for it, the buttons come back.
    tell_after(RECHECK_MS);
    work_of(item, sessions, &self::known(&item.pr.url), now)
}

/// Reads GitHub again for what the screens show of a pull request: what a panel read of it alone (`pr`), and the lists of
/// the working servers it is on. The first screen that sees the end reads for all of them.
pub fn read_again(query: String, item: &Item, pr: PrRef) -> impl Future<Output = ()> + use<> {
    let mut machines: Vec<String> = item.spots.iter().map(|s| s.machine.clone()).collect();
    machines.dedup();
    async move {
        detail::read_again(&machines, &pr).await;
        lists::read_again(query, machines).await;
    }
}

/// What the views are told when the work of a pull request changed ([`told::Told::changed`]).
pub const WORK: &str = "work";

pub fn known(url: &str) -> Known {
    KNOWN.with(|k| k.borrow().get(url).cloned().unwrap_or_default())
}

fn change(url: &str, f: impl FnOnce(&mut Known)) {
    KNOWN.with(|all| {
        let mut all = all.borrow_mut();
        let known = all.entry(url.to_owned()).or_default();
        f(known);
        if *known == Known::default() {
            all.remove(url);
        }
    });
}

/// Has the screens look again once `ms` are over: what they show depends on the time.
fn tell_after(ms: u64) {
    gasho_plugin::spawn(async move {
        gasho_plugin::time::sleep(Duration::from_millis(ms + 100)).await;
        told::tell(WORK);
    });
}

/// A row's button sent what it asks: the screens say so at once, as a session's state comes a little later.
pub fn mark_asked(pr: &Pr, kind: Underway, now: u64) {
    let asked = Asked {
        kind,
        sha: sha_of(pr).to_owned(),
        at: now,
    };
    change(&pr.url, |k| k.asked = Some(asked));
    told::tell(WORK);
    tell_after(SETTLE_MS);
}
