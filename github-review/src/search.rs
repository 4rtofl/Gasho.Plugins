// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The search words of the review page, as GitHub's search reads them, and what the page does with them. The daemon part
//! puts what several searches of a working server found in their order, and the hub part the lists of several working
//! servers. The upper part of the page lists only open pull requests.

use gasho_plugin::js;

/// What the words can sort by, of a pull request (ISO 8601).
pub trait Dated {
    fn created_at(&self) -> Option<&str>;
    fn updated_at(&self) -> Option<&str>;
}

impl<T: Dated> Dated for &T {
    fn created_at(&self) -> Option<&str> {
        (*self).created_at()
    }

    fn updated_at(&self) -> Option<&str> {
        (*self).updated_at()
    }
}

/// The words split as GitHub's search splits them: on spaces, but not inside double quotes (label:"good first issue").
pub fn split_words(words: &str) -> Vec<&str> {
    let mut quoted = false;
    words
        .split(move |c| {
            quoted ^= c == '"';
            !quoted && js::is_space(c)
        })
        .filter(|w| !w.is_empty())
        .collect()
}

struct Qualifier {
    not: bool,
    key: String,
    /// In lower case, without its quotes.
    value: String,
}

fn qualifier(token: &str) -> Option<Qualifier> {
    let (not, token) = match token.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, token),
    };
    let (key, value) = token.split_once(':')?;
    if key.is_empty() || value.is_empty() || !key.bytes().all(|b| b.is_ascii_alphabetic() || b == b'-') {
        return None;
    }
    let value = value.strip_prefix('"').unwrap_or(value);
    Some(Qualifier {
        not,
        key: key.to_ascii_lowercase(),
        value: value.strip_suffix('"').unwrap_or(value).to_lowercase(),
    })
}

/// A word about the state, and whether it lets an open pull request through.
fn state(token: &str) -> Option<bool> {
    let q = qualifier(token)?;
    let open = match (q.key.as_str(), q.value.as_str()) {
        ("is" | "state", "open") | ("is", "unmerged") => true,
        ("is" | "state", "closed" | "merged") => false,
        _ => return None,
    };
    Some(open != q.not)
}

/// The words for open pull requests only: without those about the state (is:open, is:merged, state:closed…), to go after
/// is:open. None when they find no open one (is:merged, -is:open…).
pub fn open_words(words: &str) -> Option<String> {
    let tokens = split_words(words);
    if tokens.iter().any(|t| state(t) == Some(false)) {
        return None;
    }
    let rest: Vec<&str> = tokens.into_iter().filter(|t| state(t).is_none()).collect();
    Some(rest.join(" "))
}

/// "…-asc" and "…-desc" of `text` apart; the newest or the most first without either.
pub fn direction(text: &str) -> (&str, bool) {
    match text.strip_suffix("-asc") {
        Some(by) => (by, false),
        None => (text.strip_suffix("-desc").unwrap_or(text), true),
    }
}

/// The time (ms since the epoch) of a field of GitHub's; 0 when it is none.
pub fn time_of(at: Option<&str>) -> i64 {
    at.and_then(js::time).unwrap_or(0)
}

/// Pull requests of several searches in the order of `words` (the newest first without a sort:); those from the same
/// search keep their order, as do all of them in an order the page cannot follow (reactions…).
pub fn in_order<T: Dated>(mut prs: Vec<T>, words: &str) -> Vec<T> {
    let sort = split_words(words)
        .into_iter()
        .filter_map(qualifier)
        .find(|q| !q.not && q.key == "sort");
    let (by, desc) = sort.as_ref().map_or(("created", true), |q| direction(&q.value));
    let at = |p: &T| match by {
        "created" => time_of(p.created_at()),
        "updated" => time_of(p.updated_at()),
        _ => 0,
    };
    prs.sort_by_key(|p| if desc { -at(p) } else { at(p) });
    prs
}
