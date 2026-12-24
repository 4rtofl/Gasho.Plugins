// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The sessions a review was sent to, until the review is posted and tidy.rs removes them. Their worktree stays, and so
//! does their conversation on the working server. Only the session the review was sent to goes: on my own pull request,
//! the session that made the changes shares the worktree.

use gasho_plugin::PluginError;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::daemon::cleanups::came_after;
use crate::daemon::gh::Pr;
use crate::daemon::git::same_repo;
use crate::daemon::kept::{self, Entry, given, log};
use crate::daemon::verdict::Mark;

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

    /// Whether the review is of this pull request.
    pub fn is_for(&self, pr: &Pr) -> bool {
        self.number == pr.number && same_repo(&self.repo, &pr.repo)
    }

    /// Whether the latest verdict is the result of the review sent: a new comment, posted after it was sent.
    pub fn is_posted(&self, mark: Option<&Mark>) -> bool {
        mark.is_some_and(|m| Some(&m.url) != self.before.as_ref() && came_after(m.at.as_deref(), self.at))
    }
}

/// The session `id` is about to be sent the review of `repo`#`number`: it is removed once the review is posted. `before`:
/// the comment of the latest verdict until now.
pub fn track(id: &str, repo: &str, number: u32, before: Option<String>) -> Result<(), PluginError> {
    kept::keep(SessionRemoval {
        session_id: id.into(),
        repo: repo.into(),
        number,
        at: gasho_plugin::time::now(),
        before,
        rest: Map::new(),
    })
}

/// It is not to be removed: it was, it is gone, or it was given other work.
pub fn forget(id: &str) -> Result<(), PluginError> {
    kept::forget(|e: &SessionRemoval| e.session_id == id).map(drop)
}

/// Whether any is still waited for.
pub fn any() -> bool {
    kept::entries_or_none::<SessionRemoval>().iter().any(|e| !e.is_old())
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
