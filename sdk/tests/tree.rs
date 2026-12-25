// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The trees the builder makes: each node names only nodes before it, by their index, the last node is the root, and a
// node is held at most once (WIT parts-2).

use gasho_plugin::tree::{Part, Tone, Tree, WitTree, children, to_json};
use serde_json::json;

/// Whether the tree is as WIT parts-2 says: what gasho-daemon checks before it sends one.
fn assert_well_formed(tree: &WitTree) {
    assert!(!tree.nodes.is_empty(), "a tree has a root");
    let mut held = vec![0; tree.nodes.len()];
    for (i, node) in tree.nodes.iter().enumerate() {
        for child in children(&node.part) {
            assert!(
                (child as usize) < i,
                "node {i} names node {child}, which is not before it"
            );
            held[child as usize] += 1;
        }
    }
    let root = tree.nodes.len() - 1;
    assert_eq!(held[root], 0, "the root is held by no node");
    for (i, n) in held.iter().enumerate().take(root) {
        assert_eq!(*n, 1, "node {i} is held once");
    }
}

#[test]
fn nodes_name_only_nodes_before_them_and_the_last_is_the_root() {
    let t = Tree::new();
    let text = t
        .text("何度行っても、1 回行ったときと結果が変わらないこと。")
        .selectable();
    let retry = t.button("もう一度調べる", "retry").icon("refresh-cw");
    let copy = t.button("コピー", "copy").icon("copy").ghost();
    let buttons = t.row([retry, copy]);
    let root = t.column([text, buttons]);
    let tree = t.finish(root);

    assert_well_formed(&tree);
    assert_eq!(
        to_json(&tree),
        json!({ "nodes": [
            { "part": { "tag": "text", "val": { "text": "何度行っても、1 回行ったときと結果が変わらないこと。", "style": "normal", "tone": "neutral", "selectable": true } } },
            { "part": { "tag": "button", "val": { "label": "もう一度調べる", "press": { "tag": "action", "val": "retry" }, "style": "secondary", "icon": "refresh-cw", "busy": false, "disabled": false } } },
            { "part": { "tag": "button", "val": { "label": "コピー", "press": { "tag": "action", "val": "copy" }, "style": "ghost", "icon": "copy", "busy": false, "disabled": false } } },
            { "part": { "tag": "stack", "val": { "direction": "row", "gap": "small", "align": "center", "spread": false, "children": [1, 2] } } },
            { "part": { "tag": "stack", "val": { "direction": "column", "gap": "medium", "align": "start", "spread": false, "children": [0, 3] } } },
        ], "fill": false }),
    );
}

#[test]
fn nodes_the_root_does_not_hold_are_left_out_and_the_rest_keep_their_order() {
    let t = Tree::new();
    let unused = t.text("使わない");
    let a = t.text("a").key("a");
    let after_unused = t.badge("b").tone(Tone::Success);
    let section = t.section("見出し", [a, after_unused]);
    let root = t.disclosure("詳しく", [section]).open();
    // Made after the root: no node can hold it.
    t.divider();
    let _ = unused;
    let tree = t.finish(root);

    assert_well_formed(&tree);
    assert_eq!(tree.nodes.len(), 4);
    assert_eq!(tree.nodes[0].key.as_deref(), Some("a"));
    let Part::Section(s) = &tree.nodes[2].part else {
        panic!("node 2 is the section")
    };
    assert_eq!(s.children, [0, 1]);
    let Part::Disclosure(d) = &tree.nodes[3].part else {
        panic!("the root is the disclosure")
    };
    assert_eq!(d.children, [2]);
    assert!(d.open);
}

#[test]
fn a_root_made_before_other_nodes_is_still_last() {
    let t = Tree::new();
    let first = t.text("根");
    t.text("あとの node");
    let tree = t.finish(first);
    assert_well_formed(&tree);
    assert_eq!(tree.nodes.len(), 1);
}

#[test]
fn every_kind_of_holder_keeps_the_rule() {
    let t = Tree::new();
    let mut rows = Vec::new();
    for i in 0..50 {
        let badge = t.badge(format!("{i}"));
        let row = t.item(format!("行 {i}")).subtitle("説明").action(format!("open-{i}"));
        let stack = t.row([row, badge]);
        rows.push(stack);
    }
    let list = t.rows(rows);
    let scroll = t.scroll(list, Some(400));
    let button = t.button("足す", "add").primary();
    let empty = t.empty("何もありません").body("足すと出ます");
    let callout = t.callout(Tone::Warning, "注意", [button]);
    let root = t.column([scroll, empty, callout]);
    let tree = t.finish(root);
    assert_well_formed(&tree);
    assert_eq!(tree.nodes.len(), 50 * 3 + 6);
}

#[test]
#[should_panic(expected = "is held twice")]
fn a_node_held_twice_is_refused() {
    let t = Tree::new();
    let text = t.text("2 か所");
    let root = t.column([text, text]);
    t.finish(root);
}
