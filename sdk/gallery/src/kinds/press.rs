// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the person presses.

use std::time::Duration;

use gasho_plugin::tree::{
    Confirmation, Gap, MenuEntry, MenuItem, MenuText, NodeRef, Press, Shortcut, Target, Tone, Tree,
};

use crate::places::{PAGE, PAGE_PANEL, SESSION_PANEL, WORKTREE_VIEW};
use crate::view::{Open, Scene};

pub fn draw<'t>(t: &'t Tree, s: &Scene) -> NodeRef<'t> {
    let mut shown = vec![buttons(t, s), answers(t, s), targets(t, s), windows(t)];
    shown.extend(dialog(t, s));
    t.column(shown).gap(Gap::Large)
}

fn buttons<'t>(t: &'t Tree, s: &Scene) -> NodeRef<'t> {
    let confirm = Confirmation::new("消しますか")
        .detail("見本なので、何も消えません。")
        .button("消す");
    t.section(
        "ボタン",
        [
            t.row([
                t.button("primary", "press").primary().key("press"),
                t.button("secondary", "press").secondary(),
                t.button("ghost", "press").ghost(),
                t.button("danger", "press").danger(),
            ]),
            t.row([
                t.button("図つき", "press").icon("star"),
                t.button("", "press").icon("star").tooltip("図だけのボタン"),
                t.button("数つき", "press").badge("12"),
                t.button("入り切り", "pressed")
                    .icon("bell")
                    .pressed(s.state.pressed)
                    .key("pressed"),
                t.button("押せない", "press").disabled().tooltip("押せないわけ"),
                t.button("動いている", "press").busy(),
            ]),
            t.row([
                t.button("確かめてから", "confirmed").danger().confirm(confirm),
                t.button("短く確かめる", "confirmed").confirm("しますか"),
                t.button("1 で押す", "shortcut").shortcut("1").key("shortcut"),
                t.button("d を 1 秒", "held")
                    .shortcut(Shortcut::new("d").hold(Duration::from_secs(1)))
                    .key("held"),
                t.button("写す", Press::Copy("ボタンから写した文".into())).icon("copy"),
            ]),
        ],
    )
}

/// What a button shows while its action is on its way, and after it.
fn answers<'t>(t: &'t Tree, s: &Scene) -> NodeRef<'t> {
    let work = t
        .button("あとで終わる仕事（3 秒）", "work")
        .key("work")
        .when(s.state.working, NodeRef::busy);
    let row = t.row([
        t.button("失敗する", "fail").key("fail"),
        t.button("答えに 3 秒かかる", "slow").key("slow"),
        work,
    ]);
    t.section("押したあと", [row])
}

fn targets<'t>(t: &'t Tree, s: &Scene) -> NodeRef<'t> {
    let lists = |target: Target| target.param("kind", "lists");
    let mut all = vec![
        ("ページ", lists(Target::page(PAGE))),
        ("URL", Target::url("https://example.com")),
        ("ホーム", Target::gasho("home")),
        ("このプラグインの設定", Target::gasho("settings")),
        ("プラグインの画面", Target::gasho("plugins")),
    ];
    // A panel is beside a session or a page.
    match s.context.slot.as_str() {
        "page" => all.push(("ページの横のパネル", lists(Target::panel(PAGE_PANEL)))),
        "session-panel" => all.push(("セッションの横のパネル", lists(Target::panel(SESSION_PANEL)))),
        _ => {}
    }
    if let Some(of) = s.session() {
        all.push(("セッション", Target::session(&of.machine, &of.id)));
        let panel = Target::session_panel(&of.machine, &of.id, SESSION_PANEL);
        all.push(("セッションのパネル", lists(panel)));
    }
    if let Some(of) = s.worktree() {
        let view = Target::worktree_view(&of.machine, &of.path, WORKTREE_VIEW);
        all.push(("worktree の画面", lists(view)));
    }
    let buttons: Vec<_> = all.iter().map(|(label, to)| t.button(*label, to.clone())).collect();
    let mut links: Vec<_> = all.into_iter().map(|(label, to)| t.link_to(label, to)).collect();
    links.push(t.link("図つきのリンク", "https://example.com").icon("external-link"));
    links.push(t.link_to("届くリンク", "link").key("link"));
    t.section("行き先（ボタンとリンク）", [t.row(buttons), t.row(links)])
}

fn windows<'t>(t: &'t Tree) -> NodeRef<'t> {
    let entries: Vec<MenuEntry> = vec![
        MenuEntry::Heading("操作".into()),
        MenuItem::new("ふつうの項目", "menu").icon("play").into(),
        MenuItem::new("説明つき", "menu").hint("2 行目の説明").into(),
        MenuItem::new("押せない", "menu").disabled().hint("押せないわけ").into(),
        MenuItem::new("リンク", Target::url("https://example.com"))
            .icon("external-link")
            .into(),
        MenuEntry::Divider,
        MenuEntry::Heading("並べ方".into()),
        MenuItem::new("新しい順", "menu").checked(true).into(),
        MenuItem::new("古い順", "menu").checked(false).into(),
        MenuEntry::Divider,
        MenuText::new("読めなかったものがあります").tone(Tone::Warning).into(),
        MenuItem::new("消す", "menu")
            .icon("trash-2")
            .danger()
            .confirm("消しますか")
            .into(),
    ];
    let form = |key: &str| t.column([t.text("窓の中"), t.button("押す", "popover-press").key(key)]);
    t.section(
        "メニュー・小さな窓・ダイアログ",
        [t.row([
            t.menu("メニュー", entries.clone()).key("menu"),
            t.menu("", entries)
                .icon("ellipsis")
                .ghost()
                .tooltip("図だけのメニュー")
                .key("menu-icon"),
            t.menu("押せないメニュー", [MenuItem::new("項目", "menu")]).disabled(),
            t.popover("押すと閉じる窓", [form("closes")])
                .icon("info")
                .on_open("popover-open")
                .key("popover"),
            t.popover("開いたままの窓", [form("stays")])
                .stay_open()
                .tooltip("押しても閉じない")
                .key("popover-stays"),
            t.popover("押せない窓", [t.text("出ない")]).disabled(),
            t.button("ダイアログ", "dialog").key("dialog"),
            t.button("広いダイアログ", "dialog-wide").key("dialog-wide"),
        ])],
    )
}

fn dialog<'t>(t: &'t Tree, s: &Scene) -> Option<NodeRef<'t>> {
    let close = || t.button("閉じる", "dialog-close");
    Some(match s.state.dialog? {
        Open::Dialog => t
            .dialog("ダイアログ", [t.text("ボタンか、窓の外を押すと閉じます。")])
            .actions([close(), t.button("消す", "press").danger()])
            .on_close("dialog-close")
            .key("dialog-open"),
        Open::WideDialog => {
            let list = |name: &str| t.card([t.text(name).strong(), t.text("中身")]);
            t.dialog("広いダイアログ", [t.split(list("本文"), list("一覧"))])
                .wide()
                .actions([t.text("ボタンでだけ閉じます。").muted(), close()])
                .key("dialog-wide-open")
        }
    })
}
