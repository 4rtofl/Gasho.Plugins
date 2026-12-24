// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Where the review of a pull request is, and what its row asks for next.

use gasho_plugin::view::Session;
use gasho_plugin_github_review::hub::listing::{Mark, Pr, State, Verdict};
use gasho_plugin_github_review::hub::progress::{AskKind, Progress, ask_of, review_progress, sent_back, working};
use gasho_plugin_github_review::verdict::same_head;

const SHA: &str = "0123456789abcdef0123456789abcdef01234567";
const OTHER: &str = "fedcba9876543210fedcba9876543210fedcba98";

fn mark(verdict: Verdict, sha: &str) -> Option<Mark> {
    Some(Mark {
        verdict,
        sha: sha.into(),
        url: "u".into(),
        at: None,
    })
}

fn open() -> Pr {
    Pr {
        head: Some(SHA.into()),
        ..Pr::default()
    }
}

#[test]
fn the_progress_goes_by_the_mark_the_head_now_and_the_sessions_at_work() {
    let with = |mark| Pr { mark, ..open() };
    assert_eq!(review_progress(&open(), false), None);
    assert_eq!(review_progress(&open(), true), Some(Progress::Reviewing));
    let mergeable = with(mark(Verdict::Mergeable, SHA));
    assert_eq!(review_progress(&mergeable, false), Some(Progress::Mergeable));
    // A session at work does not hide a verdict on the head now (it may be merging).
    let changes = with(mark(Verdict::Changes, SHA));
    assert_eq!(review_progress(&changes, true), Some(Progress::Changes));
    let before = with(mark(Verdict::Mergeable, OTHER));
    assert_eq!(review_progress(&before, false), Some(Progress::Stale));
    // A push came after the review, and the session reviews again.
    assert_eq!(review_progress(&before, true), Some(Progress::Reviewing));
    // A hand-written short sha names the head it starts.
    let short = with(mark(Verdict::Mergeable, &SHA[..7]));
    assert_eq!(review_progress(&short, false), Some(Progress::Mergeable));
    let merged = Pr {
        state: State::Merged,
        ..mergeable
    };
    assert_eq!(review_progress(&merged, true), None);
    assert!(!same_head(SHA, None));
    assert!(!same_head("0123456", Some(OTHER)));
}

#[test]
fn a_session_works_when_busy_waiting_for_an_answer_or_with_something_waiting_in_the_folder_or_below_it() {
    let at = |cwd: &str, status: &str| Session {
        cwd: cwd.into(),
        status: status.into(),
        ..Session::default()
    };
    let dir = "/w/review-5";
    assert!(!working(&[at(dir, "idle")], dir));
    assert!(working(&[at(dir, "busy")], dir));
    assert!(working(&[at("/w/review-5/sub", "waiting")], dir));
    let queued = Session {
        pending_inputs: 1,
        ..at(dir, "idle")
    };
    assert!(working(&[queued], dir));
    let background = Session {
        background: 1,
        ..at(dir, "idle")
    };
    assert!(working(&[background], dir));
    assert!(!working(&[at("/w/review-50", "busy")], dir));
}

#[test]
fn a_verdict_asks_to_merge_to_send_back_or_to_mend_and_a_conflict_it_cannot_push_to_is_blocked() {
    let kind = |pr: &Pr, p| ask_of(pr, p).map(|a| a.kind);
    let blocked = |pr: &Pr| ask_of(pr, Some(Progress::Mergeable)).unwrap().blocked;
    let plain = Pr::default();
    assert_eq!(kind(&plain, Some(Progress::Mergeable)), Some(AskKind::Merge));
    assert_eq!(blocked(&plain), None);
    let stuck = Pr {
        fork: true,
        conflict: true,
        ..Pr::default()
    };
    assert!(blocked(&stuck).unwrap().contains("push できない"));
    let can_modify = Pr {
        can_modify: true,
        ..stuck.clone()
    };
    let own = Pr {
        own: true,
        ..stuck.clone()
    };
    let clean = Pr {
        conflict: false,
        ..stuck
    };
    for pr in [can_modify, own, clean] {
        assert_eq!(blocked(&pr), None);
    }
    assert_eq!(kind(&plain, Some(Progress::Changes)), Some(AskKind::SendBack));
    let own = Pr {
        own: true,
        ..Pr::default()
    };
    assert_eq!(kind(&own, Some(Progress::Changes)), Some(AskKind::Fix));
    for p in [Some(Progress::Stale), Some(Progress::Reviewing), None] {
        assert_eq!(kind(&plain, p), None);
    }
    assert_eq!(AskKind::SendBack.label(), "差し戻す");
    assert_eq!(AskKind::Fix.label(), "修正してもらう");
}

#[test]
fn once_changes_were_requested_after_the_reviews_comment_it_is_not_sent_back_again() {
    let of = |requested: Option<&str>, marked: Option<&str>| Pr {
        changes_requested_at: requested.map(Into::into),
        mark: Some(Mark {
            at: marked.map(Into::into),
            ..mark(Verdict::Changes, SHA).unwrap()
        }),
        ..Pr::default()
    };
    let at = Some("2026-11-18T10:00:00Z");
    let (after, before) = (Some("2026-11-18T10:05:00Z"), Some("2026-11-18T09:00:00Z"));
    assert!(sent_back(&of(after, at)));
    assert!(sent_back(&of(at, at)));
    // Of an earlier round, or nothing to tell by.
    for (requested, marked) in [(before, at), (None, at), (after, None), (Some("not a time"), at)] {
        assert!(!sent_back(&of(requested, marked)));
    }
    let changes = Some(Progress::Changes);
    assert_eq!(ask_of(&of(after, at), changes), None);
    assert_eq!(ask_of(&of(before, at), changes).unwrap().kind, AskKind::SendBack);
    // My own pull request cannot be sent back: it is mended.
    let own = Pr {
        own: true,
        ..of(after, at)
    };
    assert_eq!(ask_of(&own, changes).unwrap().kind, AskKind::Fix);
    assert_eq!(
        ask_of(&of(after, at), Some(Progress::Mergeable)).unwrap().kind,
        AskKind::Merge
    );
}
