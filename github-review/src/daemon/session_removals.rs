// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The sessions a review was sent to, until the review is posted and the page removes them (../review-session.ts).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::cleanups::came_after;
use crate::kept::{self, Entry, given, log};
use crate::verdict::Mark;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRemoval {
    pub session_id: String,
    /// OWNER/REPO, as GitHub named it when the review was sent.
    pub repo: String,
    pub number: u32,
    /// When it was sent (ms since the epoch, the working server's clock).
    pub at: u64,
    /// The comment of the latest verdict when it was sent: an earlier review's, which does not count.
    #[serde(default, deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

impl Entry for SessionRemoval {
    const FILE: &'static str = "session-removals.json";
    const LIST: &'static str = "sessions";

    fn is_of(&self, other: &Self) -> bool {
        self.session_id == other.session_id
    }
}

/// A review not posted after this long is not waited for any more: its session stays.
const MAX_AGE_MS: u64 = 7 * 24 * 60 * 60_000;

impl SessionRemoval {
    fn is_old(&self) -> bool {
        gasho_plugin::time::now().saturating_sub(self.at) > MAX_AGE_MS
    }

    /// Whether the latest verdict is the result of the review sent: a new comment, posted after it was sent.
    pub fn is_posted(&self, mark: Option<&Mark>) -> bool {
        mark.is_some_and(|m| Some(&m.url) != self.before.as_ref() && came_after(m.at.as_deref(), self.at))
    }
}

/// Those still waited for, the oldest first; the ones too old are forgotten.
pub fn all() -> Vec<SessionRemoval> {
    let mut all: Vec<SessionRemoval> = kept::entries_or_none();
    if all.iter().any(SessionRemoval::is_old) {
        if let Err(e) = kept::forget(SessionRemoval::is_old) {
            log("could not forget the sessions of old reviews", e.message());
        }
        all.retain(|e| !e.is_old());
    }
    all
}
