// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The parts of revision 2 (WIT parts-2) as the builder makes them, and their JSON: the test reads parts-2.wit, and walks
// the JSON of a tree with every part by it. Each field has to be there under its name, of its type, and each has to have
// been given another value than an empty one somewhere: the builder can write all there is.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use gasho_plugin::testing::FakeHost;
use gasho_plugin::tree::*;
use serde_json::{Value, json};

const PARTS_2: &str = include_str!("../../wit/parts-2.wit");
const TYPES: &str = include_str!("../../wit/types.wit");

// ---- reading WIT ----

#[derive(Debug)]
enum Def {
    Record(Vec<(String, String)>),
    /// The cases, with the type of each: that of an enum has none.
    Variant(Vec<(String, Option<String>)>),
    Enum(Vec<String>),
    Alias(String),
}

/// The records, variants, enums and type aliases of a WIT file, by their name.
fn definitions(wit: &str) -> BTreeMap<String, Def> {
    let code: String = wit
        .lines()
        .map(|l| l.split("//").next().unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    let mut out = BTreeMap::new();
    for (i, _) in code.match_indices('\n') {
        let line = code[i + 1..].trim_start();
        let mut words = line.split_whitespace();
        let (Some(kind), Some(name)) = (words.next(), words.next()) else {
            continue;
        };
        if kind == "type" {
            let of = line.split('=').nth(1).unwrap().split(';').next().unwrap();
            out.insert(name.to_owned(), Def::Alias(of.trim().to_owned()));
        }
        if !["record", "variant", "enum"].contains(&kind) {
            continue;
        }
        let body = line.split_once('{').unwrap().1.split_once('}').unwrap().0;
        let items = split_top(body);
        let def = match kind {
            "record" => Def::Record(
                items
                    .iter()
                    .map(|f| f.split_once(':').unwrap())
                    .map(|(n, t)| (n.trim().to_owned(), t.trim().to_owned()))
                    .collect(),
            ),
            "variant" => Def::Variant(
                items
                    .iter()
                    .map(|c| match c.split_once('(') {
                        Some((n, t)) => (n.trim().to_owned(), Some(t.trim_end_matches(')').to_owned())),
                        None => (c.clone(), None),
                    })
                    .collect(),
            ),
            _ => Def::Enum(items),
        };
        out.insert(name.to_owned(), def);
    }
    out
}

/// The items between the commas that are in no `<…>` and no `(…)`.
fn split_top(text: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut depth = 0;
    for c in text.chars() {
        match c {
            '<' | '(' => depth += 1,
            '>' | ')' => depth -= 1,
            ',' if depth == 0 => {
                out.push(String::new());
                continue;
            }
            _ => {}
        }
        out.last_mut().unwrap().push(c);
    }
    out.iter()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect()
}

fn camel(name: &str) -> String {
    let mut words = name.split('-');
    let first = words.next().unwrap().to_owned();
    words.fold(first, |out, w| out + &w[..1].to_uppercase() + &w[1..])
}

struct Walk {
    defs: BTreeMap<String, Def>,
    /// "record.field", "variant/case" and "enum/case" that had a value that is not empty.
    seen: BTreeSet<String>,
}

impl Walk {
    fn new() -> Self {
        let mut defs = definitions(TYPES);
        defs.extend(definitions(PARTS_2));
        Self {
            defs,
            seen: BTreeSet::new(),
        }
    }

    /// Checks `v` against the WIT type `ty`: whether it is a value that is not empty.
    fn value(&mut self, ty: &str, v: &Value, at: &str) -> bool {
        if let Some((outer, inner)) = ty.strip_suffix('>').and_then(|t| t.split_once('<')) {
            return match outer {
                "option" => {
                    self.value(inner, v, at);
                    true
                }
                "list" => {
                    let list = v.as_array().unwrap_or_else(|| panic!("{at} is no list: {v}"));
                    for (i, x) in list.iter().enumerate() {
                        self.value(inner, x, &format!("{at}[{i}]"));
                    }
                    !list.is_empty()
                }
                "tuple" => {
                    let types = split_top(inner);
                    let list = v.as_array().unwrap_or_else(|| panic!("{at} is no tuple: {v}"));
                    assert_eq!(list.len(), types.len(), "{at}: {v}");
                    for (t, x) in types.iter().zip(list) {
                        self.value(t, x, at);
                    }
                    true
                }
                _ => panic!("{ty}"),
            };
        }
        match ty {
            "string" => {
                return !v
                    .as_str()
                    .unwrap_or_else(|| panic!("{at} is no string: {v}"))
                    .is_empty();
            }
            "bool" => return v.as_bool().unwrap_or_else(|| panic!("{at} is no bool: {v}")),
            "u32" | "u64" => return v.as_u64().unwrap_or_else(|| panic!("{at} is no {ty}: {v}")) > 0,
            "f32" | "f64" => return v.as_f64().unwrap_or_else(|| panic!("{at} is no {ty}: {v}")) > 0.0,
            _ => {}
        }
        let def = self
            .defs
            .remove(ty)
            .unwrap_or_else(|| panic!("{ty} is not in the WIT read"));
        match &def {
            Def::Alias(of) => {
                let any = self.value(of, v, at);
                self.defs.insert(ty.to_owned(), def);
                return any;
            }
            Def::Enum(cases) => {
                let case = v.as_str().unwrap_or_else(|| panic!("{at} is no {ty}: {v}"));
                assert!(cases.iter().any(|c| c == case), "{at}: {ty} has no {case}");
                self.seen.insert(format!("{ty}/{case}"));
            }
            Def::Variant(cases) => {
                let tag = v["tag"].as_str().unwrap_or_else(|| panic!("{at} is no {ty}: {v}"));
                let (_, of) = cases
                    .iter()
                    .find(|(c, _)| c == tag)
                    .unwrap_or_else(|| panic!("{ty} has no {tag}"));
                let keys = v.as_object().unwrap().len();
                assert_eq!(keys, 1 + usize::from(of.is_some()), "{at}: {v}");
                self.seen.insert(format!("{ty}/{tag}"));
                if let Some(of) = of {
                    self.value(of, &v["val"], &format!("{at}.{tag}"));
                }
            }
            Def::Record(fields) => {
                let o = v.as_object().unwrap_or_else(|| panic!("{at} is no {ty}: {v}"));
                let mut found = 0;
                for (name, of) in fields {
                    let key = camel(name);
                    let Some(x) = o.get(&key) else {
                        // An option that is none is left out, and so are hints when there are none.
                        assert!(of.starts_with("option<") || key == "hints", "{at} has no {key}: {v}");
                        continue;
                    };
                    found += 1;
                    if self.value(of, x, &format!("{at}.{key}")) {
                        self.seen.insert(format!("{ty}.{name}"));
                    }
                }
                assert_eq!(found, o.len(), "{at} has more than {ty} has: {v}");
            }
        }
        self.defs.insert(ty.to_owned(), def);
        true
    }

    /// What the types reached from `ty` have, and no value that is not empty was seen of.
    fn missing(&self, ty: &str) -> BTreeSet<String> {
        let mut all = BTreeSet::new();
        let mut reached = BTreeSet::new();
        let mut left = vec![ty.to_owned()];
        while let Some(ty) = left.pop() {
            for name in ty.split(['<', '>', ',', ' ']) {
                let Some(def) = self.defs.get(name) else { continue };
                if !reached.insert(name.to_owned()) {
                    continue;
                }
                match def {
                    Def::Alias(of) => left.push(of.clone()),
                    Def::Enum(cases) => all.extend(cases.iter().map(|c| format!("{name}/{c}"))),
                    Def::Variant(cases) => {
                        all.extend(cases.iter().map(|(c, _)| format!("{name}/{c}")));
                        left.extend(cases.iter().filter_map(|(_, t)| t.clone()));
                    }
                    Def::Record(fields) => {
                        all.extend(fields.iter().map(|(f, _)| format!("{name}.{f}")));
                        left.extend(fields.iter().map(|(_, t)| t.clone()));
                    }
                }
            }
        }
        all.difference(&self.seen).cloned().collect()
    }
}

// ---- every part, with all it has ----

const MACHINE: &str = "machine-1";

fn everything(t: &Tree) -> NodeRef<'_> {
    let icon = |name: &str| Icon::new(name).tone(Tone::Merged).label("マージ済み");
    let mut all: Vec<NodeId> = Vec::new();
    let mut add = |n: NodeRef<'_>| all.push(n.into());

    // What lays out the others.
    for (gap, align) in [
        (Gap::None, Align::Start),
        (Gap::Small, Align::Center),
        (Gap::Medium, Align::End),
        (Gap::Large, Align::Stretch),
    ] {
        add(t.row([t.text("a")]).gap(gap).align(align).spread());
    }
    for narrow in [
        SplitNarrow::SideAbove,
        SplitNarrow::SideBelow,
        SplitNarrow::MainOnly,
        SplitNarrow::SideOnly,
    ] {
        let split = t.split(t.text("本文"), t.text("一覧"));
        add(split.side_first().side_width(280).main_width(420).narrow(narrow));
    }
    add(t.scroll(t.text("log"), Some(400)).follow_end());
    add(t
        .section("見出し", [t.text("中")])
        .icon(icon("git-merge"))
        .trailing([t.badge("3")]));
    let menu = t.menu("その他", [MenuItem::new("開く", "open")]);
    add(t
        .card([t.text("カード")])
        .tone(Tone::Accent)
        .press("open")
        .selected()
        .tooltip("全文"));
    add(t.card([t.text("メニューつき")]).menu(menu));
    add(t.divider());

    // What shows something.
    for text in [
        t.text("本文").tone(Tone::Success).max_lines(2).selectable(),
        t.text("薄い").muted(),
        t.text("太い").strong(),
        t.text("小さい").small(),
        t.text("見出し").heading(),
        t.text("main").mono(),
    ] {
        add(text);
    }
    add(t
        .markdown("- [ ] する ![図](https://example.com/a.png) [#17](https://github.com/o/r/issues/17)")
        .swap_image("https://example.com/a.png", "gasho-asset:machine-1/abc")
        .link_press(
            "https://github.com/o/r/issues/17",
            Target::page("issue").param("number", "17"),
        )
        .on_task("task"));
    add(t
        .code("error: x")
        .language("rust")
        .max_lines(20)
        .from_end()
        .line_tone(3, Tone::Danger));
    add(t.diff("--- a\n+++ b\n"));
    add(t
        .image("https://example.com/a.png", "図")
        .max_width(320)
        .round()
        .press("zoom"));
    add(t
        .badge("bug")
        .tone(Tone::Warning)
        .icon("tag")
        .image("https://example.com/p.png")
        .color("#d73a4a")
        .tooltip("不具合")
        .press("filter")
        .on_remove("remove"));
    add(t.icon(icon("git-merge")));
    for format in [
        TimeFormat::Relative,
        TimeFormat::Date,
        TimeFormat::DateTime,
        TimeFormat::TimeOfDay,
        TimeFormat::Remaining,
        TimeFormat::Elapsed,
    ] {
        add(t.time(1_700_000_000_000, format));
    }
    add(t.progress("読み込み中").value(0.5).tone(Tone::Neutral));
    add(t.spinner());
    add(t
        .empty("ありません")
        .body("足すと出ます")
        .icon("info")
        .actions([t.button("足す", "add")]));
    add(t
        .callout(Tone::Danger, "本文", [t.button("やり直す", "retry")])
        .icon("circle-alert")
        .title("失敗しました")
        .children([t.text("詳しく")]));

    // What the person does something with.
    let confirm = Confirmation::new("消しますか").detail("元に戻せません").button("消す");
    add(t
        .button("消す", "remove")
        .icon("trash-2")
        .tooltip("消します")
        .badge("2")
        .pressed(true)
        .busy()
        .disabled()
        .danger()
        .confirm(confirm.clone())
        .shortcut(Shortcut::new("d").hold(Duration::from_millis(600))));
    add(t
        .button("コピー", Press::Copy("文".into()))
        .primary()
        .confirm("しますか"));
    let param = |t: Target| t.param("number", "17");
    for target in [
        param(Target::page("issue")),
        param(Target::panel("issue")),
        param(Target::session_panel(MACHINE, "s1", "issue")),
        param(Target::worktree_view(MACHINE, "/r", "issue")),
        Target::session(MACHINE, "s1"),
        Target::url("https://example.com"),
        Target::gasho("settings"),
    ] {
        add(t.button("行く", target).ghost());
    }
    add(t.link("GitHub", "https://github.com").icon("external-link"));
    add(t.link_to("Issue", Target::page("issue")));
    add(t
        .menu(
            "操作",
            [
                MenuItem::new("消す", "remove")
                    .icon("trash-2")
                    .hint("元に戻せません")
                    .checked(true)
                    .danger()
                    .disabled()
                    .confirm(confirm.clone())
                    .into(),
                MenuEntry::Heading("並べ方".into()),
                MenuText::new("読めませんでした").tone(Tone::Danger).into(),
                MenuEntry::Divider,
            ],
        )
        .icon("ellipsis")
        .secondary()
        .tooltip("操作")
        .disabled());
    add(t
        .picker(
            "ラベル",
            "labels",
            [PickerOption::new("bug", "bug")
                .hint("不具合")
                .group("種類")
                .icon("tag")
                .image("https://example.com/p.png")
                .color("#d73a4a")
                .checked()
                .disabled()],
        )
        .icon("tag")
        .primary()
        .tooltip("ラベルを選ぶ")
        .disabled()
        .placeholder("探す")
        .multiple()
        .on_search("search")
        .on_open("open-labels")
        .on_create("create")
        .busy()
        .more()
        .error("読めませんでした"));
    add(t
        .popover("詳しく", [t.text("中")])
        .icon("info")
        .ghost()
        .tooltip("詳しく")
        .disabled()
        .on_open("open")
        .stay_open());
    add(t
        .tabs(
            "a",
            [
                Tab::new("a", "会話")
                    .icon(icon("message-circle"))
                    .badge("3")
                    .child(t.text("中")),
                Tab::new("b", "コミット"),
            ],
        )
        .on_change("tab"));
    add(t
        .disclosure("詳しく", [t.text("中")])
        .icon("info")
        .image("https://example.com/a.png")
        .trailing([t.badge("1")])
        .open()
        .on_toggle("toggle"));
    add(t
        .dialog("ラベル", [t.text("中")])
        .wide()
        .actions([t.button("閉じる", "close")])
        .on_close("close"));
    for submit_on in [SubmitOn::Button, SubmitOn::Enter, SubmitOn::ModEnter] {
        let fields = [
            (FieldKind::Text, "title"),
            (FieldKind::Multiline, "body"),
            (FieldKind::Number, "count"),
            (FieldKind::Search, "query"),
            (FieldKind::Date, "until"),
        ]
        .map(|(kind, name)| {
            t.field(name, "題")
                .kind(kind)
                .value("1")
                .placeholder("例")
                .hint("短く")
                .error("長すぎます")
                .max_length(80)
                .min(1.0)
                .max(9.5)
                .disabled()
                .autofocus()
                .keep_draft()
                .on_change("change")
                .on_edit("edit")
                .key(format!("{name} {submit_on:?}"))
        });
        let submit = Submit::new("送る", "send")
            .style(ButtonStyle::Primary)
            .icon("send")
            .disabled()
            .confirm(confirm.clone());
        add(t
            .form(fields, [submit])
            .trailing([t.button("やめる", "cancel")])
            .submit_on(submit_on)
            .disabled()
            .busy()
            .reset());
    }
    add(t
        .select(
            "sort",
            "並べ方",
            "new",
            [SelectOption::new("new", "新しい順")
                .hint("作った時刻")
                .group("時刻")
                .disabled()],
        )
        .hint("一覧の順")
        .error("選んでください")
        .disabled()
        .on_change("sort"));
    add(t
        .checkbox("closed", "閉じたものも", true)
        .switch()
        .hint("遅くなります")
        .disabled()
        .on_change("closed"));

    // Lists.
    add(t.rows([t
        .item("題")
        .icon(icon("git-merge"))
        .wrap()
        .subtitle("#17")
        .meta([t.badge("bug")])
        .trailing([t.time(1, TimeFormat::Relative)])
        .children([t.text("log")])
        .press("open")
        .selected()
        .tooltip("全文")]));
    add(t.item("メニューつき").menu(t.popover("詳しく", [t.text("中")])));
    add(t.table(
        [Column::new("名前"), Column::new("数").numeric()],
        [[t.text("a"), t.text("1")]],
    ));
    add(t
        .board([BoardColumn::new("todo", "これから", [t.card([t.text("a")]).key("a")])
            .icon(icon("circle"))
            .hint("まだのもの")
            .count(12)
            .width(320)
            .trailing([t.button("足す", "add")])])
        .on_move("move"));

    // Gasho's own.
    add(t.terminal(MACHINE, "s1").on_exit("exit"));
    add(t.transcript(MACHINE, "s1"));
    add(t
        .message_input(MACHINE, "s1")
        .placeholder("聞く")
        .pickers()
        .autofocus()
        .on_sent("sent"));
    add(t
        .group(
            "g",
            "組",
            [t.session_item(MACHINE, "s1"), t.worktree_item(MACHINE, "/r")],
        )
        .subtitle("mac")
        .tooltip("mac · /r")
        .icon(icon("folder"))
        .collapsed()
        .launch(MACHINE, "/r")
        .on_drop("drop"));
    add(t
        .worktree_tab("issue", "#17")
        .param("number", "17")
        .icon(icon("circle-dot"))
        .badge("2")
        .tooltip("題")
        .key("tab")
        .look("a-name", "a-value"));

    t.fill();
    t.header("プラグイン")
        .subtitle("o/r")
        .icon(icon("git-merge"))
        .back(Target::page("list"))
        .actions([t.button("読み直す", "refresh")]);
    t.column(all)
}

