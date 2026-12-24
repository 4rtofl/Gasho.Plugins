// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Whether the conversation of an issue or pull request is locked, and why.

use gasho_plugin::gh::text;
use serde_json::Value;

use super::Answer;
use crate::args;
use crate::core::{ItemRead, failed};
use crate::gh::map;

/// { repo, number, fresh? } → LockState. `gh … view --json` has no field for it, so this reads GitHub's REST API (a pull
/// request is an issue there), which has an hourly limit of its own apart from the GraphQL points the background reads
/// use.
pub async fn locked(p: &Value) -> Answer {
    let item = ItemRead::of(p)?;
    let ItemRead { repo, number, .. } = item;
    let args = args![
        "api",
        format!("repos/{repo}/issues/{number}"),
        "--jq",
        "{locked, reason: .active_lock_reason}",
    ];
    let read = item.json(args).await;
    let read = read.map_err(failed(&format!("read whether #{number} is locked")))?;
    let locked = read["locked"] == true;
    // As gh's --reason takes them.
    let reason = match text(&read["reason"]) {
        Some("off-topic") => Some("off_topic"),
        Some("too heated") => Some("too_heated"),
        Some("resolved") => Some("resolved"),
        Some("spam") => Some("spam"),
        _ => None,
    };
    let reason = reason.filter(|_| locked).map(Into::into);
    Ok(map([("locked", Some(locked.into())), ("reason", reason)]).into())
}
