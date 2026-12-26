// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The verdict of a review, as the Agent writes it in the comment it posts on the pull request: a mark the page of GitHub
//! does not show, `<!-- gasho-review verdict=mergeable sha=<the head reviewed> -->` (`verdict` is "mergeable" or
//! "changes"). Comments on GitHub have it since the first versions: it is read as ../verdict.ts, of the web part, reads it.

use gasho_plugin::js;
use serde::Serialize;

use crate::gh::Comment;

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

/// `text` after `word`, its letters in any case.
fn after<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    let (start, rest) = text.split_at_checked(word.len())?;
    start.eq_ignore_ascii_case(word).then_some(rest)
}

/// `text` after one white space or more.
fn after_space(text: &str) -> Option<&str> {
    let rest = text.trim_start_matches(js::is_space);
    (rest.len() < text.len()).then_some(rest)
}

/// The mark that starts `text`, after its "<!--".
fn mark_at(text: &str) -> Option<(&'static str, String)> {
    let text = after(text.trim_start_matches(js::is_space), "gasho-review")?;
    let text = after(after_space(text)?, "verdict=")?;
    let (verdict, text) = ["mergeable", "changes"]
        .into_iter()
        .find_map(|v| Some((v, after(text, v)?)))?;
    let text = after(after_space(text)?, "sha=")?;
    let len = text.bytes().take_while(u8::is_ascii_hexdigit).count();
    let (sha, text) = text.split_at(len);
    let ends = text.trim_start_matches(js::is_space).starts_with("-->");
    ((7..=40).contains(&len) && ends).then(|| (verdict, sha.to_ascii_lowercase()))
}

/// The mark of a comment's body (the last, when it holds several).
fn read_mark(body: &str) -> Option<(&'static str, String)> {
    body.rmatch_indices("<!--")
        .find_map(|(at, start)| mark_at(&body[at + start.len()..]))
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

/// A mark's sha names the head: the whole of it, or (a hand-written one) its start.
pub fn same_head(sha: &str, head: Option<&str>) -> bool {
    head.is_some_and(|h| h.to_ascii_lowercase().starts_with(sha))
}