#[test]
fn the_builder_writes_every_part_and_all_that_each_has() {
    let host = FakeHost::new();
    let t = Tree::new();
    let tree = t.finish(everything(&t));
    let mut walk = Walk::new();
    walk.value("tree", &to_json(&tree), "tree");
    let missing = walk.missing("tree");
    assert!(missing.is_empty(), "nothing gives these of parts-2.wit: {missing:#?}");
    drop(host);
}

#[test]
fn a_group_has_a_dimmer_text_a_tooltip_and_the_worktree_its_heading_starts_a_session_in_only_when_told() {
    let group = |told: bool| {
        let t = Tree::new();
        let group = t.group("g", "Gasho", Vec::<NodeId>::new());
        let group = if told {
            group
                .subtitle("…/work · mac")
                .tooltip("mac · /work/Gasho")
                .launch("m1", "/work/Gasho")
        } else {
            group
        };
        to_json(&t.finish(group))["nodes"][0]["part"]["val"].clone()
    };
    assert_eq!(
        group(false),
        json!({ "id": "g", "title": "Gasho", "collapsed": false, "children": [] })
    );
    assert_eq!(
        group(true),
        json!({
            "id": "g",
            "title": "Gasho",
            "subtitle": "…/work · mac",
            "tooltip": "mac · /work/Gasho",
            "collapsed": false,
            "children": [],
            "launch": { "machine": "m1", "path": "/work/Gasho" },
        })
    );
}

