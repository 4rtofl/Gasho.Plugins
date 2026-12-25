// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What a page does with a worktree of the operation "merged" that it removes without asking.

use std::cell::RefCell;
use std::collections::BTreeMap;

use gasho_plugin::PluginError;
use gasho_plugin::gh::{num, text};
use gasho_plugin::time::now;
use serde_json::{Value, json};

use super::{Answer, done};
use crate::gh::{text_arg, worktree_arg};
use crate::store;

/// A page that claimed and went away leaves the worktree to the others after this. Removing may take 90 seconds.
const CLAIM_MS: u64 = 2 * 60_000;

gasho_plugin::part_static! {
    /// Until when each worktree is claimed.
    static CLAIMS: RefCell<BTreeMap<String, u64>> = RefCell::default();
}

/// { action, worktree, seenAt?, problem? }. "claim" → { claimed }: it may go on, and no other page tries the same
/// worktree for [`CLAIM_MS`] (pages open in several browsers each look). `seenAt` is the worktree's in the list the page
/// read: one that Gasho showed after that is in use, and is not claimed (a page of a version before gives none).
/// "failed" with `problem`: it was not removed, which the merged section shows; it is not tried again until the worktree
/// is used after now. "removed": it is gone, and nothing of it is kept.
pub fn auto_remove(p: &Value) -> Answer {
    let worktree = worktree_arg(&p["worktree"])?;
    let now = now();
    match text(&p["action"]) {
        Some("claim") => return Ok(json!({ "claimed": claim(worktree, num(&p["seenAt"]), now) })),
        Some("failed") => {
            let problem = text_arg(&p["problem"], "削除しなかった理由", 1000)?;
            store::not_removed(worktree, problem, now);
        }
        Some("removed") => store::forget(worktree),
        _ => {
            return Err(PluginError::user(
                "自動で削除する worktree への操作の指定が正しくありません。",
            ));
        }
    }
    CLAIMS.with(|c| c.borrow_mut().remove(worktree));
    done()
}

/// Nothing waits (`.await`) between the checks and the claim: two pages that claim at once must not both pass them.
fn claim(worktree: &str, listed: Option<f64>, now: u64) -> bool {
    CLAIMS.with(|c| {
        let mut claims = c.borrow_mut();
        let is_claimed = claims.get(worktree).is_some_and(|until| *until > now);
        let is_shown_since = listed.is_some_and(|at| store::seen_at(worktree) > at);
        if is_claimed || is_shown_since {
            return false;
        }
        claims.insert(worktree.into(), now + CLAIM_MS);
        true
    })
}
