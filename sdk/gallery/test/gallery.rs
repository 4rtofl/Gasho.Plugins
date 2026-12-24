// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The gallery shows every part there is, sends every kind of value, asks all there is of a screen, and stays within what
// a tree may be. What there is, is read from wit/, so that a part added there fails here until the gallery has it.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use gasho_plugin::testing::{FakeHost, FakeView, block_on};
use gasho_plugin::tree::*;
use gasho_plugin::view::{GithubRepo, ScreenAction, Session, ViewContext, Worktree};
use gasho_plugin_gallery::contributions::{self, contribution, contribution_event};
use gasho_plugin_gallery::kinds::KINDS;
use gasho_plugin_gallery::known::Known;
use gasho_plugin_gallery::view::Gallery;
use serde_json::{Value, json};

const PARTS_2: &str = include_str!("../../../wit/parts-2.wit");
const UI: &str = include_str!("../../../wit/ui.wit");
const MANIFEST: &str = include_str!("../gasho-plugin.json");

// ---- what there is ----

/// The lines of the block of `wit` that starts with `head`, without comments.
fn block<'a>(wit: &'a str, head: &str) -> Vec<&'a str> {
    let (_, body) = wit.split_once(&format!("{head} {{\n")).expect("the block is there");
    let indent = "  ";
    body.lines()
        .take_while(|l| *l != format!("{indent}}}"))
        .map(|l| l.split("//").next().unwrap().trim())
        .filter(|l| !l.is_empty())
        .collect()
}

/// The names of the cases of a variant of parts-2.
fn cases(variant: &str) -> BTreeSet<String> {
    block(PARTS_2, &format!("  variant {variant}"))
        .into_iter()
        .map(|l| l.split(['(', ',']).next().unwrap().to_owned())
        .collect()
}

/// The functions of ui-types.screen, as the names of the cases of [`ScreenAction`].
fn asked_of_a_screen() -> BTreeSet<String> {
    block(UI, "  resource screen")
        .into_iter()
        .filter_map(|l| l.split_once(": func").map(|(name, _)| name))
        .map(|name| name.split('-').map(|w| w[..1].to_uppercase() + &w[1..]).collect())
        .collect()
}

// ---- the gallery on a fake host ----

fn session(id: &str) -> Session {
    Session {
        id: id.into(),
        machine: "machine-1".into(),
        agent: "claude".into(),
        cwd: "/r/a".into(),
        title: Some(format!("題 {id}")),
        status: "idle".into(),
        github: Some(GithubRepo {
            owner: "o".into(),
            name: "r".into(),
        }),
        ..Session::default()
    }
}

fn worktree(path: &str) -> Worktree {
    Worktree {
        machine: "machine-1".into(),
        path: path.into(),
        branch: Some("main".into()),
        ..Worktree::default()
    }
}

fn host() -> FakeHost {
    let host = FakeHost::new();
    host.now(1_766_534_400_000)
        .sessions(&[session("s1"), session("s2")])
        .worktrees(&[worktree("/r/a"), worktree("/r/b")]);
    host
}

/// What a view of the place `slot` shows for, with the screen `kind` of the gallery.
fn at(slot: &str, id: &str, kind: &str) -> ViewContext {
    ViewContext {
        slot: slot.into(),
        id: id.into(),
        params: vec![("kind".into(), kind.into())],
        session: (slot == "session-panel").then(|| session("s1")),
        worktree: (slot == "worktree-view").then(|| worktree("/r/a")),
        ..ViewContext::default()
    }
}

const VIEWS: [(&str, &str); 7] = [
    ("page", "gallery"),
    ("page", "gallery-full"),
    ("page-panel", "gallery-side"),
    ("home-tile", "gallery-tile"),
    ("home-tile", "gallery-stat"),
    ("session-panel", "gallery-session"),
    ("worktree-view", "gallery-worktree"),
];
const PLACES: [&str; 4] = [
    "session-header",
    "worktree-tabs",
    "session-categories",
    "worktree-groupings",
];

fn page(host: &FakeHost, kind: &str) -> FakeView<Gallery> {
    host.view(at("page", "gallery", kind))
}

fn added_to(place: &str) -> WitTree {
    contribution(place, &Known::now(), Some(session("s1")), Some(worktree("/r/a")))
}

/// Every tree the gallery shows, by where it is.
fn trees(host: &FakeHost) -> Vec<(String, WitTree)> {
    let mut out = Vec::new();
    for (slot, id) in VIEWS {
        for kind in KINDS {
            let view: FakeView<Gallery> = host.view(at(slot, id, kind.id));
            out.push((format!("{slot} {id} {}", kind.id), view.render()));
        }
    }
    for open in ["dialog", "dialog-wide"] {
        let view = page(host, "press");
        view.handle(action(open)).unwrap();
        out.push((open.into(), view.render()));
    }
    out.extend(PLACES.map(|p| (p.to_owned(), added_to(p))));
    out
}

