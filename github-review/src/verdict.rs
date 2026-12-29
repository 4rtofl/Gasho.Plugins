// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The verdict of a review, as the daemon part and the hub part read it: the mark in the comment that the Agent posts on
//! the pull request (daemon/verdict.rs reads it, hub/progress.rs says where the review is):
//! `<!-- gasho-review verdict=mergeable sha=<the head> -->`.

use gasho_plugin::js;

/// A mark's sha names the head: the whole of it, or (a hand-written one) its start.
pub fn same_head(sha: &str, head: Option<&str>) -> bool {
    head.is_some_and(|h| h.to_ascii_lowercase().starts_with(sha))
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

/// The mark that starts `text`, after its "<!--": its verdict, its sha, and the text after it.
fn mark_at(text: &str) -> Option<(&'static str, String, &str)> {
    let text = after(text.trim_start_matches(js::is_space), "gasho-review")?;
    let text = after(after_space(text)?, "verdict=")?;
    let (verdict, text) = ["mergeable", "changes"]
        .into_iter()
        .find_map(|v| Some((v, after(text, v)?)))?;
    let text = after(after_space(text)?, "sha=")?;
    let len = text.bytes().take_while(u8::is_ascii_hexdigit).count();
    let (sha, text) = text.split_at(len);
    let rest = text.trim_start_matches(js::is_space).strip_prefix("-->")?;
    (7..=40)
        .contains(&len)
        .then(|| (verdict, sha.to_ascii_lowercase(), rest))
}

/// The mark of a comment's body (the last, when it holds several): its verdict, and the sha of the head it is of.
pub fn read_mark(body: &str) -> Option<(&'static str, String)> {
    body.rmatch_indices("<!--").find_map(|(at, start)| {
        let (verdict, sha, _) = mark_at(&body[at + start.len()..])?;
        Some((verdict, sha))
    })
}

/// A comment's body without its marks, to show.
pub fn without_mark(body: &str) -> String {
    let (mut out, mut rest) = (String::new(), body);
    while let Some((before, after)) = rest.split_once("<!--") {
        out.push_str(before);
        rest = match mark_at(after) {
            Some((.., after)) => after,
            None => {
                out.push_str("<!--");
                after
            }
        };
    }
    out.push_str(rest);
    out.trim_end_matches(js::is_space).to_owned()
}