#[test]
fn every_event_has_its_json() {
    let texts = EventValue::Texts(vec!["bug".into()]);
    let mut walk = Walk::new();
    for value in [
        EventValue::None,
        EventValue::Text("a".into()),
        EventValue::Flag(true),
        texts,
        EventValue::Task(TaskChange {
            index: 1,
            checked: true,
        }),
        EventValue::Form(vec![
            ("a".into(), FieldValue::Text("b".into())),
            ("c".into(), FieldValue::Flag(true)),
        ]),
        EventValue::Move(CardMove {
            card: "a".into(),
            from_column: "b".into(),
            to_column: "c".into(),
            index: 1,
        }),
        EventValue::Drop(Dropped::Session(SessionRef {
            machine: MACHINE.into(),
            session_id: "s1".into(),
        })),
        EventValue::Drop(Dropped::Worktree(WorktreeRef {
            machine: MACHINE.into(),
            path: "/r".into(),
        })),
    ] {
        let event = UiEvent {
            action: "a".into(),
            key: Some("k".into()),
            value,
        };
        walk.value("ui-event", &event_to_json(&event), "event");
    }
    let missing = walk.missing("ui-event");
    assert!(missing.is_empty(), "nothing gives these of parts-2.wit: {missing:#?}");
}

// ---- the head, the height, and nothing ----

