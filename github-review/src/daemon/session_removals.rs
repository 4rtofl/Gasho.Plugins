// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The sessions a review was sent to, until the review is posted and the page removes them (../review-session.ts).

use gasho_plugin::gh::{number_arg, repo_arg};
use gasho_plugin::text::js_len;
use gasho_plugin::{PluginError, part_static};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::daemon::cleanups::came_after;
use crate::daemon::kept::{self, Claims, Entry, given, log};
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

    /// Whether the latest verdict is the result of the review sent: a new comment, posted after it was sent.
    pub fn is_posted(&self, mark: Option<&Mark>) -> bool {
        mark.is_some_and(|m| Some(&m.url) != self.before.as_ref() && came_after(m.at.as_deref(), self.at))
    }
}

part_static! {
    static CLAIMS: Claims = Claims::default();
}

/// The session `id` a review is sent to, by `action`:
///
/// - "track" { repo, number, before? }: remove it once the review is posted; `before`: the comment of the latest verdict
///   until now
/// - "forget": not to be removed: it was, it is gone, or it was given other work
/// - "claim": a page is about to remove it ({ claimed }: false when another page is at it)
pub fn act(id: &str, p: &Value) -> Result<Value, PluginError> {
    let is_it = |e: &SessionRemoval| e.session_id == id;
    let drop_claim = || CLAIMS.with(|c| c.drop(id));
    match p["action"].as_str() {
        Some("track") => {
            let before = match p.get("before") {
                None => None,
                Some(Value::String(url)) if js_len(url) <= 500 => Some(url.clone()).filter(|u| !u.is_empty()),
                Some(_) => {
                    return Err(PluginError::user("レビューの結果のコメントの指定が正しくありません。"));
                }
            };
            let entry = SessionRemoval {
                session_id: id.into(),
                repo: repo_arg(&p["repo"])?.into(),
                number: number_arg(&p["number"])?,
                at: gasho_plugin::time::now(),
                before,
                rest: Map::new(),
            };
            drop_claim();
            kept::keep(entry)?;
        }
        Some("forget") => {
            drop_claim();
            kept::forget(is_it)?;
        }
        Some("claim") => {
            let tracked = kept::entries_or_none().iter().any(is_it);
            return Ok(json!({ "claimed": tracked && CLAIMS.with(|c| c.take(id)) }));
        }
        _ => return Err(PluginError::user("セッションの削除の指定が正しくありません。")),
    }
    Ok(json!({ "ok": true }))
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
