// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Lists.

use gasho_plugin::tree::{BoardColumn, Column, Gap, Icon, MenuItem, NodeRef, Press, TimeFormat, Tone, Tree};

use super::show::PICTURE;
use crate::view::Scene;

pub fn draw<'t>(t: &'t Tree, s: &Scene) -> NodeRef<'t> {
    t.column([
        rows(t, s),
        table(t),
        t.section("ボード（カードを動かせる）", [board(t, s)]),
        t.section("ボード（動かせない）", [still(t)]),
    ])
    .gap(Gap::Large)
}

fn rows<'t>(t: &'t Tree, s: &Scene) -> NodeRef<'t> {
    let long = "長い題です。".repeat(20);
    let menu = || {
        t.menu(
            "",
            [
                MenuItem::new("開く", "row-menu"),
                MenuItem::new("消す", "row-menu").danger(),
            ],
        )
    };
    let all = t.rows([
        t.item("すべてあるもの")
            .icon(Icon::new("git-pull-request").tone(Tone::Success).label("開いている"))
            .subtitle("#17 · 2 行目")
            .meta([
                t.badge("bug").color("#d73a4a"),
                t.text("4rna").small(),
                t.image(PICTURE, "人").max_width(16).round(),
            ])
            .trailing([
                t.time(s.state.since, TimeFormat::Relative),
                menu().icon("ellipsis").ghost().tooltip("操作"),
            ])
            .children([t.code("行の下の記録").max_lines(3)])
            .press("row")
            .tooltip("行を指したときに出る説明")
            .key("all"),
        t.item(long.as_str()).press("row").key("cut"),
        t.item(long.as_str()).wrap().press("row").key("wrapped"),
        t.item("選ばれている")
            .icon("check")
            .press("row")
            .selected()
            .key("selected"),
        t.item("押すとメニューが開く").menu(menu()).key("menu"),
        t.item("写す")
            .icon("copy")
            .press(Press::Copy("行から写した文".into()))
            .key("copy"),
        t.item("押せない"),
    ]);
    t.section("行の一覧", [all])
}

fn table<'t>(t: &'t Tree) -> NodeRef<'t> {
    let columns = [Column::new("名前"), Column::new("数").numeric(), Column::new("操作")];
    let rows = [("りんご", 3), ("みかん", 12), ("ぶどう", 1024)].map(|(name, count)| {
        [
            t.text(name),
            t.text(count.to_string()),
            t.button("押す", "cell").ghost().key(name),
        ]
    });
    t.section("表", [t.table(columns, rows)])
}

/// The board whose cards the person moves.
pub fn board<'t>(t: &'t Tree, s: &Scene) -> NodeRef<'t> {
    let columns = s.state.board.iter().map(|(id, cards)| {
        let (title, icon) = match *id {
            "todo" => ("これから", "circle"),
            "doing" => ("途中", "circle-dot"),
            "done" => ("済んだもの", "circle-check"),
            _ => ("空の列", "circle-dashed"),
        };
        // As if 9 more were folded away, in a column wider than the others.
        let more = (*id == "done").then(|| cards.len() as u32 + 9);
        let cards = cards.iter().map(|key| card(t, key).key(key.as_str()));
        let column = BoardColumn::new(*id, title, cards)
            .icon(icon)
            .hint("列の題を指したときに出る説明")
            .trailing([t.button("", "column").icon("plus").ghost().tooltip("足す").key(*id)]);
        match more {
            Some(count) => column.count(count).width(360),
            None => column,
        }
    });
    t.board(columns.collect::<Vec<_>>()).on_move("move").key("board")
}

/// A card of the board: most have a frame of their own, and one is a row, which the app frames.
fn card<'t>(t: &'t Tree, key: &str) -> NodeRef<'t> {
    match key {
        "card-2" => t
            .card([t.text("押すとメニュー")])
            .menu(t.menu("操作", [MenuItem::new("開く", "card-menu")])),
        "card-3" => t.item("行のカード").subtitle("枠はアプリが描く").press("card"),
        "card-4" => t
            .card([t.text("知らせのあるカード"), t.badge("急ぎ").tone(Tone::Danger)])
            .tone(Tone::Warning),
        _ => t
            .card([t.text(key), t.text("つかんで動かせます").muted()])
            .press("card"),
    }
}

fn still<'t>(t: &'t Tree) -> NodeRef<'t> {
    let column = |id: &str| BoardColumn::new(id, id, [t.card([t.text("動かない")]).key(format!("still-{id}"))]);
    t.board([column("a"), column("b")]).key("still")
}
