// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The verdict of a review, as the Agent writes it in the comment it posts on the pull request: a mark the page of GitHub
//! does not show, `<!-- gasho-review verdict=mergeable sha=<the head reviewed> -->` (`verdict` is "mergeable" or
//! "changes"). Comments on GitHub have it since the first versions: what the page makes of it is in ../verdict.rs.

use serde::Serialize;

use crate::daemon::gh::Comment;
use crate::verdict::read_mark;

/// The latest mark I wrote on a pull request.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Mark {
    pub verdict: &'static str,
    /// The head that was reviewed (lower case).
    pub sha: String,
    /// The comment that holds it.
    pub url: String,
    /// ISO 8601
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
}

/// The latest mark of the comments I wrote (the oldest first); the others' never count, whatever they hold.
pub fn latest_mark(comments: &[Comment]) -> Option<Mark> {
    comments.iter().rev().filter(|c| c.mine).find_map(|c| {
        let (verdict, sha) = read_mark(&c.body)?;
        Some(Mark {
            verdict,
            sha,
            url: c.url.clone(),
            at: c.at.clone(),
        })
    })
}
