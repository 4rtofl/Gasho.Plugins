// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! An item's news: the latest comment, review and finished check its screen showed while its tab was open (the marks),
//! and what came after them, which the item's worktree tab counts.

use gasho_plugin::gh::{list, text};
use gasho_plugin::js;
use serde::Serialize;
use serde_json::{Map, Value, json};

/// The latest comment, review and finished check of an item that its screen showed (ISO 8601 each); None: none.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Marks {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check: Option<String>,
}

/// The first of the latest of `times`, without what is no time: marks come from a browser and from a file too.
fn latest<'a>(times: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let timed = times.into_iter().filter_map(|t| Some((js::time(t)?, t)));
    timed
        .reduce(|best, t| if t.0 > best.0 { t } else { best })
        .map(|(_, t)| t)
}

/// The times of an item's comments, of its reviews, and at which its checks finished.
fn times(item: &Map<String, Value>) -> [Vec<&str>; 3] {
    let of = |key: &str| item.get(key).map_or(&[][..], list).iter();
    [
        of("comments").filter_map(|c| text(&c["createdAt"])).collect(),
        of("reviews").filter_map(|r| text(&r["submittedAt"])).collect(),
        of("checksFinishedAt").filter_map(text).collect(),
    ]
}

impl Marks {
    /// The latest of an item's comments, of its reviews, and of the times its checks finished.
    pub fn latest_of<'a>(
        comments: impl Iterator<Item = &'a str>,
        reviews: impl Iterator<Item = &'a str>,
        checks: impl Iterator<Item = &'a str>,
    ) -> Self {
        Self {
            comment: latest(comments).map(Into::into),
            review: latest(reviews).map(Into::into),
            check: latest(checks).map(Into::into),
        }
    }

    /// Those of the item as it is.
    pub fn of(item: &Map<String, Value>) -> Self {
        let [comments, reviews, checks] = times(item).map(Vec::into_iter);
        Self::latest_of(comments, reviews, checks)
    }

    /// Those of a file.
    pub fn read(v: &Value) -> Self {
        let of = |key: &str| text(&v[key]).filter(|t| js::time(t).is_some()).map(Into::into);
        Self {
            comment: of("comment"),
            review: of("review"),
            check: of("check"),
        }
    }

    /// The later of each: what a screen showed once stays seen, though a screen with an older read tells it after.
    pub fn later(&self, other: &Self) -> Self {
        let of = |a: &Option<String>, b: &Option<String>| {
            latest([a, b].into_iter().flatten().map(String::as_str)).map(Into::into)
        };
        Self {
            comment: of(&self.comment, &other.comment),
            review: of(&self.review, &other.review),
            check: of(&self.check, &other.check),
        }
    }

    /// What the item has after them; None when nothing. A mark that is not there was none: then everything of its kind is
    /// new.
    pub fn news(&self, item: &Map<String, Value>) -> Option<Value> {
        let [comments, reviews, checks] = times(item);
        let after = |times: Vec<&str>, mark: &Option<String>| {
            let mark = mark.as_deref().and_then(js::time);
            let times = times.into_iter().filter_map(js::time);
            times.filter(|t| mark.is_none_or(|m| *t > m)).count()
        };
        let comments = after(comments, &self.comment);
        let reviews = after(reviews, &self.review);
        let checks = after(checks, &self.check);
        (comments + reviews + checks > 0).then(|| json!({ "comments": comments, "reviews": reviews, "checks": checks }))
    }
}
