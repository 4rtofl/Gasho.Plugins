// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The answers of the methods, as JSON: what the web part of 1.2 and before showed, which a browser that was not
//! reloaded since still asks for, and what the hub part counts.

use gasho_plugin::gh::{self, CloseReason, Label};
use serde_json::{Map, Value, json};

use super::gh::{Detail, Item, List, Pull, Repo};
use crate::place::Kind;

/// Puts what is there of `fields` in `o`.
fn put<const N: usize>(o: &mut Map<String, Value>, fields: [(&str, Option<Value>); N]) {
    o.extend(fields.into_iter().filter_map(|(key, v)| Some((key.to_owned(), v?))));
}

/// The object of what is there of `fields`.
fn object<const N: usize>(fields: [(&str, Option<Value>); N]) -> Value {
    let mut o = Map::new();
    put(&mut o, fields);
    o.into()
}

fn text(v: &Option<String>) -> Option<Value> {
    v.as_deref().map(Into::into)
}

fn yes(is: bool) -> Option<Value> {
    is.then_some(Value::Bool(true))
}

pub fn list(repo: &Repo, kind: Kind, list: &List) -> Value {
    let items: Vec<Value> = list.items.iter().map(|i| item(i).into()).collect();
    object([
        ("repo", Some(repo.json())),
        ("kind", Some(kind.as_str().into())),
        ("items", Some(items.into())),
        ("truncated", Some(list.truncated.into())),
        ("disabled", yes(list.disabled)),
    ])
}

fn item(i: &Item) -> Map<String, Value> {
    let label = |l: &Label| object([("name", Some(l.name.as_str().into())), ("color", text(&l.color))]);
    let labels: Vec<Value> = i.labels.iter().map(label).collect();
    let mut o = Map::new();
    put(
        &mut o,
        [
            ("number", Some(gh::json_num(i.number))),
            ("title", Some(i.title.as_str().into())),
            ("url", Some(i.url.as_str().into())),
            ("author", text(&i.author)),
            ("createdAt", Some(i.created_at.as_str().into())),
            ("updatedAt", Some(i.updated_at.as_str().into())),
            ("labels", Some(labels.into())),
            ("draft", yes(i.draft)),
            ("head", text(&i.head)),
            ("base", text(&i.base)),
            ("review", i.review.map(|d| d.as_str().into())),
        ],
    );
    o
}

pub fn detail(d: &Detail) -> Value {
    let comments: Vec<Value> = d
        .comments
        .iter()
        .map(|c| {
            object([
                ("author", text(&c.author)),
                ("createdAt", Some(c.created_at.as_str().into())),
                ("body", Some(c.body.as_str().into())),
                ("url", text(&c.url)),
                ("minimized", yes(c.minimized)),
            ])
        })
        .collect();
    // The web part knew no other.
    let reason = d
        .reason
        .filter(|r| matches!(r, CloseReason::Completed | CloseReason::NotPlanned));
    let mut o = item(&d.item);
    put(
        &mut o,
        [
            ("kind", Some(d.kind.as_str().into())),
            ("state", Some(d.state.as_str().into())),
            ("stateReason", reason.map(|r| r.as_str().into())),
            ("closedAt", text(&d.closed_at)),
            ("mergedAt", text(&d.merged_at)),
            ("assignees", Some(d.assignees.as_slice().into())),
            ("body", Some(d.body.as_str().into())),
            ("comments", Some(comments.into())),
            (
                "commentsLeftOut",
                (d.comments_left_out > 0).then(|| d.comments_left_out.into()),
            ),
        ],
    );
    if let Some(p) = &d.pull {
        put(&mut o, pull(p));
    }
    o.into()
}

fn pull(p: &Pull) -> [(&'static str, Option<Value>); 7] {
    let reviews: Vec<Value> = p
        .reviews
        .iter()
        .map(|r| {
            object([
                ("author", text(&r.author)),
                ("submittedAt", Some(r.submitted_at.as_str().into())),
                ("state", Some(r.state.as_str().into())),
                ("body", Some(r.body.as_str().into())),
            ])
        })
        .collect();
    let files: Vec<Value> = p
        .files
        .iter()
        .map(|f| {
            json!({
                "path": f.path,
                "additions": gh::json_num(f.additions),
                "deletions": gh::json_num(f.deletions),
            })
        })
        .collect();
    let checks: Vec<Value> = p
        .checks
        .iter()
        .map(|c| {
            object([
                ("name", Some(c.name.as_str().into())),
                ("state", Some(c.state.as_str().into())),
                ("url", text(&c.url)),
            ])
        })
        .collect();
    [
        ("reviews", Some(reviews.into())),
        ("files", Some(files.into())),
        ("additions", p.additions.map(gh::json_num)),
        ("deletions", p.deletions.map(gh::json_num)),
        ("changedFiles", p.changed_files.map(gh::json_num)),
        ("commits", p.commits.map(gh::json_num)),
        ("checks", Some(checks.into())),
    ]
}