fn event(name: &str, key: Option<&str>, value: EventValue) -> UiEvent {
    UiEvent {
        action: name.into(),
        key: key.map(Into::into),
        value,
    }
}

/// Every object in `v` that has all of `keys`.
fn objects<'a>(v: &'a Value, found: &mut Vec<&'a serde_json::Map<String, Value>>) {
    match v {
        Value::Object(o) => {
            found.push(o);
            o.values().for_each(|v| objects(v, found));
        }
        Value::Array(a) => a.iter().for_each(|v| objects(v, found)),
        _ => {}
    }
}

/// The actions that a tree sends to handle.
fn actions(tree: &WitTree) -> BTreeSet<String> {
    let tree = to_json(tree);
    let mut found = Vec::new();
    objects(&tree, &mut found);
    let mut out = BTreeSet::new();
    for o in found {
        for (name, v) in o {
            let sent = name.starts_with("on") || name == "action" || (name == "val" && o["tag"] == "action");
            out.extend(v.as_str().filter(|_| sent).map(str::to_owned));
        }
    }
    out
}

// ---- the conditions ----

#[test]
fn every_part_of_the_wit_is_shown() {
    let host = host();
    let shown: BTreeSet<String> = trees(&host)
        .iter()
        .flat_map(|(_, tree)| &tree.nodes)
        .map(|n| tag(&n.part).to_owned())
        .collect();
    let all = cases("part");
    assert!(all.len() > 30, "{all:?}");
    assert_eq!(all.difference(&shown).collect::<Vec<_>>(), Vec::<&String>::new());
}

#[test]
fn a_column_with_its_own_count_and_width_a_split_with_a_least_width_and_a_disclosure_with_a_picture_are_shown() {
    let host = host();
    let trees = trees(&host);
    let has = |of: &str, key: &str| {
        trees.iter().any(|(_, tree)| {
            let nodes = to_json(tree);
            let mut found = Vec::new();
            objects(&nodes, &mut found);
            found.iter().any(|o| o.contains_key(of) && o.contains_key(key))
        })
    };
    for (of, key) in [
        ("cards", "count"),
        ("cards", "width"),
        ("narrow", "mainWidth"),
        ("summary", "image"),
    ] {
        assert!(has(of, key), "no {key} beside {of}");
    }
}

#[test]
fn every_kind_of_value_is_taken_and_what_came_is_shown() {
    let host = host();
    let field = |name: &str, v| (name.to_owned(), v);
    let form = vec![
        field("title", FieldValue::Text("題です".into())),
        field("closed", FieldValue::Flag(true)),
    ];
    let moved = CardMove {
        card: "card-1".into(),
        from_column: "todo".into(),
        to_column: "done".into(),
        index: 0,
    };
    let sent = [
        ("press", event("press", Some("press"), EventValue::None)),
        ("choose", event("picked", None, EventValue::Text("bug".into()))),
        ("choose", event("switched", None, EventValue::Flag(true))),
        (
            "choose",
            event("labels", None, EventValue::Texts(vec!["bug".into(), "docs".into()])),
        ),
        (
            "show",
            event(
                "task",
                None,
                EventValue::Task(TaskChange {
                    index: 1,
                    checked: true,
                }),
            ),
        ),
        ("type", event("send", None, EventValue::Form(form))),
        ("lists", event("move", Some("board"), EventValue::Move(moved))),
    ];
    let mut kinds: BTreeSet<String> = BTreeSet::new();
    for (kind, event) in sent {
        let view = page(&host, kind);
        // The screen has a part that sends it.
        assert!(
            actions(&view.render()).contains(&event.action),
            "{kind}: {}",
            event.action
        );
        view.handle(event.clone()).unwrap();
        assert_eq!(host.invalidated().last().unwrap(), view.instance());
        kinds.insert(event_to_json(&event)["value"]["tag"].as_str().unwrap().to_owned());
        assert_shown(&view.render(), &event);
    }

    // One dropped in a list of Gasho's own shows there, and in the views.
    let gasho = page(&host, "gasho");
    let dropped = event(
        "drop",
        Some("later"),
        EventValue::Drop(Dropped::Session(SessionRef::new("machine-1", "s1"))),
    );
    assert!(actions(&added_to("session-categories")).contains("drop"));
    let categories = "session-categories".to_owned();
    block_on(contribution_event(categories, dropped.clone(), host.screen())).unwrap();
    assert_eq!(
        (host.refreshes(), host.invalidated().last().unwrap().as_str()),
        (1, gasho.instance())
    );
    kinds.insert("drop".into());
    assert_shown(&gasho.render(), &dropped);
    let later = contributions::group_of("s1");
    assert_eq!(later, "later");

    assert_eq!(kinds, cases("event-value"));
}

