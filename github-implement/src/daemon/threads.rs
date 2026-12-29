// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A pull request's threads of comments on lines of the code, as GitHub's Conversation tab shows them under the review
//! whose comment starts them: the file and the line, the end of the diff the first comment was written on, and the first
//! comment with its replies. The conversation's first page reads them with the reviews ([`crate::ops`], "comments").

use std::collections::{BTreeMap, BTreeSet};

use gasho_plugin::gh::{clip, cut, filled, https_url, json_num, login, num, text};
use gasho_plugin::js;
use serde_json::{Value, json};

use crate::gh::{map, nodes};

/// Lines of the diff above a comment on one line, as GitHub shows them.
const DIFF_CONTEXT: usize = 4;
/// A range longer than this shows its last lines only.
const DIFF_MAX: usize = 20;
const DIFF_LINE_MAX: usize = 500;
/// What the threads may come to as JSON: past it the oldest are left out (the review still links to GitHub).
const MAX_BYTES: usize = 4 * 1024 * 1024;

/// The latest threads, each with its first comments, for the query of the conversation's first page. The hunk of the
/// first comment only: every comment of a thread has the same one, which may be hundreds of lines.
macro_rules! threads_query {
    ($avatar:expr) => {
        concat!(
            "reviewThreads(last: 100) @include(if: $reviews) { nodes { isResolved isOutdated path line startLine originalLine originalStartLine diffSide startDiffSide hunk: comments(first: 1) { nodes { diffHunk } } comments(first: 50) { totalCount nodes { url body isMinimized createdAt author { login ",
            $avatar,
            " } pullRequestReview { id state } } } } }"
        )
    };
}
pub(crate) use threads_query;

/// What a review of the conversation shows of the threads.
#[derive(Default)]
pub struct OfReview {
    /// Those its comments start, oldest first.
    pub threads: Vec<Value>,
    /// Its comments in threads under other reviews, one per comment.
    pub replies: Vec<Value>,
}

/// The first line of a range of lines.
struct Start {
    line: f64,
    /// Of the lines the diff takes away.
    old: bool,
}

/// The numbers that a hunk's head gives its first line, on the old side and on the new.
fn hunk_head(head: &str) -> Option<(u64, u64)> {
    fn side<'a>(rest: &'a str, end: &str) -> Option<(u64, &'a str)> {
        let digits = |t: &str| t.bytes().take_while(u8::is_ascii_digit).count();
        let (line, mut rest) = rest.split_at(digits(rest));
        if let Some(count) = rest.strip_prefix(',').filter(|c| digits(c) > 0) {
            rest = &count[digits(count)..];
        }
        Some((line.parse().ok()?, rest.strip_prefix(end)?))
    }
    let (old, rest) = side(head.strip_prefix("@@ -")?, " +")?;
    let (new, _) = side(rest, " @@")?;
    Some((old, new))
}

/// The end of a comment's diff hunk, which GitHub ends at the line commented on: the last DIFF_CONTEXT lines, or the
/// range from `start` (at most DIFF_MAX lines).
fn diff_tail(hunk: &str, start: Option<Start>) -> Vec<Value> {
    let mut rest = hunk.split('\n');
    let Some((mut old, mut new)) = rest.next().and_then(hunk_head) else {
        return Vec::new();
    };
    let mut rest = rest.peekable();
    // Each with its numbers.
    let mut lines: Vec<(Option<u64>, Option<u64>, Value)> = Vec::new();
    while let Some(l) = rest.next() {
        let kind = match l.bytes().next() {
            Some(b'+') => "add",
            Some(b'-') => "del",
            Some(b' ') => "same",
            // An empty line is an empty line of both sides that lost its space, unless it ends the hunk.
            None if rest.peek().is_some() => "same",
            // "\ No newline at end of file" is no line.
            _ => continue,
        };
        let on_old = (kind != "add").then_some(old);
        let on_new = (kind != "del").then_some(new);
        old += u64::from(on_old.is_some());
        new += u64::from(on_new.is_some());
        let line = map([
            ("kind", Some(kind.into())),
            ("old", on_old.map(Into::into)),
            ("new", on_new.map(Into::into)),
            (
                "text",
                Some(cut(l.get(1..).unwrap_or_default(), DIFF_LINE_MAX, "").into()),
            ),
        ]);
        lines.push((on_old, on_new, line.into()));
    }
    let len = lines.len();
    let at = start.and_then(|s| {
        let is = |n: &Option<u64>| n.is_some_and(|n| n as f64 == s.line);
        lines.iter().position(|(old, new, _)| is(if s.old { old } else { new }))
    });
    let from = at.unwrap_or(len).min(len.saturating_sub(DIFF_CONTEXT));
    let shown = lines.drain(from.max(len.saturating_sub(DIFF_MAX))..);
    shown.map(|(_, _, line)| line).collect()
}

struct Found<'a> {
    at: &'a str,
    /// The review it is under.
    owner: &'a str,
    path: &'a str,
    /// The review and the page of each comment of another review.
    replies: Vec<(&'a str, &'a str)>,
    thread: Value,
}

/// The threads that `raw` ([`threads_query`]) has, by the review that shows each: the one of its first comment, or, when
/// that review is not among `reviews` (the ones read), that of the oldest of its comments whose review is. `see` takes
/// each author, for the pictures. The comments of gh's login's review not yet submitted are left out, as the review is
/// not shown.
pub fn by_review<'a>(
    raw: &'a Value,
    reviews: &BTreeSet<&str>,
    see: impl FnMut(&'a Value),
) -> BTreeMap<&'a str, OfReview> {
    up_to(MAX_BYTES, raw, reviews, see)
}

