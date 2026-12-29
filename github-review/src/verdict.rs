// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The verdict of a review, as the daemon part and the hub part read it: the mark in the comment that the Agent posts on
//! the pull request (daemon/verdict.rs reads it, hub/progress.rs says where the review is).

/// A mark's sha names the head: the whole of it, or (a hand-written one) its start.
pub fn same_head(sha: &str, head: Option<&str>) -> bool {
    head.is_some_and(|h| h.to_ascii_lowercase().starts_with(sha))
}
