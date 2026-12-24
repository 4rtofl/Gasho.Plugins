// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Where the review of a pull request is, from the mark of the Agent's comment (../verdict.rs), its head now, and the
//! sessions at work in its worktrees; and what its row asks the Agent for next.

use gasho_plugin::js;
use gasho_plugin::view::Session;

use crate::hub::listing::{Item, Pr, State, Verdict};
use crate::verdict::same_head;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Progress {
    /// A session in its worktree works (or waits for an answer), and no mark names the head now.
    Reviewing,
    /// The latest mark names the head now.
    Mergeable,
    Changes,
    /// The latest mark names another head: a push came after the review.
    Stale,
}

/// None for one that is no longer open, or that no mark nor session speaks of.
pub fn review_progress(pr: &Pr, working: bool) -> Option<Progress> {
    if pr.state != State::Open {
        return None;
    }
    match &pr.mark {
        Some(mark) if same_head(&mark.sha, pr.head.as_deref()) => Some(match mark.verdict {
            Verdict::Mergeable => Progress::Mergeable,
            Verdict::Changes => Progress::Changes,
        }),
        _ if working => Some(Progress::Reviewing),
        Some(_) => Some(Progress::Stale),
        None => None,
    }
}

/// `dir`, or a folder below it.
pub fn is_in(cwd: &str, dir: &str) -> bool {
    cwd.strip_prefix(dir)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// A session in `dir` works on something: busy, waiting for an answer, with inputs waiting until it is idle, or with
/// work running in the background.
pub fn working<'a>(sessions: impl IntoIterator<Item = &'a Session>, dir: &str) -> bool {
    sessions.into_iter().any(|s| {
        is_in(&s.cwd, dir)
            && (matches!(s.status.as_str(), "busy" | "waiting") || s.pending_inputs > 0 || s.background > 0)
    })
}

/// A session in one of a pull request's worktrees works on something. `sessions`: those of every working server.
pub fn working_in(item: &Item, sessions: &[Session]) -> bool {
    item.spots.iter().any(|s| {
        let there = sessions.iter().filter(|x| x.machine == s.machine);
        s.place.worktree.as_ref().is_some_and(|w| working(there, &w.path))
    })
}

pub fn progress_of(item: &Item, sessions: &[Session]) -> Option<Progress> {
    review_progress(&item.pr, working_in(item, sessions))
}

/// What the row's button asks the Agent: merge it, send it back (request changes), or mend my own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AskKind {
    Merge,
    SendBack,
    Fix,
}

impl AskKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Merge => "マージしてもらう",
            Self::SendBack => "差し戻す",
            Self::Fix => "修正してもらう",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ask {
    pub kind: AskKind,
    /// Why the button cannot be pressed.
    pub blocked: Option<&'static str>,
}

/// Its head can be pushed to: in the same repository, in my own fork, or one the maintainers may change.
pub fn can_push(pr: &Pr) -> bool {
    !pr.fork || pr.own || pr.can_modify
}

/// I requested changes after the review's comment (both by GitHub's clock): what "差し戻す" asks is done.
pub fn sent_back(pr: &Pr) -> bool {
    let time = |at: &Option<String>| at.as_deref().and_then(js::time);
    let reviewed = pr.mark.as_ref().and_then(|m| time(&m.at));
    matches!((time(&pr.changes_requested_at), reviewed), (Some(requested), Some(reviewed)) if requested >= reviewed)
}

/// What a pull request's row asks for, for where its review is.
pub fn ask_of(pr: &Pr, progress: Option<Progress>) -> Option<Ask> {
    let kind = match progress? {
        Progress::Mergeable => AskKind::Merge,
        // GitHub lets no one request changes on their own pull request: the Agent mends it instead.
        Progress::Changes if pr.own => AskKind::Fix,
        Progress::Changes if !sent_back(pr) => AskKind::SendBack,
        _ => return None,
    };
    let stuck = kind == AskKind::Merge && pr.conflict && !can_push(pr);
    Some(Ask {
        kind,
        blocked: stuck.then_some(
            "base とのコンフリクトがありますが、fork の head に push できない（maintainer の変更を許していない）ので、ここでは解決できません。",
        ),
    })
}