fn up_to<'a>(
    max: usize,
    raw: &'a Value,
    reviews: &BTreeSet<&str>,
    mut see: impl FnMut(&'a Value),
) -> BTreeMap<&'a str, OfReview> {
    let threads = nodes(raw).iter();
    let mut found: Vec<Found> = threads.filter_map(|t| of_thread(t, reviews, &mut see)).collect();
    found.sort_by(|a, b| js::locale_compare(a.at, b.at));
    // Past `max`, the oldest are left out, with their replies.
    let sizes: Vec<usize> = found.iter().map(|f| f.thread.to_string().len() + 1).collect();
    let mut size = 1 + sizes.iter().sum::<usize>().max(1);
    let out = sizes.iter().take_while(|s| {
        let over = size > max;
        size -= if over { **s } else { 0 };
        over
    });
    let out = out.count();
    let mut by_review: BTreeMap<&str, OfReview> = BTreeMap::new();
    for f in found.drain(out..) {
        by_review.entry(f.owner).or_default().threads.push(f.thread);
        for (review, url) in f.replies {
            let reply = json!({ "path": f.path, "url": url, "review": f.owner });
            by_review.entry(review).or_default().replies.push(reply);
        }
    }
    by_review
}

fn of_thread<'a>(t: &'a Value, reviews: &BTreeSet<&str>, see: &mut impl FnMut(&'a Value)) -> Option<Found<'a>> {
    let path = filled(&t["path"])?;
    let read = nodes(&t["comments"]);
    let mut comments = Vec::new();
    // The review of each that is among those read, with the comment's page.
    let mut of_reviews: Vec<(&str, &str)> = Vec::new();
    let mut first = None;
    for c in read {
        let review = &c["pullRequestReview"];
        let (Some(url), Some(at)) = (https_url(&c["url"]), filled(&c["createdAt"])) else {
            continue;
        };
        if text(&review["state"]) == Some("PENDING") {
            continue;
        }
        see(&c["author"]);
        first = first.or(Some(at));
        let author = login(&c["author"]).filter(|a| !a.is_empty());
        let minimized = c["isMinimized"] == true;
        let body = if minimized {
            String::new()
        } else {
            clip(text(&c["body"]).unwrap_or_default())
        };
        comments.push(Value::from(map([
            ("url", Some(url.into())),
            ("author", author.map(Into::into)),
            ("createdAt", Some(at.into())),
            ("body", Some(body.into())),
            ("minimized", minimized.then(|| true.into())),
        ])));
        of_reviews.extend(
            filled(&review["id"])
                .filter(|id| reviews.contains(id))
                .map(|id| (id, url)),
        );
    }
    let owner = of_reviews.first()?.0;
    of_reviews.retain(|(id, _)| *id != owner);
    // The line the first comment was written on, as the diff numbers it: GitHub's line now may be another, and an
    // outdated thread has none.
    let original = num(&t["originalLine"]);
    let line = original.or_else(|| num(&t["line"]));
    let start = num(&t[if original.is_some() {
        "originalStartLine"
    } else {
        "startLine"
    }]);
    let hunk = nodes(&t["hunk"]).first().and_then(|h| text(&h["diffHunk"]));
    let diff = diff_tail(
        hunk.unwrap_or_default(),
        start.map(|line| Start {
            line,
            old: t["startDiffSide"] == "LEFT",
        }),
    );
    let more = num(&t["comments"]["totalCount"]).unwrap_or(0.0) - read.len() as f64;
    let thread = map([
        ("path", Some(path.into())),
        ("line", line.map(json_num)),
        ("startLine", start.filter(|_| start != line).map(json_num)),
        // On the lines the diff takes away: the numbers are the old file's.
        ("old", (t["diffSide"] == "LEFT").then(|| true.into())),
        ("resolved", Some((t["isResolved"] == true).into())),
        ("outdated", Some((t["isOutdated"] == true).into())),
        ("diff", Some(diff.into())),
        // The first and its replies, oldest first.
        ("comments", Some(comments.into())),
        // Replies past those read, which GitHub has.
        ("more", Some(json_num(more.max(0.0)))),
    ]);
    Some(Found {
        at: first?,
        owner,
        path,
        replies: of_reviews,
        thread: thread.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn past_the_size_the_threads_may_come_to_the_oldest_are_left_out_with_the_replies_in_them() {
        let comment = |minute: u32, review: &str| {
            json!({
                "url": format!("https://github.com/o/r/pull/1#discussion_r{minute}"),
                "createdAt": format!("2026-12-01T10:0{minute}:00Z"),
                "body": "あ".repeat(500),
                "pullRequestReview": { "id": review },
            })
        };
        let thread = |path: &str, comments: Vec<Value>| json!({ "path": path, "comments": { "nodes": comments } });
        let raw = json!({ "nodes": [
            thread("a", vec![comment(1, "A"), comment(9, "B")]),
            thread("b", vec![comment(2, "A")]),
            thread("c", vec![comment(3, "A")]),
        ] });
        let paths = |max: usize| {
            let by_review = up_to(max, &raw, &BTreeSet::from(["A", "B"]), |_| {});
            let of = |id: &str| by_review.get(id);
            let paths = of("A").map_or(Vec::new(), |a| a.threads.iter().map(|t| t["path"].clone()).collect());
            (paths, of("B").is_some())
        };
        let all = by_review(&raw, &BTreeSet::from(["A", "B"]), |_| {})
            .remove("A")
            .unwrap()
            .threads;
        let size = Value::from(all).to_string().len();
        assert_eq!(paths(size), (vec![json!("a"), json!("b"), json!("c")], true));
        assert_eq!(paths(size - 1), (vec![json!("b"), json!("c")], false));
        assert_eq!(paths(5000), (vec![json!("b"), json!("c")], false));
        assert_eq!(paths(10), (vec![], false));
    }
}
