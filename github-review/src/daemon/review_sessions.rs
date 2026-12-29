// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The sessions that were sent a review, until the end of the review is notified: a review outlasts the page, and
//! gasho-daemon may restart meanwhile.

use gasho_plugin::PluginError;
use gasho_plugin::daemon::Notification;
use gasho_plugin::daemon::github::{self, ReadOptions};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::daemon::cleanups::came_after;
use crate::daemon::gh::{self, Pr};
use crate::daemon::kept::{self, Entry};
use crate::verdict::same_head;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewSession {
    pub session_id: String,
    /// OWNER/REPO.
    pub repo: String,
    pub number: u32,
    /// When the review was asked for (ms since the epoch).
    pub at: u64,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

impl Entry for ReviewSession {
    const FILE: &'static str = "review-sessions.json";
    const LIST: &'static str = "sessions";

    fn is_of(&self, other: &Self) -> bool {
        self.session_id == other.session_id
    }
}

/// A review not finished after this long is not waited for any more.
const MAX_AGE_MS: u64 = 7 * 24 * 60 * 60_000;
/// Gasho's own notification waits for no more than this.
const READ_MS: u32 = 4_000;

/// The session `id` is about to be sent the review of `repo`#`number`: its end is notified. A review sent to it before is
/// not waited for any more.
pub fn track(id: &str, repo: &str, number: u32) -> Result<(), PluginError> {
    kept::keep(ReviewSession {
        session_id: id.into(),
        repo: repo.into(),
        number,
        at: gasho_plugin::time::now(),
        rest: Map::new(),
    })
}

/// It did not get the review.
pub fn forget(id: &str) -> Result<(), PluginError> {
    kept::forget(|e: &ReviewSession| e.session_id == id).map(drop)
}

/// The notification of a finished review: when the latest mark names the head now and was posted after the review was
/// asked for (an older mark on the same head is an earlier review's).
fn finished(pr: &Pr, review: &ReviewSession) -> Option<Notification> {
    let mark = pr.mark.as_ref()?;
    if !same_head(&mark.sha, pr.head.as_deref()) || !came_after(mark.at.as_deref(), review.at) {
        return None;
    }
    let verdict = match mark.verdict {
        "mergeable" => "マージできます",
        _ => "直すところがあります",
    };
    Some(Notification {
        title: format!("#{} のレビューが終わりました（{verdict}）", pr.number),
        body: Some(format!("{}「{}」", pr.repo, pr.title)),
    })
}

/// The session `id` ended a turn: once the review of the head now, which it was sent, is posted, the notification that
/// says so, once. Until then (the Agent asks something) there is none.
pub async fn stopped(id: &str) -> Result<Option<Notification>, PluginError> {
    let review = kept::entries_or_none::<ReviewSession>()
        .into_iter()
        .find(|e| e.session_id == id);
    let Some(review) = review else { return Ok(None) };
    let forget = || kept::forget(|e: &ReviewSession| e.session_id == id);
    if gasho_plugin::time::now().saturating_sub(review.at) > MAX_AGE_MS {
        return forget().map(|_| None);
    }
    let options = ReadOptions {
        repo: Some(review.repo.clone()),
        max_age_seconds: Some(0),
        timeout_ms: Some(READ_MS),
        ..ReadOptions::default()
    };
    let read = github::read(gh::head_args(&review.repo, review.number), options).await;
    let out = read.map_err(|e| PluginError::internal(e.message))?;
    let Some(pr) = gh::parse_head(&out.stdout)? else {
        return Ok(None);
    };
    let notification = finished(&pr, &review);
    // Another end of a turn may have told it while GitHub was read.
    Ok(match notification {
        Some(n) if forget()? => Some(n),
        _ => None,
    })
}
