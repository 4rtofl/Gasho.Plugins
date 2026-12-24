// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the person picks.

use gasho_plugin::tree::{Gap, NodeRef, PickerOption, SelectOption, Tab, Tone, Tree};

use super::show::PICTURE;
use crate::view::Scene;

/// What the pickers offer: a name, what it is for, its group and its colour.
const LABELS: [(&str, &str, &str, &str); 5] = [
    ("bug", "不具合", "種類", "#d73a4a"),
    ("docs", "文書", "種類", "#0075ca"),
    ("ui-ux", "見た目と操作", "種類", "#a2eeef"),
    ("急ぎ", "今日のうち", "急ぎ方", "#b60205"),
    ("いつでも", "手の空いたとき", "急ぎ方", "#c2e0c6"),
];

fn labels() -> impl Iterator<Item = PickerOption> {
    LABELS
        .into_iter()
        .map(|(name, hint, group, color)| PickerOption::new(name, name).hint(hint).group(group).color(color))
}

fn checked(option: PickerOption, on: bool) -> PickerOption {
    if on { option.checked() } else { option }
}

pub fn draw<'t>(t: &'t Tree, s: &Scene) -> NodeRef<'t> {
    t.column([pickers(t, s), selects(t), checkboxes(t), folds(t, s)])
        .gap(Gap::Large)
}

fn pickers<'t>(t: &'t Tree, s: &Scene) -> NodeRef<'t> {
    let state = s.state;
    let one = labels().map(|o| {
        let on = o.value == state.label;
        checked(o, on)
    });
    let made = state
        .new_labels
        .iter()
        .map(|l| PickerOption::new(l, l).group("足したもの"));
    let many = labels().chain(made).map(|o| {
        let on = state.labels.contains(&o.value);
        checked(o, on)
    });
    let people = [
        PickerOption::new("a", "画像つき").image(PICTURE),
        PickerOption::new("b", "図つき").icon("user"),
        PickerOption::new("c", "選べない").disabled(),
    ];
    // Options that the plugin finds by what is typed: the numbers that start with it.
    let found: Vec<_> = (1..=999)
        .map(|n| n.to_string())
        .filter(|n| n.starts_with(state.search.trim()))
        .collect();
    let more = found.len() > 20;
    let found = found
        .into_iter()
        .take(20)
        .map(|n| PickerOption::new(n.as_str(), format!("#{n}")));
    let nothing: [PickerOption; 0] = [];
    t.section(
        "探して選ぶ",
        [
            t.row([
                t.picker(format!("1 つ：{}", state.label), "picked", one)
                    .icon("tag")
                    .key("one"),
                t.picker(format!("いくつでも：{}", state.labels.len()), "labels", many)
                    .multiple()
                    .placeholder("名前を打つ")
                    .on_open("labels-open")
                    .on_create("create")
                    .key("many"),
                t.picker("人", "person", people).key("people"),
            ]),
            t.row([
                t.picker("番号を探す", "number", found)
                    .on_search("search")
                    .placeholder("番号の始めを打つ")
                    .key("search")
                    .when(more, NodeRef::more),
                t.picker("読んでいるところ", "number", nothing.clone())
                    .busy()
                    .key("busy"),
                t.picker("読めなかった", "number", nothing.clone())
                    .error("つながりませんでした")
                    .key("error"),
                t.picker("押せない", "number", nothing.clone()).disabled(),
                t.picker("", "number", labels())
                    .icon("filter")
                    .ghost()
                    .tooltip("図だけ")
                    .key("icon"),
            ]),
        ],
    )
}

fn selects<'t>(t: &'t Tree) -> NodeRef<'t> {
    let options = || {
        [
            SelectOption::new("new", "新しい順").group("時刻").hint("作った時刻"),
            SelectOption::new("old", "古い順").group("時刻"),
            SelectOption::new("name", "名前の順").group("ほか"),
            SelectOption::new("size", "大きさの順").group("ほか").disabled(),
        ]
    };
    t.section(
        "一覧から選ぶ",
        [
            t.select("sort", "並べ方", "new", options())
                .hint("一覧の順")
                .on_change("selected")
                .key("sort"),
            t.select("none", "まだ選んでいない", "", options())
                .error("選んでください")
                .on_change("selected")
                .key("none"),
            t.select("fixed", "変えられない", "old", options()).disabled(),
            t.select("failing", "選ぶと失敗する", "new", options())
                .on_change("fail")
                .key("failing"),
        ],
    )
}

fn checkboxes<'t>(t: &'t Tree) -> NodeRef<'t> {
    t.section(
        "入り切り",
        [
            t.checkbox("check", "チェック", true).on_change("switched").key("check"),
            t.checkbox("switch", "スイッチ", false)
                .switch()
                .hint("2 行目の説明")
                .on_change("switched")
                .key("switch"),
            t.checkbox("fixed", "変えられない", true)
                .disabled()
                .hint("変えられないわけ"),
            t.checkbox("failing", "変えると失敗する", false)
                .switch()
                .on_change("fail")
                .key("failing"),
        ],
    )
}

fn folds<'t>(t: &'t Tree, s: &Scene) -> NodeRef<'t> {
    // The last tab has what it shows only once it is picked, as one that is read only then.
    let late = Tab::new("late", "選ぶと読む");
    let late = match s.state.tab == "late" {
        true => late.child(t.text("選ばれてから渡した中身")),
        false => late,
    };
    let tabs = [
        Tab::new("first", "はじめ")
            .icon("message-circle")
            .child(t.text("はじめの中身")),
        Tab::new("second", "数つき")
            .badge("3")
            .child(t.field("memo", "切り替えても残る欄").key("memo")),
        late,
    ];
    t.section(
        "切り替える・開く",
        [
            t.tabs("first", tabs).on_change("tab").key("tabs"),
            t.disclosure("閉じているもの", [t.text("開いた中身")])
                .icon("info")
                .trailing([t.badge("2")])
                .on_toggle("toggled")
                .key("closed"),
            t.disclosure("人の写真つき", [t.text("書いた人の言ったこと")])
                .image(PICTURE)
                .trailing([t.badge("承認").tone(Tone::Success)])
                .key("picture"),
            t.disclosure("始めから開いているもの", [t.text("中身")])
                .open()
                .on_toggle("toggled")
                .key("open"),
        ],
    )
}
