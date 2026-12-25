// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What a tree shows, by what the person reads and presses in it.
#![allow(dead_code)]

use gasho_plugin::tree::{Button, Node, Part, Press, Row, Target, Tone, WitTree, children};

/// Its nodes in the order they are drawn, those of its head first.
pub fn nodes(tree: &WitTree) -> Vec<&Node> {
    fn put<'t>(tree: &'t WitTree, index: usize, out: &mut Vec<&'t Node>) {
        let node = &tree.nodes[index];
        out.push(node);
        for child in children(&node.part) {
            put(tree, child as usize, out);
        }
    }
    let mut out = Vec::new();
    for action in tree.header.iter().flat_map(|h| &h.actions) {
        put(tree, *action as usize, &mut out);
    }
    put(tree, tree.nodes.len() - 1, &mut out);
    out
}

/// Its texts in that order, with the numbers beside the labels of buttons; a time is "<time>".
pub fn texts(tree: &WitTree) -> Vec<&str> {
    nodes(tree).into_iter().flat_map(|n| texts_of(&n.part)).collect()
}

fn texts_of(part: &Part) -> Vec<&str> {
    match part {
        Part::Text(p) => vec![&p.text],
        Part::Markdown(p) => vec![&p.text],
        Part::Badge(p) => vec![&p.label],
        Part::Button(p) => [Some(&p.label), p.badge.as_ref()]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect(),
        Part::Row(p) => vec![&p.title],
        Part::Disclosure(p) => vec![&p.summary],
        Part::Progress(p) => p.label.iter().map(String::as_str).collect(),
        Part::Time(_) => vec!["<time>"],
        _ => Vec::new(),
    }
}

pub fn says(tree: &WitTree, text: &str) -> bool {
    texts(tree).contains(&text)
}

pub fn tone_of(tree: &WitTree, text: &str) -> Option<Tone> {
    nodes(tree).into_iter().find_map(|n| match &n.part {
        Part::Text(p) if p.text == text => Some(p.tone),
        Part::Badge(p) if p.label == text => Some(p.tone),
        _ => None,
    })
}

pub fn rows(tree: &WitTree) -> Vec<&Row> {
    let all = nodes(tree).into_iter();
    all.filter_map(|n| match &n.part {
        Part::Row(r) => Some(r),
        _ => None,
    })
    .collect()
}

/// The texts of what a row has under its title.
pub fn meta<'t>(tree: &'t WitTree, row: &Row) -> Vec<&'t str> {
    let mut out = Vec::new();
    let mut left: Vec<u32> = row.meta.iter().rev().copied().collect();
    while let Some(index) = left.pop() {
        let part = &tree.nodes[index as usize].part;
        out.extend(texts_of(part));
        left.extend(children(part).into_iter().rev());
    }
    out
}

/// The button with this label, or, of an icon only, with this tooltip.
pub fn button<'t>(tree: &'t WitTree, name: &str) -> Option<&'t Button> {
    nodes(tree).into_iter().find_map(|n| match &n.part {
        Part::Button(b) if b.label == name || (b.label.is_empty() && b.tooltip.as_deref() == Some(name)) => Some(b),
        _ => None,
    })
}

/// Where a press goes: the panel or the URL, and the params.
pub fn goes_to(press: &Press) -> (String, Vec<(&str, &str)>) {
    let Press::Open(target) = press else {
        panic!("it opens nothing: {press:?}");
    };
    place_of(target)
}

pub fn place_of(target: &Target) -> (String, Vec<(&str, &str)>) {
    fn strs(all: &[(String, String)]) -> Vec<(&str, &str)> {
        all.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect()
    }
    match target {
        Target::Panel(p) => (p.id.clone(), strs(&p.params)),
        Target::SessionPanel(p) => (
            format!("{}/{}/{}", p.session.machine, p.session.session_id, p.panel),
            strs(&p.params),
        ),
        Target::Url(url) => (url.clone(), Vec::new()),
        other => panic!("another place: {other:?}"),
    }
}