/// A code block of the tree has the JSON of `event`.
fn assert_shown(tree: &WitTree, event: &UiEvent) {
    let shown = tree.nodes.iter().any(|n| match &n.part {
        Part::Code(c) => serde_json::from_str::<Value>(&c.text).is_ok_and(|v| v == event_to_json(event)),
        _ => false,
    });
    assert!(shown, "{} is not shown", event_to_json(event));
}

#[test]
fn a_button_asks_each_thing_there_is_of_a_screen() {
    let host = host();
    let mut asked: BTreeSet<String> = BTreeSet::new();
    for (slot, id) in [
        ("page", "gallery"),
        ("session-panel", "gallery-session"),
        ("worktree-view", "gallery-worktree"),
    ] {
        let view: FakeView<Gallery> = host.view(at(slot, id, "asks"));
        let asks: Vec<String> = actions(&view.render())
            .into_iter()
            .filter(|a| a.starts_with("ask-"))
            .collect();
        for ask in asks {
            let before = view.screen_actions().len();
            view.handle(action(&ask)).unwrap();
            // What is asked after handle returned (ui-host.screen-of).
            host.advance(Duration::from_secs(5));
            let new = &view.screen_actions()[before..];
            assert!(!new.is_empty(), "{ask} asks nothing");
            asked.extend(new.iter().map(name_of));
        }
    }
    let all = asked_of_a_screen();
    assert!(all.len() > 15, "{all:?}");
    assert_eq!(all.difference(&asked).collect::<Vec<_>>(), Vec::<&String>::new());
}

fn name_of(asked: &ScreenAction) -> String {
    let all = format!("{asked:?}");
    all.split([' ', '(']).next().unwrap().to_owned()
}

#[test]
fn what_is_opened_is_in_the_manifest() {
    let manifest: Value = serde_json::from_str(MANIFEST).unwrap();
    let ids = |place: &str| -> BTreeSet<String> {
        let views = manifest["wasm"]["contributes"][place].as_array().unwrap();
        views.iter().map(|v| v["id"].as_str().unwrap().to_owned()).collect()
    };
    let (pages, worktree_views) = (ids("page"), ids("worktreeView"));
    let panels: BTreeSet<_> = ids("sessionPanel").union(&ids("pagePanel")).cloned().collect();
    let host = host();
    let mut opened = 0;
    for (at, tree) in trees(&host) {
        let tree = to_json(&tree);
        let mut found = Vec::new();
        objects(&tree, &mut found);
        for target in found.iter().filter(|o| o.get("tag").is_some_and(|t| t == "open")) {
            let (to, val) = (&target["val"]["tag"], &target["val"]["val"]);
            let (ids, id) = match to.as_str().unwrap() {
                "page" => (&pages, &val["id"]),
                "panel" => (&panels, &val["id"]),
                "session-panel" => (&panels, &val["panel"]),
                "worktree-view" => (&worktree_views, &val["view"]),
                _ => continue,
            };
            assert!(ids.contains(id.as_str().unwrap()), "{at}: {to} {id}");
            opened += 1;
        }
    }
    assert!(opened > 0);
    // Each place it names has something, and nothing else is asked for.
    for (slot, id) in VIEWS {
        let place = match slot {
            "page" => "page",
            "page-panel" => "pagePanel",
            "home-tile" => "homeTile",
            "session-panel" => "sessionPanel",
            _ => "worktreeView",
        };
        assert!(ids(place).contains(id), "{place} {id}");
    }
    for (place, id) in [
        ("sessionHeader", PLACES[0]),
        ("worktreeTabs", PLACES[1]),
        ("sessionCategories", PLACES[2]),
        ("worktreeGroupings", PLACES[3]),
    ] {
        assert!(ids(place).contains(id), "{place}");
        assert!(!added_to(id).nodes.is_empty(), "{id}");
    }
    assert!(added_to("elsewhere").nodes.is_empty());
}

#[test]
fn every_icon_is_on_the_screen_of_icons() {
    let host = host();
    let tree = page(&host, "icons").render();
    let shown: BTreeSet<&str> = tree
        .nodes
        .iter()
        .filter_map(|n| match &n.part {
            Part::Icon(i) => Some(i.name.as_str()),
            _ => None,
        })
        .collect();
    let all: BTreeSet<&str> = ICONS.iter().chain(AGENT_MARKS).copied().collect();
    assert_eq!(all.difference(&shown).collect::<Vec<_>>(), Vec::<&&str>::new());
}