#[test]
fn a_header_holds_its_buttons_and_the_root_stays_the_last() {
    let t = Tree::new();
    let root = t.text("中");
    // Made after the root, as a view that says its head at the end does.
    t.header("題").actions([t.button("読み直す", "refresh"), t.badge("3")]);
    let tree = to_json(&t.finish(root));
    assert_eq!(tree["header"], json!({ "title": "題", "actions": [0, 1] }));
    assert_eq!(tree["fill"], json!(false));
    let tags: Vec<_> = tree["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| &n["part"]["tag"])
        .collect();
    assert_eq!(tags, ["button", "badge", "text"]);
}

#[test]
fn a_view_can_show_nothing_and_a_page_its_head() {
    let t = Tree::new();
    t.text("使わない");
    let tree = t.finish(t.nothing());
    assert_eq!(to_json(&tree), json!({ "nodes": [], "fill": false }));
    t.header("題");
    let tree = t.finish(t.nothing());
    assert_eq!(
        to_json(&tree),
        json!({ "nodes": [], "header": { "title": "題", "actions": [] }, "fill": false })
    );
    assert!(nothing().nodes.is_empty());
    // The builder is empty again: the head was of the tree before.
    assert!(t.finish(t.text("a")).header.is_none());
}

#[test]
fn a_head_with_buttons_can_have_nothing_below_it() {
    let _host = FakeHost::new();
    let t = Tree::new();
    t.text("使わない");
    let menu = t.section("章", [t.text("中")]);
    t.header("題")
        .actions([t.button("読み直す", "refresh"), t.badge("3"), menu]);
    let tree = to_json(&t.finish(t.nothing()));
    // The last node is one of the head's: gasho-daemon and the apps take it for a head alone.
    assert_eq!(tree["header"]["actions"], json!([2, 3, 1]));
    let tags: Vec<_> = tree["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| &n["part"]["tag"])
        .collect();
    assert_eq!(tags, ["text", "section", "button", "badge"]);
}

/// `depth` nodes one in the other.
fn nested(t: &Tree, depth: usize) -> NodeRef<'_> {
    (1..depth).fold(t.text("底"), |n, _| t.column([n]))
}

#[test]
fn a_tree_is_64_deep_at_most() {
    let _host = FakeHost::new();
    let t = Tree::new();
    assert_eq!(t.finish(nested(&t, 64)).nodes.len(), 64);
    // What is beside does not count, and the head's buttons are no deeper for it.
    let two = [nested(&t, 63), nested(&t, 63)];
    t.header("題").actions([nested(&t, 64)]);
    t.finish(t.column(two));
}

#[test]
#[should_panic(expected = "the tree is 65 deep: at most 64")]
fn a_deeper_tree_fails_the_test() {
    let _host = FakeHost::new();
    let t = Tree::new();
    t.finish(nested(&t, 65));
}

#[test]
#[should_panic(expected = "the tree has 10001 nodes: at most 10000")]
fn a_tree_of_too_many_nodes_fails_the_test() {
    let _host = FakeHost::new();
    let t = Tree::new();
    let many: Vec<_> = (0..10_000).map(|i| t.text(i.to_string())).collect();
    t.finish(t.column(many));
}

#[test]
#[should_panic(expected = "is held twice")]
fn a_button_of_the_head_is_in_no_other_place() {
    let t = Tree::new();
    let button = t.button("読み直す", "refresh");
    t.header("題").actions([button]);
    t.finish(t.column([button]));
}

#[test]
fn what_depends_on_something_is_written_in_one_go() {
    let t = Tree::new();
    let row = t
        .item("題")
        .when(true, |r| r.selected())
        .when(false, |r| r.wrap())
        .when_some(Some("#17"), |r, n| r.subtitle(n))
        .when_some(None::<&str>, |r, n| r.tooltip(n));
    let tree = to_json(&t.finish(row));
    let row = &tree["nodes"][0]["part"]["val"];
    assert_eq!((&row["selected"], &row["wrap"]), (&json!(true), &json!(false)));
    assert_eq!((&row["subtitle"], row.get("tooltip")), (&json!("#17"), None));
}

// ---- what a test sees that an app would not draw ----

/// The names in the list of `record icon`, with the marks and the other names it tells of.
fn icons_of_wit() -> BTreeSet<String> {
    let doc: Vec<&str> = PARTS_2
        .split("  /// One of Gasho's icons, by its name:")
        .nth(1)
        .unwrap()
        .split("  record icon {")
        .next()
        .unwrap()
        .lines()
        .map(|l| l.trim().trim_start_matches("///").trim())
        .collect();
    let empty = doc.iter().position(|l| l.is_empty()).unwrap();
    let quoted = doc[..empty].join(" ");
    let quoted = quoted.split('"').skip(1).step_by(2).map(str::to_owned);
    doc[empty..]
        .iter()
        .flat_map(|l| l.split_whitespace())
        .map(str::to_owned)
        .chain(quoted)
        .collect()
}

#[test]
fn the_icons_of_the_sdk_are_those_of_the_wit() {
    let ours: BTreeSet<String> = ICONS
        .iter()
        .chain(AGENT_MARKS)
        .chain(ICON_ALIASES)
        .map(|n| (*n).to_owned())
        .collect();
    assert_eq!(ours, icons_of_wit());
    assert!(ICONS.len() > 100);
}

#[test]
#[should_panic(expected = "no app is sure to draw the icon \"rocket\"")]
fn an_icon_that_is_not_in_the_list_fails_the_test() {
    let _host = FakeHost::new();
    let t = Tree::new();
    t.finish(t.menu("操作", [MenuItem::new("飛ばす", "go").icon("rocket")]));
}

#[test]
#[should_panic(expected = "no app is sure to draw the icon \"rocket\"")]
fn an_icon_of_the_head_is_checked_too() {
    let _host = FakeHost::new();
    let t = Tree::new();
    t.header("題").icon("rocket");
    t.finish(t.nothing());
}

#[test]
#[should_panic(expected = "the menu of a row is a button, not a menu or a popover")]
fn the_menu_of_a_row_is_a_menu_or_a_popover() {
    let _host = FakeHost::new();
    let t = Tree::new();
    t.finish(t.item("題").menu(t.button("開く", "open")));
}

#[test]
#[should_panic(expected = "the menu of a card is a text, not a menu or a popover")]
fn the_menu_of_a_card_is_a_menu_or_a_popover() {
    let _host = FakeHost::new();
    let t = Tree::new();
    t.finish(t.card([t.text("題")]).menu(t.text("開く")));
}

#[test]
#[should_panic(expected = "the field \"body\" keeps its draft by its key, and has none")]
fn a_draft_without_a_key_fails_the_test() {
    let _host = FakeHost::new();
    let t = Tree::new();
    t.finish(t.form([t.field("body", "本文").keep_draft()], [Submit::new("送る", "send")]));
}

#[test]
#[should_panic(expected = "a card of the column \"todo\" has no key")]
fn a_card_of_a_board_without_a_key_fails_the_test() {
    let _host = FakeHost::new();
    let t = Tree::new();
    let cards = [t.card([t.text("a")]).key("a"), t.card([t.text("b")])];
    t.finish(t.board([BoardColumn::new("todo", "これから", cards)]));
}

#[test]
fn a_row_aligns_the_middles_of_its_children_and_a_column_their_starts_until_it_is_told() {
    let align = |draw: fn(&Tree) -> NodeRef<'_>| {
        let t = Tree::new();
        let root = draw(&t);
        to_json(&t.finish(root))["nodes"].as_array().unwrap().last().unwrap()["part"]["val"]["align"].clone()
    };
    assert_eq!(align(|t| t.row([t.text("a")])), "center");
    assert_eq!(align(|t| t.column([t.text("a")])), "start");
    assert_eq!(align(|t| t.row([t.text("a")]).align(Align::Start)), "start");
}

