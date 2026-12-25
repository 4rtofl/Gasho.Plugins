// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What lays out the others.

use gasho_plugin::tree::{Align, Gap, Icon, MenuEntry, MenuItem, NodeRef, SplitNarrow, Tone, Tree};

use crate::view::Scene;

pub fn draw<'t>(t: &'t Tree, _: &Scene) -> NodeRef<'t> {
    let gaps = [
        (Gap::None, "none"),
        (Gap::Small, "small"),
        (Gap::Medium, "medium"),
        (Gap::Large, "large"),
    ];
    let gaps = gaps.map(|(gap, name)| {
        t.row([t.text(name).mono(), t.badge("1"), t.badge("2"), t.badge("3")])
            .gap(gap)
    });
    let aligns = [
        (Align::Start, "start"),
        (Align::Center, "center"),
        (Align::End, "end"),
        (Align::Stretch, "stretch"),
    ];
    let aligns = aligns.map(|(align, name)| {
        let high = t.column([t.text("高い"), t.text("もの")]);
        t.row([t.text(name).mono(), high, t.badge("低い")]).align(align)
    });
    let wrapped = t.row((1..=24).map(|n| t.badge(format!("折り返す {n}"))));
    let spread = t.row([t.text("左の端"), t.text("まんなか"), t.text("右の端")]).spread();

    let splits = [
        (SplitNarrow::SideAbove, "狭いと、一覧が上"),
        (SplitNarrow::SideBelow, "狭いと、一覧が下"),
        (SplitNarrow::MainOnly, "狭いと、本文だけ"),
        (SplitNarrow::SideOnly, "狭いと、一覧だけ"),
    ];
    let splits = splits.map(|(narrow, text)| {
        let main = t.card([t.text("本文").strong(), t.text(text)]);
        let side = t.card([t.text("一覧")]);
        let first = matches!(narrow, SplitNarrow::SideAbove | SplitNarrow::SideOnly);
        t.split(main, side)
            .narrow(narrow)
            .side_width(160)
            .when(first, NodeRef::side_first)
    });

    let wide = t
        .split(
            t.card([
                t.text("本文").strong(),
                t.text("横に 480 とれないと、狭い場所の並びになる"),
            ]),
            t.card([t.text("一覧")]),
        )
        .side_width(160)
        .main_width(480);
    // Of a column that says nothing of how it aligns, what is a place of its own is as wide as it, and the rest is not.
    let long = "とても長い題の行。".repeat(20);
    let places = t.column([
        t.section("見出し", [t.text("列の幅いっぱい")]),
        t.split(t.card([t.text("本文")]), t.card([t.text("一覧")]))
            .side_width(160),
        t.rows([t.item(long.as_str()), t.item(long.as_str()).wrap()]),
        t.badge("文字の幅"),
        t.button("文字の幅", "press"),
    ]);

    let lines = |n: u32| t.column((1..=n).map(|n| t.text(format!("{n} 行目")))).gap(Gap::None);
    let scrolls = t.row([
        t.scroll(lines(30), Some(120)).key("from-start"),
        t.scroll(lines(30), Some(120)).follow_end().key("from-end"),
    ]);

    let section = t
        .section("見出しの中の見出し", [t.text("中身")])
        .icon(Icon::new("info").tone(Tone::Accent).label("説明"))
        .trailing([t.badge("3"), t.button("足す", "press").icon("plus").ghost()]);

    let tones = [
        (Tone::Neutral, "neutral"),
        (Tone::Accent, "accent"),
        (Tone::Success, "success"),
        (Tone::Warning, "warning"),
        (Tone::Danger, "danger"),
        (Tone::Merged, "merged"),
    ];
    let mut cards = tones
        .map(|(tone, name)| t.card([t.text(name).mono()]).tone(tone))
        .to_vec();
    let menu = [
        MenuEntry::Heading("カードのメニュー".into()),
        MenuItem::new("開く", "card-open").icon("folder-open").into(),
        MenuItem::new("消す", "card-remove").icon("trash-2").danger().into(),
    ];
    cards.extend([
        t.card([t.text("押せる"), t.button("中のボタン", "card-button")])
            .press("card")
            .tooltip("カードを押したときに出る説明")
            .key("card"),
        t.card([t.text("選ばれている")]).selected(),
        t.card([t.text("押すとメニュー")])
            .menu(t.menu("メニュー", menu))
            .key("card-menu"),
        t.card([t.text("押すと小さな窓")])
            .menu(t.popover("窓", [t.text("カードの横に出る窓")]))
            .key("card-popover"),
    ]);

    t.column([
        t.section("横に並べる（間）", gaps),
        t.section("横に並べる（揃え方）", aligns),
        t.section("折り返す・端まで広げる", [wrapped, spread]),
        t.section("2 つ並べる", splits.into_iter().chain([wide])),
        t.section("揃え方を書かない縦の並び", [places]),
        t.section("スクロールする（始めから・終わりから）", [scrolls]),
        t.section("見出し", [section, t.divider(), t.text("線の下")]),
        t.section("カード", [t.row(cards).align(Align::Start)]),
    ])
    .gap(Gap::Large)
}