#[test]
fn a_view_shows_nothing_for_5_seconds_and_then_all_again() {
    let host = host();
    for (slot, id) in VIEWS {
        let view: FakeView<Gallery> = host.view(at(slot, id, "layout"));
        assert!(actions(&view.render()).contains("nothing"), "{id}");
        view.handle(action("nothing")).unwrap();
        let tree = view.render();
        assert!(tree.nodes.is_empty() && tree.header.is_none(), "{id}");
        host.advance(Duration::from_secs(5));
        assert_eq!(host.invalidated().last().unwrap(), view.instance());
        assert!(!view.render().nodes.is_empty());
    }
}

#[test]
fn a_page_shows_its_head_alone_until_it_is_asked_for_the_rest() {
    let host = host();
    let view = page(&host, "layout");
    view.handle(action("head-only")).unwrap();
    let tree = view.render();
    let head = tree.header.expect("there is a head");
    assert_eq!(*head.actions.last().unwrap() as usize, tree.nodes.len() - 1);
    view.handle(action("all")).unwrap();
    assert!(view.render().nodes.len() > tree.nodes.len());
}

#[test]
fn a_failed_action_says_why_and_a_long_one_goes_on_after_it() {
    let host = host();
    let view = page(&host, "press");
    let failed = view.handle(action("fail")).unwrap_err();
    assert_eq!(failed, gasho_plugin::PluginError::user("わざと失敗させました。"));

    view.handle(action("work")).unwrap();
    let busy = |tree: &WitTree| {
        let work = tree.nodes.iter().find(|n| n.key.as_deref() == Some("work"));
        matches!(&work.unwrap().part, Part::Button(b) if b.busy)
    };
    assert!(busy(&view.render()));
    host.advance(Duration::from_secs(3));
    assert!(!busy(&view.render()));
    assert!(matches!(&view.screen_actions()[..], [ScreenAction::Notify { .. }]));
}

#[test]
fn what_the_person_changed_stays_after_a_render() {
    let host = host();
    let view = page(&host, "lists");
    let moved = CardMove {
        card: "card-1".into(),
        from_column: "todo".into(),
        to_column: "done".into(),
        index: 0,
    };
    view.handle(event("move", Some("board"), EventValue::Move(moved)))
        .unwrap();
    let cards = |tree: &WitTree| -> Value {
        let board = tree.nodes.iter().find_map(|n| match &n.part {
            Part::Board(b) => Some(b),
            _ => None,
        });
        let key = |i: &u32| tree.nodes[*i as usize].key.clone();
        let columns = &board.unwrap().columns;
        columns
            .iter()
            .map(|c| json!([c.id, c.cards.iter().map(key).collect::<Vec<_>>()]))
            .collect()
    };
    let shown = cards(&view.render());
    assert_eq!(shown[0], json!(["todo", ["card-2", "card-3"]]));
    assert_eq!(shown[2][1][0], json!("card-1"));

    let view = page(&host, "type");
    let empty = vec![("title".to_owned(), FieldValue::Text(" ".into()))];
    view.handle(event("send", None, EventValue::Form(empty))).unwrap();
    let error = view
        .render()
        .nodes
        .iter()
        .any(|n| matches!(&n.part, Part::Field(f) if f.error.is_some()));
    assert!(error, "the title that is not there is said under its field");
}

#[test]
fn every_screen_is_within_what_a_tree_may_be() {
    let host = host();
    // The fake host fails with a tree of too many nodes, or too deep (sdk/src/tree.rs).
    for (at, tree) in trees(&host) {
        let bytes = to_json(&tree).to_string().len();
        assert!(bytes <= 4 * 1024 * 1024, "{at} is {bytes} bytes");
    }
    for (slot, id) in VIEWS {
        for kind in KINDS {
            let view: FakeView<Gallery> = host.view(at(slot, id, kind.id));
            // Also with long events, more of them than it keeps.
            for n in 0..12 {
                let text = "長".repeat(20_000) + &n.to_string();
                view.handle(event("changed", None, EventValue::Text(text))).unwrap();
            }
            let start = Instant::now();
            let tree = view.render();
            assert!(start.elapsed() < Duration::from_secs(5), "{id} {}", kind.id);
            let bytes = to_json(&tree).to_string().len();
            assert!(bytes <= 4 * 1024 * 1024, "{id} {} is {bytes} bytes", kind.id);
        }
    }
}

#[test]
fn a_gallery_without_a_session_or_a_worktree_shows_all_the_same() {
    let host = FakeHost::new();
    for kind in KINDS {
        assert!(!page(&host, kind.id).render().nodes.is_empty());
    }
}