#[test]
#[should_panic(expected = "a board has a width of 0 pixels")]
fn a_column_without_a_width_fails_the_test() {
    let _host = FakeHost::new();
    let t = Tree::new();
    let cards = [t.card([t.text("a")]).key("a")];
    t.finish(t.board([BoardColumn::new("todo", "これから", cards).width(0)]));
}

#[test]
#[should_panic(expected = "two of what a stack holds have the key \"17\"")]
fn two_siblings_of_the_same_key_fail_the_test() {
    let _host = FakeHost::new();
    let t = Tree::new();
    t.finish(t.column([t.field("a", "題").key("17"), t.field("b", "題").key("17")]));
}

#[test]
#[should_panic(expected = "two of what the head holds have the key \"open\"")]
fn two_actions_of_the_head_of_the_same_key_fail_the_test() {
    let _host = FakeHost::new();
    let t = Tree::new();
    let open = || t.button("開く", "open").key("open");
    t.header("題").actions([open(), open()]);
    t.finish(t.nothing());
}

#[test]
#[should_panic(expected = "two fields that keep their drafts have the key \"17\"")]
fn two_drafts_of_the_same_key_fail_the_test_wherever_they_are() {
    let _host = FakeHost::new();
    let t = Tree::new();
    let part = |title: &str| t.section(title, [t.field("a", "題").key("17").keep_draft()]).key(title);
    t.finish(t.column([part("a"), part("b")]));
}

#[test]
fn the_same_key_in_two_parts_is_right() {
    let _host = FakeHost::new();
    let t = Tree::new();
    let part = |title: &str| t.section(title, [t.field("a", "題").key("17")]).key(title);
    assert_eq!(t.finish(t.column([part("a"), part("b")])).nodes.len(), 5);
}
