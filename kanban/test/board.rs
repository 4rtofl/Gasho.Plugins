// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The page of the kanban (src/hub/page.rs): what the working servers answer, in one board.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::daemons::{Agent, WorkingServer};
use gasho_plugin::hub::HubPlugin;
use gasho_plugin::testing::{FakeHost, FakeView};
use gasho_plugin::tree::{
    EventValue, FieldValue, MenuEntry, Part, Press, Target, Tone, UiEvent, WitTree, action, children, to_json,
};
use gasho_plugin::view::{MachineInfo, Notice, NoticeTone, ScreenAction, Session, ViewContext};
use gasho_plugin_kanban::Kanban;
use gasho_plugin_kanban::card::{
    Action, Blocked, Card, CardPr, CardSession, Cards, Column, Heading, Mark, Problem, Reason, RepoError, RepoHeadings,
    StateCard,
};
use gasho_plugin_kanban::hub::Views;
use serde_json::{Value, json};

/// 2026-12-24T03:04:05Z: 12:04 in Japan.
const NOW: u64 = 1_798_081_445_000;
const SECOND: Duration = Duration::from_secs(1);

// ---- what the working servers answer ----

fn card(label: &str, column: Column) -> Card {
    let path = format!("/r/{label}");
    Card {
        state: StateCard {
            id: format!("o/r:{path}"),
            repo: "o/r".into(),
            label: label.into(),
            path: Some(path),
            branch: Some(format!("feat/{label}")),
            detached: false,
            rebasing: false,
            primary: false,
            title: format!("title of {label}"),
            issue: None,
            pr: None,
            review: false,
            updated_at: None,
            sessions: Vec::new(),
        },
        column,
        repo_path: "/r/main".into(),
        blocked: None,
        reason: None,
        marks: Vec::new(),
        actions: Vec::new(),
    }
}

fn with_pr(mut card: Card, number: u64, state: &str, updated_at: &str) -> Card {
    card.state.pr = Some(CardPr {
        number,
        url: format!("https://github.com/o/r/pull/{number}"),
        state: state.into(),
        draft: false,
    });
    card.state.updated_at = (!updated_at.is_empty()).then(|| updated_at.into());
    card
}

fn with_session(mut card: Card, id: &str, status: &str, managed: bool) -> Card {
    card.state.sessions.push(CardSession {
        session_id: id.into(),
        status: status.into(),
        managed,
    });
    card
}

fn with_actions(mut card: Card, names: &[&str]) -> Card {
    card.actions = names
        .iter()
        .map(|n| Action {
            label: (*n).into(),
            start: format!("/{n}"),
            hash: format!("hash of {n}"),
        })
        .collect();
    card
}

fn board(cards: Vec<Card>) -> Cards {
    Cards {
        watched: vec!["/r/main".into()],
        read: vec!["/r/main".into()],
        cards,
        version: "v1".into(),
        updated_at: Some(NOW),
        ..Cards::default()
    }
}

fn session(machine: &str, id: &str, name: &str, at: u64) -> Session {
    Session {
        id: id.into(),
        machine: machine.into(),
        cwd: "/r/a".into(),
        name: Some(name.into()),
        managed: true,
        status: "idle".into(),
        last_activity_at: Some(at),
        ..Session::default()
    }
}

fn working_server(id: &str) -> WorkingServer {
    WorkingServer {
        machine: MachineInfo {
            id: id.into(),
            name: format!("{id}-name"),
        },
        online: true,
        plugin_version: Some("1.4.0".into()),
        agents: vec![Agent {
            id: "claude".into(),
            can_launch: true,
            ..Agent::default()
        }],
        profiles: Vec::new(),
    }
}

type Answer = Result<Value, String>;

/// The daemon parts: by the working server and the method.
#[derive(Clone, Default)]
struct Daemons(Rc<RefCell<BTreeMap<(String, String), Answer>>>);

impl Daemons {
    fn give(&self, server: &str, method: &str, answer: Answer) {
        self.0.borrow_mut().insert((server.into(), method.into()), answer);
    }

    fn board(&self, server: &str, cards: &Cards) {
        self.give(server, "plugins", Ok(json!({ "version": cards.version })));
        self.give(server, "cards", Ok(json!(cards)));
    }
}

/// The Gasho server with these boards, by their working servers.
fn hub(boards: &[(&str, Cards)]) -> (FakeHost, Daemons) {
    let host = FakeHost::new();
    host.now(NOW).plugin("kanban", "1.4.0");
    let servers: Vec<WorkingServer> = boards.iter().map(|(id, _)| working_server(id)).collect();
    host.working_servers(&servers);
    let daemons = Daemons::default();
    for (id, cards) in boards {
        daemons.board(id, cards);
        daemons.give(id, "refresh", Ok(json!({})));
        for method in ["block", "unblock"] {
            daemons.give(id, method, Ok(json!({})));
        }
    }
    let all = daemons.clone();
    host.on_daemon_call(move |call| {
        let answers = all.0.borrow();
        let answer = answers.get(&(call.machine.clone(), call.method.clone()));
        match answer.unwrap_or_else(|| panic!("no answer for {call:?}")) {
            Ok(v) => Ok(v.to_string()),
            Err(why) => Err(PluginError::user(why)),
        }
    });
    (host, daemons)
}

fn open(host: &FakeHost) -> FakeView<Views> {
    open_on(host, false)
}

fn open_on(host: &FakeHost, narrow: bool) -> FakeView<Views> {
    let mut context = ViewContext {
        slot: "page".into(),
        id: "board".into(),
        ..ViewContext::default()
    };
    context.app.narrow = narrow;
    let view = host.view(context);
    host.run_tasks();
    view
}

fn shown(cards: Cards) -> (FakeHost, Daemons, FakeView<Views>) {
    let (host, daemons) = hub(&[("m1", cards)]);
    let view = open(&host);
    (host, daemons, view)
}

/// How many times `method` was called.
fn calls(host: &FakeHost, method: &str) -> usize {
    host.daemon_calls().iter().filter(|c| c.method == method).count()
}

// ---- what the page shows ----

/// What a node and those in it say, in order.
fn said(tree: &WitTree, node: u32) -> Vec<String> {
    let part = &tree.nodes[node as usize].part;
    let mut out = Vec::new();
    match part {
        Part::Text(p) => out.push(p.text.clone()),
        Part::Badge(p) => out.push(p.label.clone()),
        Part::Button(p) => out.push(p.label.clone()),
        Part::Progress(p) => out.extend(p.label.clone()),
        Part::Code(p) => out.push(p.text.clone()),
        Part::Link(p) => out.push(p.label.clone()),
        Part::Time(p) => out.push(format!("at {}", p.at)),
        Part::Icon(p) => out.extend(p.label.clone()),
        Part::Empty(p) => out.extend([Some(p.title.clone()), p.body.clone()].into_iter().flatten()),
        Part::Callout(p) => out.extend([p.title.clone(), p.body.clone()].into_iter().flatten()),
        Part::Dialog(p) => out.push(p.title.clone()),
        Part::Row(p) => {
            out.push(p.title.clone());
            out.extend(p.subtitle.clone());
        }
        _ => {}
    }
    let menu = match part {
        Part::Row(p) => p.menu,
        _ => None,
    };
    let inner = children(part).into_iter().filter(|c| Some(*c) != menu);
    out.extend(inner.flat_map(|c| said(tree, c)));
    out
}

fn root(tree: &WitTree) -> u32 {
    u32::try_from(tree.nodes.len()).unwrap() - 1
}

fn page(view: &FakeView<Views>) -> Vec<String> {
    let tree = view.render();
    said(&tree, root(&tree))
}

/// What stands above the board: the callouts, "title | body".
fn told(view: &FakeView<Views>) -> Vec<String> {
    let tree = view.render();
    let callouts = tree.nodes.iter().filter_map(|n| match &n.part {
        Part::Callout(p) => {
            let title = p.title.as_ref().map(|t| format!("{t} | ")).unwrap_or_default();
            Some(title + p.body.as_deref().unwrap_or_default())
        }
        _ => None,
    });
    callouts.collect()
}

/// The cards of each column that has some, by their names.
fn columns(view: &FakeView<Views>) -> Vec<(String, Vec<String>)> {
    let tree = view.render();
    let board = tree.nodes.iter().find_map(|n| match &n.part {
        Part::Board(b) => Some(b),
        _ => None,
    });
    let of = |c: &gasho_plugin::tree::BoardColumn| {
        (
            c.title.clone(),
            c.cards.iter().map(|n| said(&tree, *n)[0].clone()).collect(),
        )
    };
    let all = board.expect("a board").columns.iter().map(of);
    all.filter(|(_, cards): &(String, Vec<String>)| !cards.is_empty())
        .collect()
}

fn node_of(tree: &WitTree, key: &str) -> u32 {
    let at = tree.nodes.iter().position(|n| n.key.as_deref() == Some(key));
    u32::try_from(at.unwrap_or_else(|| panic!("no node {key}"))).unwrap()
}

fn card_says(view: &FakeView<Views>, label: &str) -> Vec<String> {
    let tree = view.render();
    said(&tree, node_of(&tree, &format!("m1/o/r:/r/{label}")))
}

/// Opens the menu of a card, and gives its node.
fn open_menu(view: &FakeView<Views>, label: &str) -> (WitTree, u32) {
    let key = format!("menu/m1/o/r:/r/{label}");
    let tree = view.render();
    let Part::Popover(p) = &tree.nodes[node_of(&tree, &key) as usize].part else {
        panic!("a popover")
    };
    view.handle(action(p.on_open.clone().unwrap())).unwrap();
    let tree = view.render();
    let at = node_of(&tree, &key);
    (tree, at)
}

/// The buttons in a node: what each says, what it does, and whether it can be pressed.
fn buttons(tree: &WitTree, node: u32) -> Vec<(String, Press, bool)> {
    let part = &tree.nodes[node as usize].part;
    let mut out = Vec::new();
    if let Part::Button(p) = part {
        out.push((p.label.clone(), p.press.clone(), !p.disabled));
    }
    out.extend(children(part).into_iter().flat_map(|c| buttons(tree, c)));
    out
}

fn press_in(tree: &WitTree, node: u32, label: &str) -> UiEvent {
    let all = buttons(tree, node);
    let found = all.iter().find(|(l, ..)| l == label);
    match found.unwrap_or_else(|| panic!("no button {label}: {all:?}")) {
        (_, Press::Action(a), true) => action(a.clone()),
        other => panic!("{other:?}"),
    }
}

/// Picks an entry of a card's menu.
fn pick(view: &FakeView<Views>, label: &str, entry: &str) {
    let (tree, menu) = open_menu(view, label);
    view.handle(press_in(&tree, menu, entry)).unwrap();
}

fn press(view: &FakeView<Views>, label: &str) {
    let tree = view.render();
    let all = (0..=root(&tree)).chain(tree.header.iter().flat_map(|h| h.actions.clone()));
    let node = all
        .into_iter()
        .find(|n| matches!(&tree.nodes[*n as usize].part, Part::Button(b) if b.label == label));
    view.handle(press_in(
        &tree,
        node.unwrap_or_else(|| panic!("no button {label}")),
        label,
    ))
    .unwrap();
}

fn dialog(view: &FakeView<Views>) -> Option<(WitTree, u32)> {
    let tree = view.render();
    let at = tree.nodes.iter().position(|n| matches!(n.part, Part::Dialog(_)))?;
    Some((tree, u32::try_from(at).unwrap()))
}

fn notices(view: &FakeView<Views>) -> Vec<(String, Notice)> {
    let of = |a: ScreenAction| match a {
        ScreenAction::Notify { message, notice } => Some((message, notice)),
        ScreenAction::Toast(message) => Some((message, Notice::default())),
        _ => None,
    };
    view.screen_actions().into_iter().filter_map(of).collect()
}

fn opened_sessions(view: &FakeView<Views>) -> Vec<String> {
    let of = |a: ScreenAction| match a {
        ScreenAction::OpenSession { session_id, .. } => Some(session_id),
        _ => None,
    };
    view.screen_actions().into_iter().filter_map(of).collect()
}

fn texts(all: &[&str]) -> Vec<String> {
    all.iter().map(|t| (*t).into()).collect()
}

// ---- 1: one board ----

#[test]
fn the_cards_of_two_working_servers_are_in_one_board_in_the_columns_and_the_order_they_have_now() {
    let one = board(vec![
        with_pr(card("new", Column::Mine), 1, "open", "2026-12-03T00:00:00Z"),
        card("none", Column::Mine),
        card("done", Column::Done),
        card("agent", Column::Agent),
    ]);
    let two = board(vec![
        with_pr(card("old", Column::Mine), 2, "open", "2026-12-01T00:00:00Z"),
        card("blocked", Column::Blocked),
        card("review", Column::Review),
    ]);
    let (host, _) = hub(&[("m1", one), ("m2", two)]);
    let view = open(&host);
    let column = |name: &str, cards: &[&str]| (name.to_owned(), texts(cards));
    assert_eq!(
        columns(&view),
        [
            // The one that has not moved for the longest first, and those without a pull request last.
            column("自分の番", &["old", "new", "none"]),
            column("エージェント作業中", &["agent"]),
            column("レビュー待ち", &["review"]),
            column("Blocked", &["blocked"]),
            column("完了", &["done"]),
        ]
    );
    let header = view.render().header.unwrap();
    assert_eq!(
        (header.title.as_str(), header.subtitle.as_deref()),
        ("カンバン", Some("2 個の repo・7 枚のカード"))
    );
    let widths = view.render().nodes.iter().find_map(|n| match &n.part {
        Part::Board(b) => Some(b.columns.iter().map(|c| c.width.unwrap()).collect::<Vec<_>>()),
        _ => None,
    });
    assert_eq!(widths.unwrap(), [300, 220, 220, 220, 220, 200]);
    // With cards of two working servers, each says whose it is.
    assert!(card_says(&view, "new").contains(&"m1-name".into()));
}

// ---- 2: what is on a card ----

#[test]
fn a_card_shows_its_pull_request_its_title_why_it_is_there_its_marks_when_it_changed_and_its_sessions() {
    let mut a = with_pr(card("a", Column::Github), 7, "open", "2026-12-24T03:00:00Z");
    a.state.issue = Some(5);
    a.reason = Some(Reason {
        text: "CI を待っている".into(),
        error: None,
    });
    a.marks = vec![Mark {
        text: "dev1 デプロイ中".into(),
        detail: Some("since 10:00".into()),
        active: true,
    }];
    let a = with_session(with_session(a, "s1", "busy", true), "s2", "waiting", false);
    let mut b = card("b", Column::Mine);
    b.state.detached = true;
    b.state.rebasing = true;
    let mut c = with_pr(card("PR #9", Column::Mine), 9, "open", "");
    c.state.path = None;
    let (host, _) = hub(&[("m1", board(vec![a, b, c]))]);
    host.sessions(&[session("m1", "s1", "直す", 1)]);
    let view = open(&host);
    let changed = NOW / 1000 * 1000 - 245_000;
    assert_eq!(
        card_says(&view, "a"),
        texts(&[
            "a",
            "title of a",
            &format!("at {changed}"),
            "CI を待っている",
            "PR #7",
            "Issue #5",
            "dev1 デプロイ中",
            "Claude Code 答え待ち",
            "直す",
        ])
    );
    assert_eq!(card_says(&view, "b"), texts(&["b", "title of b", "rebase 中"]));
    // A pull request without a worktree does not say its number twice.
    assert_eq!(
        card_says(&view, "PR #9"),
        texts(&["PR #9", "title of PR #9", "worktree なし"])
    );

    let tree = view.render();
    let icon = |label: &str| match &tree.nodes[node_of(&tree, &format!("m1/o/r:/r/{label}")) as usize].part {
        Part::Row(r) => r.icon.clone().unwrap().label.unwrap(),
        _ => panic!("a row"),
    };
    assert_eq!((icon("a").as_str(), icon("b").as_str()), ("開いている PR", "PR なし"));
    // Its session opens from it.
    let to = Press::Open(Target::session("m1", "s1"));
    assert!(
        tree.nodes
            .iter()
            .any(|n| matches!(&n.part, Part::Badge(b) if b.label == "直す" && b.press == Some(to.clone())))
    );
}

#[test]
fn a_card_its_board_plugin_failed_for_says_so_in_the_first_column_and_a_blocked_one_says_whom_it_waits_for() {
    let mut failed = card("failed", Column::Mine);
    failed.reason = Some(Reason {
        text: "列を決められませんでした（epic）".into(),
        error: Some("state が失敗しました：boom".into()),
    });
    let blocked = |label: &str, note: &str| {
        let mut c = card(label, Column::Blocked);
        c.blocked = Some(Blocked {
            path: c.state.path.clone(),
            pr: None,
            note: note.into(),
            at: 5.0,
        });
        c
    };
    let cards = vec![failed, blocked("noted", "レビューの返事"), blocked("silent", "")];
    let (_, _, view) = shown(board(cards));
    assert_eq!(card_says(&view, "failed")[2], "列を決められませんでした（epic）");
    let (tree, menu) = open_menu(&view, "failed");
    assert!(said(&tree, menu).contains(&"state が失敗しました：boom".into()));
    assert_eq!(
        card_says(&view, "noted")[2..],
        texts(&["Blocked", "レビューの返事", "at 5"])
    );
    assert_eq!(card_says(&view, "silent")[3], "一言なし");
}

// ---- 3: the order and the view of a column ----

fn sort_entry(view: &FakeView<Views>, column: Column, heading: Option<&str>, label: &str) -> UiEvent {
    let tree = view.render();
    let Part::Menu(menu) = &tree.nodes[node_of(&tree, &format!("sort-{}", column.id())) as usize].part else {
        panic!("a menu")
    };
    let mut under = None;
    for entry in &menu.entries {
        match entry {
            MenuEntry::Heading(h) => under = Some(h.as_str()),
            MenuEntry::Item(i) if under == heading && i.label == label => {
                let Press::Action(a) = &i.press else {
                    panic!("an action")
                };
                return action(a.clone());
            }
            _ => {}
        }
    }
    panic!("no entry {label}")
}

#[test]
fn each_column_has_its_own_order_and_view_which_the_device_keeps() {
    let numbered = |label: &str, issue, pr, updated: &str| {
        let mut c = with_pr(card(label, Column::Mine), pr, "open", updated);
        c.state.issue = issue;
        c
    };
    let cards = vec![
        numbered("a", Some(3), 30, "2026-12-02T00:00:00Z"),
        numbered("b", None, 10, "2026-12-03T00:00:00Z"),
        numbered("c", Some(1), 20, "2026-12-01T00:00:00Z"),
        card("d", Column::Mine),
        card("e", Column::Review),
    ];
    let (host, _, view) = shown(board(cards));
    let mine = |view: &FakeView<Views>| columns(view)[0].1.join("");
    assert_eq!(mine(&view), "cabd");
    for (key, label, order) in [
        ("Issue 番号", "昇順", "cabd"),
        ("Issue 番号", "降順", "acbd"),
        ("PR 番号", "昇順", "bcad"),
        ("PR 番号", "降順", "acbd"),
        ("最終更新", "降順", "bacd"),
    ] {
        view.handle(sort_entry(&view, Column::Mine, Some(key), label)).unwrap();
        // Cards without the value stay below in either direction, and the others keep the default order.
        assert_eq!(mine(&view), order, "{key} {label}");
    }
    let tree = view.render();
    let name = |c: Column| match &tree.nodes[node_of(&tree, &format!("sort-{}", c.id())) as usize].part {
        Part::Menu(m) => (m.label.clone(), m.tooltip.clone().unwrap()),
        _ => panic!("a menu"),
    };
    assert_eq!(
        name(Column::Mine),
        ("更新 降順".into(), "並びを変える（今は更新 降順）".into())
    );
    assert_eq!(
        name(Column::Review),
        (String::new(), "並びを変える（今は既定の順）".into())
    );

    // One line at first in the columns the person cannot move: the title is left out.
    assert_eq!(card_says(&view, "e"), ["e"]);
    assert!(card_says(&view, "a").contains(&"title of a".into()));
    let toggle = |c: Column| {
        let tree = view.render();
        view.handle(press_in(&tree, node_of(&tree, &format!("compact-{}", c.id())), "簡潔"))
            .unwrap();
    };
    toggle(Column::Review);
    toggle(Column::Mine);
    assert!(card_says(&view, "e").contains(&"title of e".into()));
    assert!(!card_says(&view, "a").contains(&"title of a".into()));

    // As it was, once the page is opened again on this device.
    drop(view);
    let view = open(&host);
    assert_eq!(mine(&view), "bacd");
    assert!(card_says(&view, "e").contains(&"title of e".into()));
    view.handle(sort_entry(&view, Column::Mine, None, "既定の順")).unwrap();
    assert_eq!(mine(&view), "cabd");
}

// ---- 4: a narrow screen ----

#[test]
fn a_narrow_screen_shows_one_column_at_a_time_in_tabs_with_their_numbers_of_cards() {
    let cards = vec![
        card("a", Column::Mine),
        card("b", Column::Agent),
        card("c", Column::Agent),
    ];
    let (host, _) = hub(&[("m1", board(cards))]);
    let view = open_on(&host, true);
    let tabs = |view: &FakeView<Views>| {
        let tree = view.render();
        let tabs = tree.nodes.iter().find_map(|n| match &n.part {
            Part::Tabs(t) => Some(t.clone()),
            _ => None,
        });
        let tabs = tabs.unwrap();
        let shown = tabs
            .tabs
            .iter()
            .filter_map(|t| Some((t.id.clone(), said(&tree, t.child?))));
        let names = tabs
            .tabs
            .iter()
            .map(|t| format!("{} {}", t.label, t.badge.clone().unwrap()));
        (
            names.collect::<Vec<_>>(),
            shown.collect::<Vec<_>>(),
            tabs.on_change.unwrap(),
        )
    };
    let (names, shown, change) = tabs(&view);
    assert_eq!(
        names,
        [
            "自分の番 1",
            "エージェント作業中 2",
            "GitHub 待ち 0",
            "レビュー待ち 0",
            "Blocked 0",
            "完了 0"
        ]
    );
    assert_eq!((shown.len(), shown[0].0.as_str()), (1, "mine"));
    assert!(shown[0].1.contains(&"a".into()));
    let turn = |to: &str| UiEvent {
        value: EventValue::Text(to.into()),
        ..action(change.clone())
    };
    view.handle(turn("agent")).unwrap();
    let (_, shown, _) = tabs(&view);
    assert!(shown[0].1.contains(&"b".into()) && shown[0].1.contains(&"c".into()) && !shown[0].1.contains(&"a".into()));
    view.handle(turn("done")).unwrap();
    assert!(tabs(&view).1[0].1.contains(&"なし".into()));
}

// ---- 5: many cards ----

/// `n` cards with a pull request, an Issue and a reason, in four columns.
fn many(n: usize) -> Vec<Card> {
    let column = [Column::Mine, Column::Agent, Column::Github, Column::Review];
    let of = |i: usize| {
        let mut c = with_pr(
            card(&format!("wt-{i}"), column[i % 4]),
            1,
            "open",
            "2026-12-01T00:00:00Z",
        );
        c.state.issue = Some(1);
        c.reason = Some(Reason {
            text: "レビューを待っている".into(),
            error: None,
        });
        c
    };
    (0..n).map(of).collect()
}

fn count(view: &FakeView<Views>) -> usize {
    columns(view).iter().map(|(_, c)| c.len()).sum()
}

#[test]
fn a_thousand_cards_show() {
    // Of two repositories, on two working servers: each card says whose it is.
    let mut cards = many(1_000);
    let theirs = cards.split_off(500);
    cards.iter_mut().for_each(|c| c.state.repo = "o/other".into());
    let (host, _) = hub(&[("m1", board(cards)), ("m2", board(theirs))]);
    let view = open(&host);
    assert_eq!(count(&view), 1_000);
    assert!(!page(&view).iter().any(|t| t.starts_with("ほか ")));
}

#[test]
fn the_cards_an_app_does_not_take_are_counted_and_a_short_column_shows_all_of_its_own() {
    let mut cards = many(4_000);
    cards.push(card("only", Column::Done));
    // Rendering checks the number of nodes.
    let (_, _, view) = shown(board(cards));
    let drawn = count(&view);
    assert!(drawn > 1_000 && drawn < 4_001, "{drawn}");
    let hidden = |t: &String| t.strip_prefix("ほか ")?.strip_suffix(" 枚")?.parse::<usize>().ok();
    assert_eq!(drawn + page(&view).iter().filter_map(hidden).sum::<usize>(), 4_001);
    assert_eq!(columns(&view).last().unwrap().1, ["only"]);
    // The number after its title counts those too.
    let tree = view.render();
    let counts = tree.nodes.iter().find_map(|n| match &n.part {
        Part::Board(b) => Some(b.columns.iter().map(|c| c.count.unwrap()).collect::<Vec<_>>()),
        _ => None,
    });
    assert_eq!(counts.unwrap(), [1_000, 1_000, 1_000, 1_000, 0, 1]);
}

#[test]
fn cards_with_long_texts_stay_below_the_4_mib_an_app_takes() {
    let of = |i: usize| {
        let mut c = card(&format!("wt-{i}"), Column::Mine);
        let mark = |n: usize| Mark {
            text: format!("{n}"),
            detail: Some("x".repeat(20_000)),
            active: false,
        };
        c.marks = (0..5).map(mark).collect();
        c
    };
    let (_, _, view) = shown(board((0..100).map(of).collect()));
    let size = to_json(&view.render()).to_string().len();
    assert!(size > 1_000_000 && size < 4 * 1024 * 1024, "{size}");
    assert!(page(&view).iter().any(|t| t.starts_with("ほか ")));
}

// ---- 6: a card's menu ----

#[test]
fn a_card_s_menu_has_why_it_is_there_its_instructions_and_its_sessions_once_it_is_opened() {
    let mut a = with_actions(with_pr(card("a", Column::Mine), 7, "open", ""), &["直す"]);
    a.reason = Some(Reason {
        text: "CI が落ちた".into(),
        error: None,
    });
    a.marks = vec![Mark {
        text: "dev1".into(),
        detail: Some("since 10:00".into()),
        active: false,
    }];
    let a = with_session(with_session(a, "s1", "idle", true), "s2", "busy", true);
    let (host, _) = hub(&[("m1", board(vec![a, card("b", Column::Mine)]))]);
    host.sessions(&[
        session("m1", "s1", "古い", 1),
        session("m1", "s2", "新しい", 2),
        session("m2", "s1", "ほか", 3),
    ]);
    let view = open(&host);
    // Until then, nothing of it is in the tree.
    let before = to_json(&view.render()).to_string();
    assert!(
        !before.contains("since 10:00\",\"style") && !before.contains("GitHub で開く") && !before.contains("/直す")
    );

    let (tree, menu) = open_menu(&view, "a");
    assert_eq!(
        said(&tree, menu),
        texts(&[
            "a",
            "CI が落ちた",
            "since 10:00",
            "直す",
            "新しい を開く",
            "古い を開く",
            "PR #7 を GitHub で開く",
            "Blocked にする",
        ])
    );
    let all = buttons(&tree, menu);
    assert_eq!(all[1].1, Press::Open(Target::session("m1", "s2")));
    assert_eq!(all[3].1, Press::Open(Target::url("https://github.com/o/r/pull/7")));
    // One at a time.
    open_menu(&view, "b");
    assert!(!to_json(&view.render()).to_string().contains("GitHub で開く"));
}

#[test]
fn a_menu_offers_no_instruction_where_no_session_can_be_started_and_says_why() {
    let mut without = with_actions(with_pr(card("PR #9", Column::Mine), 9, "open", ""), &["直す"]);
    without.state.path = None;
    let elsewhere = with_actions(card("b", Column::Mine), &["直す"]);
    let mut merged = with_pr(card("c", Column::Done), 3, "merged", "");
    merged.state.pr.as_mut().unwrap().state = "merged".into();
    let (host, _) = hub(&[("m1", board(vec![without, elsewhere, merged]))]);
    let mut server = working_server("m1");
    server.agents.clear();
    host.working_servers(&[server]);
    let view = open(&host);
    let (tree, menu) = open_menu(&view, "PR #9");
    let can = |tree: &WitTree, menu| -> Vec<(String, bool)> {
        buttons(tree, menu).into_iter().map(|(l, _, on)| (l, on)).collect()
    };
    assert_eq!(
        can(&tree, menu),
        [
            ("直す".into(), false),
            ("PR #9 を GitHub で開く".into(), true),
            ("Blocked にする".into(), true)
        ]
    );
    assert_eq!(
        said(&tree, menu).last().unwrap(),
        "worktree が無いので、セッションを起動できません。"
    );
    let (tree, menu) = open_menu(&view, "b");
    assert_eq!(
        can(&tree, menu)[..2],
        [("直す".into(), false), ("セッションを起動して開く".into(), false)]
    );
    let why = "この working server では、Gasho からセッションを起動できません。";
    assert_eq!(said(&tree, menu).last().unwrap(), why);
    // A card whose pull request is done is not put in Blocked.
    let (tree, menu) = open_menu(&view, "c");
    assert!(!said(&tree, menu).contains(&"Blocked にする".into()));
}

// ---- 7, 8, 9: instructions and sessions ----

#[test]
fn an_instruction_goes_to_the_daemon_part_without_its_text_and_the_session_opens_from_the_notice() {
    let a = with_session(
        with_actions(card("a", Column::Mine), &["直す", "見る"]),
        "s1",
        "idle",
        true,
    );
    let (host, daemons, view) = shown(board(vec![a]));
    daemons.give("m1", "send", Ok(json!({ "sessionId": "s1" })));
    pick(&view, "a", "見る");
    // For as long as it goes on, the card says so.
    assert!(card_says(&view, "a").contains(&"指示を送っています…".into()));
    host.run_tasks();
    let calls = host.daemon_calls();
    let call = calls.iter().find(|c| c.method == "send").unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&call.params).unwrap(),
        json!({ "card": "o/r:/r/a", "path": "/r/a", "n": 1, "hash": "hash of 見る", "trust": false })
    );
    assert_eq!(call.options.summary.as_deref(), Some("a に「見る」を送る"));
    let told = notices(&view);
    assert_eq!(told[0].0, "a に「見る」を送っています…");
    assert_eq!(told[1].0, "a に「見る」を送りました。");
    assert!(!card_says(&view, "a").contains(&"指示を送っています…".into()));
    assert!(opened_sessions(&view).is_empty());
    let (label, open) = told[1].1.action.clone().unwrap();
    assert_eq!(label, "セッションを開く");
    view.handle(action(open)).unwrap();
    assert_eq!(opened_sessions(&view), ["s1"]);
}

#[test]
fn instructions_picked_in_two_screens_go_one_after_the_other_in_that_order() {
    let a = with_actions(card("a", Column::Mine), &["直す", "見る"]);
    let (host, daemons, one) = shown(board(vec![a]));
    let two = open(&host);
    daemons.give("m1", "send", Ok(json!({ "sessionId": "new" })));
    pick(&one, "a", "見る");
    assert!(card_says(&two, "a").contains(&"セッションを起動しています…".into()));
    pick(&two, "a", "直す");
    host.run_tasks();
    let sent: Vec<u64> = host
        .daemon_calls()
        .iter()
        .filter(|c| c.method == "send")
        .map(|c| serde_json::from_str::<Value>(&c.params).unwrap()["n"].as_u64().unwrap())
        .collect();
    assert_eq!(sent, [1, 0]);
    // Each says what came of it where it was picked.
    assert_eq!(notices(&one).last().unwrap().0, "a に「見る」を送りました。");
    assert_eq!(notices(&two).last().unwrap().0, "a に「直す」を送りました。");
}

#[test]
fn a_session_started_from_a_card_is_opened_unless_another_card_still_starts_one() {
    let cards = vec![card("a", Column::Mine), card("b", Column::Mine)];
    let (host, daemons, view) = shown(board(cards));
    daemons.give(
        "m1",
        "start",
        Ok(json!({ "sessionId": "new", "warning": "モデルを変えられませんでした。" })),
    );
    pick(&view, "a", "セッションを起動して開く");
    pick(&view, "b", "セッションを起動して開く");
    host.run_tasks();
    let told = notices(&view);
    let of = |label: &str| told.iter().rfind(|(t, _)| t.starts_with(label)).unwrap().clone();
    assert_eq!(told[0].0, "a でセッションを起動しています…");
    assert_eq!(
        of("a").0,
        "a でセッションを起動しました。ほかのカードの起動中だったので、カンバンのままにしました。"
    );
    assert_eq!(of("b").0, "b でセッションを起動しました。");
    assert_eq!(of("b").1.detail.as_deref(), Some("モデルを変えられませんでした。"));
    assert_eq!(opened_sessions(&view), ["new"]);
}

#[test]
fn why_a_session_did_not_start_shows_and_the_next_instruction_goes_on() {
    let a = with_actions(card("a", Column::Mine), &["直す"]);
    let (host, daemons, view) = shown(board(vec![a]));
    daemons.give("m1", "send", Err("起動できませんでした。".into()));
    pick(&view, "a", "直す");
    pick(&view, "a", "直す");
    host.run_tasks();
    let (text, notice) = notices(&view).pop().unwrap();
    assert_eq!(
        (text.as_str(), notice.tone),
        ("起動できませんでした。", NoticeTone::Error)
    );
    assert_eq!(calls(&host, "send"), 2);
    assert!(!card_says(&view, "a").contains(&"セッションを起動しています…".into()));
}

#[test]
fn a_folder_that_is_not_trusted_is_asked_about_first_and_starts_nothing_when_the_person_says_no() {
    let cards = vec![
        with_actions(card("a", Column::Mine), &["直す"]),
        card("b", Column::Mine),
    ];
    let (host, daemons, view) = shown(board(cards));
    let asks = json!({ "needsTrust": ["MCP サーバーがあります"] });
    daemons.give("m1", "send", Ok(asks.clone()));
    daemons.give("m1", "start", Ok(asks));
    pick(&view, "a", "直す");
    pick(&view, "a", "直す");
    host.run_tasks();
    pick(&view, "b", "セッションを起動して開く");
    host.run_tasks();
    // One question after the other, in the order they were asked.
    let (tree, at) = dialog(&view).unwrap();
    let text = said(&tree, at);
    assert_eq!(text[0], "このフォルダーを信頼しますか");
    assert!(text.contains(&"/r/a".into()) && text.contains(&"・MCP サーバーがあります".into()));
    view.handle(press_in(&tree, at, "やめる")).unwrap();
    host.run_tasks();
    // Neither of the two instructions that waited for that session goes.
    assert_eq!(calls(&host, "send"), 1);
    assert!(!card_says(&view, "a").contains(&"セッションを起動しています…".into()));

    let (tree, at) = dialog(&view).unwrap();
    assert!(said(&tree, at).contains(&"/r/b".into()));
    daemons.give("m1", "start", Ok(json!({ "sessionId": "new" })));
    view.handle(press_in(&tree, at, "信頼して起動する")).unwrap();
    // Twice: the second press says nothing to a question that is gone.
    view.handle(press_in(&tree, at, "やめる")).unwrap();
    host.run_tasks();
    assert!(dialog(&view).is_none());
    let last = host.daemon_calls().into_iter().rfind(|c| c.method == "start").unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&last.params).unwrap(),
        json!({ "path": "/r/b", "trust": true })
    );
    assert_eq!(opened_sessions(&view), ["new"]);
}

#[test]
fn a_question_asked_in_a_board_that_was_left_shows_once_a_board_is_open_again() {
    let (host, daemons, view) = shown(board(vec![card("a", Column::Mine)]));
    let other = open(&host);
    daemons.give("m1", "start", Ok(json!({ "needsTrust": [] })));
    pick(&view, "a", "セッションを起動して開く");
    host.run_tasks();
    assert!(dialog(&view).is_some() && dialog(&other).is_none());
    drop(view);
    let (tree, at) = dialog(&other).unwrap();
    daemons.give("m1", "start", Ok(json!({ "sessionId": "new" })));
    other.handle(press_in(&tree, at, "信頼して起動する")).unwrap();
    host.run_tasks();
    assert_eq!(notices(&other).last().unwrap().0, "a でセッションを起動しました。");
}

// ---- 10: Blocked ----

fn write_note(view: &FakeView<Views>, note: &str) -> Result<(), PluginError> {
    let (tree, _) = dialog(view).unwrap();
    let submit = tree.nodes.iter().find_map(|n| match &n.part {
        Part::Form(f) => Some(f.submits[0].clone()),
        _ => None,
    });
    let submit = submit.unwrap();
    assert_eq!(submit.label, "Blocked にする");
    view.handle(UiEvent {
        value: EventValue::Form(vec![("note".into(), FieldValue::Text(note.into()))]),
        ..action(submit.action)
    })
}

#[test]
fn a_card_goes_in_blocked_with_the_note_written_for_it_and_out_again() {
    let mut a = card("a", Column::Mine);
    let mut pr = with_pr(card("PR #9", Column::Mine), 9, "open", "");
    pr.state.path = None;
    let (host, daemons, view) = shown(board(vec![a.clone(), pr]));
    pick(&view, "a", "Blocked にする");
    let (tree, at) = dialog(&view).unwrap();
    assert!(said(&tree, at)[1].starts_with("a を「Blocked」の列に置きます。"));
    let field = tree.nodes.iter().find_map(|n| match &n.part {
        Part::Field(f) => Some(f.clone()),
        _ => None,
    });
    assert_eq!(field.unwrap().max_length, Some(200));
    // Refused, the dialog stays, and the app says why.
    daemons.give("m1", "block", Err("保存できませんでした。".into()));
    assert_eq!(write_note(&view, "x"), Err(PluginError::user("保存できませんでした。")));
    assert!(dialog(&view).is_some());

    daemons.give("m1", "block", Ok(json!({})));
    a.column = Column::Blocked;
    a.blocked = Some(Blocked {
        path: a.state.path.clone(),
        pr: None,
        note: "返事".into(),
        at: 5.0,
    });
    daemons.board("m1", &board(vec![a]));
    write_note(&view, " 返事 ").unwrap();
    assert!(dialog(&view).is_none());
    host.run_tasks();
    assert_eq!(columns(&view)[0].0, "Blocked");
    let call = host.daemon_calls().into_iter().rfind(|c| c.method == "block").unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&call.params).unwrap(),
        json!({ "primary": "/r/main", "path": "/r/a", "note": "返事" })
    );
    assert_eq!(call.options.summary.as_deref(), Some("a を Blocked にする"));
    assert_eq!(notices(&view).last().unwrap().0, "a を Blocked にしました。");

    daemons.board("m1", &board(vec![card("a", Column::Mine)]));
    pick(&view, "a", "Blocked を外す");
    host.run_tasks();
    let call = host
        .daemon_calls()
        .into_iter()
        .rfind(|c| c.method == "unblock")
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&call.params).unwrap(),
        json!({ "primary": "/r/main", "path": "/r/a" })
    );
    assert_eq!(columns(&view)[0].0, "自分の番");
}

#[test]
fn a_pull_request_without_a_worktree_is_blocked_by_its_number_and_its_dialog_closes_once_it_is_gone() {
    let mut pr = with_pr(card("PR #9", Column::Mine), 9, "open", "");
    pr.state.path = None;
    let (host, daemons, view) = shown(board(vec![pr.clone()]));
    pick(&view, "PR #9", "Blocked にする");
    write_note(&view, "").unwrap();
    let call = host.daemon_calls().into_iter().rfind(|c| c.method == "block").unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&call.params).unwrap(),
        json!({ "primary": "/r/main", "pr": 9, "note": "" })
    );
    host.run_tasks();
    pick(&view, "PR #9", "Blocked にする");
    // In another column, it is the same card; and while the board cannot be read, nothing tells that it is gone.
    pr.column = Column::Github;
    daemons.board("m1", &board(vec![pr]));
    host.advance(60 * SECOND);
    assert!(dialog(&view).is_some());
    daemons.give("m1", "cards", Err("つながりません。".into()));
    host.advance(60 * SECOND);
    assert!(dialog(&view).is_some());
    daemons.board("m1", &board(Vec::new()));
    host.advance(60 * SECOND);
    assert!(dialog(&view).is_none());
}

// ---- 11: what the person should know ----

#[test]
fn what_could_not_be_read_is_told_above_the_board() {
    let one = Cards {
        errors: vec![RepoError {
            path: "/r/main".into(),
            repo: "o/r".into(),
            error: "gh が答えません。".into(),
        }],
        problems: vec![Problem {
            plugin: Some("epic".into()),
            file: Some("epic/index.ts".into()),
            line: Some(3),
            error: "読めません。".into(),
        }],
        fetch_paused_until: Some(NOW + 60_000),
        ..board(vec![card("a", Column::Mine)])
    };
    let (host, daemons) = hub(&[("m1", one), ("m2", board(Vec::new()))]);
    daemons.give("m2", "cards", Err("時間切れです。".into()));
    let mut off = working_server("m3");
    off.plugin_version = None;
    let mut old = working_server("m4");
    old.plugin_version = Some("1.3.9".into());
    host.working_servers(&[working_server("m1"), working_server("m2"), off, old]);
    for (server, why) in [("m3", "カンバンを許可していません。"), ("m4", "知らないメソッドです。")]
    {
        daemons.give(server, "cards", Err(why.into()));
        daemons.give(server, "plugins", Err(why.into()));
    }
    let view = open(&host);
    assert_eq!(
        told(&view),
        [
            "読み込めないカンバン用のプラグインがあります | m1-name · epic/index.ts:3：読めません。\nファイルを直して保存すると、読み込み直します。それまで、そのプラグインを選んだ repo のカードは「自分の番」に置きます。",
            "読めなかった repo があります | m1-name · o/r：gh が答えません。\n前に読めたカードは、そのまま出しています。",
            "GitHub の API の残りが少ないので、カンバン用のプラグインの fetch を止めています | m1-name：12:05 に再開します。それまでは、前に fetch で読んだ情報でカードの列を決めます。",
            "カンバンを読み込めなかった working server があります | m2-name：時間切れです。",
            "カンバンを使えない working server があります | m3-name：カンバンを許可していません。\nm4-name：カンバンの daemon の部分が古いバージョンです。カンバンを更新してください。",
        ]
    );
    assert_eq!(columns(&view).len(), 1);
}

#[test]
fn an_offline_working_server_that_watched_repositories_is_named_and_its_cards_come_back_with_it() {
    let (host, _, view) = shown(board(vec![card("a", Column::Mine)]));
    let mut gone = working_server("m1");
    gone.online = false;
    host.working_servers(&[gone]);
    Kanban::changed("machines".into(), None);
    assert_eq!(host.invalidated().last().unwrap(), view.instance());
    assert_eq!(
        told(&view),
        ["オフラインの working server があります | m1-name の repo のカードは、つながるまで出しません。"]
    );
    // The board stays, empty, rather than asking to choose repositories.
    assert!(columns(&view).is_empty());
    let read = calls(&host, "cards");
    host.advance(300 * SECOND);
    assert_eq!(calls(&host, "cards"), read);
    host.working_servers(&[working_server("m1")]);
    Kanban::changed("machines".into(), None);
    view.render();
    host.run_tasks();
    assert_eq!(calls(&host, "cards"), read + 1);
    assert!(told(&view).is_empty());
    assert_eq!(columns(&view)[0].1, ["a"]);
}

#[test]
fn the_headings_are_above_the_board_named_by_their_repositories_when_there_are_several() {
    let heading = |label: &str, active| Heading {
        label: label.into(),
        text: Some("feat/5-x".into()),
        at: Some(5.0),
        active,
        detail: None,
    };
    let of = |repo: &str, headings: Vec<Heading>, error: Option<&str>| RepoHeadings {
        repo: repo.into(),
        path: format!("/{repo}"),
        plugin: "stacks".into(),
        headings,
        error: error.map(Into::into),
    };
    let cards = Cards {
        headings: vec![
            of("o/a", vec![heading("dev1", false), heading("dev2", true)], None),
            of("o/b", Vec::new(), Some("headings が失敗しました：boom")),
        ],
        ..board(Vec::new())
    };
    let (_, _, view) = shown(cards);
    let said = page(&view);
    // One that goes on now does not say since when.
    let expected = [
        "a",
        "dev1 feat/5-x",
        "at 5",
        "a",
        "dev2 feat/5-x",
        "b",
        "見出しを出せませんでした（stacks）",
    ];
    assert_eq!(said[..expected.len()], texts(&expected));
}

#[test]
fn before_anything_is_read_the_page_says_so_and_without_repositories_asks_for_some() {
    let (host, _) = hub(&[("m1", Cards::default())]);
    let view = host.view::<Views>(ViewContext {
        id: "board".into(),
        ..ViewContext::default()
    });
    assert_eq!(view.render().header.unwrap().subtitle.as_deref(), Some("読み込み中…"));
    assert_eq!(page(&view), ["working server からカンバンを読み込んでいます…"]);
    host.run_tasks();
    assert_eq!(page(&view)[0], "表示するリポジトリを選んでください");
    assert_eq!(
        view.render().header.unwrap().subtitle.as_deref(),
        Some("0 個の repo・0 枚のカード")
    );
}

// ---- 12: when it is read ----

#[test]
fn the_board_is_read_every_minute_while_one_is_seen_once_for_all_the_views() {
    let (host, daemons, one) = shown(board(Vec::new()));
    let two = open(&host);
    let begun = calls(&host, "cards");
    host.advance(60 * SECOND);
    assert_eq!(calls(&host, "cards"), begun + 1);
    // The version of the board plugins, every 5 seconds.
    let asked = calls(&host, "plugins");
    host.advance(30 * SECOND);
    assert_eq!(calls(&host, "plugins"), asked + 6);

    let see = |on: bool| [&one, &two].iter().for_each(|v| v.change(|c| c.app.visible = on));
    see(false);
    let begun = (calls(&host, "cards"), calls(&host, "plugins"));
    host.advance(600 * SECOND);
    assert_eq!((calls(&host, "cards"), calls(&host, "plugins")), begun);
    see(true);
    host.run_tasks();
    assert_eq!(calls(&host, "cards"), begun.0 + 1);

    // Every 2 seconds while the working server reads.
    daemons.board(
        "m1",
        &Cards {
            checking: true,
            ..board(Vec::new())
        },
    );
    host.advance(60 * SECOND);
    let begun = calls(&host, "cards");
    host.advance(10 * SECOND);
    assert_eq!(calls(&host, "cards"), begun + 5);
}

#[test]
fn the_board_is_read_at_once_when_a_board_plugin_was_saved_or_a_session_changed_its_status_and_not_for_its_name() {
    let a = with_session(card("a", Column::Mine), "s1", "idle", true);
    let (host, daemons) = hub(&[("m1", board(vec![a]))]);
    host.sessions(&[session("m1", "s1", "前", 1)]);
    let view = open(&host);
    let change = |s: Session| {
        host.sessions(&[s]);
        let before = (calls(&host, "cards"), host.invalidated().len());
        // Many at once are looked at once.
        for _ in 0..5 {
            Kanban::changed("sessions".into(), None);
        }
        host.advance(SECOND);
        (calls(&host, "cards") - before.0, host.invalidated().len() - before.1)
    };
    change(session("m1", "s1", "前", 1));
    // Its tokens or its latest activity, which show nowhere.
    assert_eq!(change(session("m1", "s1", "前", 2)), (0, 0));
    assert_eq!(change(session("m1", "s1", "後", 2)), (0, 1));
    assert!(card_says(&view, "a").contains(&"後".into()));
    let busy = Session {
        status: "busy".into(),
        ..session("m1", "s1", "後", 2)
    };
    assert_eq!(change(busy).0, 1);

    let before = calls(&host, "cards");
    let saved = Cards {
        version: "v2".into(),
        ..board(Vec::new())
    };
    daemons.board("m1", &saved);
    host.advance(5 * SECOND);
    assert_eq!(calls(&host, "cards"), before + 1);
}

#[test]
fn the_repositories_are_read_again_when_the_person_asks_and_an_old_reading_is_told() {
    let (host, daemons, view) = shown(board(vec![card("a", Column::Mine)]));
    let header = |view: &FakeView<Views>| {
        let tree = view.render();
        let actions = tree.header.clone().unwrap().actions;
        actions.into_iter().flat_map(|a| said(&tree, a)).collect::<Vec<_>>()
    };
    assert_eq!(header(&view), ["12:04 更新", "今すぐ見直す"]);
    press(&view, "今すぐ見直す");
    assert_eq!(header(&view)[1], "見直し中…");
    host.run_tasks();
    let last: Vec<String> = host
        .daemon_calls()
        .into_iter()
        .rev()
        .take(2)
        .map(|c| c.method)
        .collect();
    assert_eq!(last, ["cards", "refresh"]);
    assert_eq!(header(&view)[1], "今すぐ見直す");

    daemons.give("m1", "refresh", Err("つながりません。".into()));
    press(&view, "今すぐ見直す");
    host.run_tasks();
    let failed = "カンバンを読み込めなかった working server があります | m1-name：つながりません。";
    assert_eq!(told(&view), [failed]);
    // What was read before stays.
    assert_eq!(columns(&view)[0].1, ["a"]);

    // The daemon part answers, but read nothing since.
    host.advance(301 * SECOND);
    assert_eq!(header(&view)[0], "12:04 から更新されていない");
}

// ---- 13: the cards that moved ----

#[test]
fn the_cards_the_last_reading_moved_are_counted_and_say_where_they_were() {
    let read = |at: u64, cards: Vec<Card>| Cards {
        updated_at: Some(NOW + at),
        ..board(cards)
    };
    let cards = |a, b| vec![card("a", a), card("b", b)];
    let (host, daemons, view) = shown(read(0, cards(Column::Mine, Column::Mine)));
    assert!(told(&view).is_empty());
    daemons.board("m1", &read(1, cards(Column::Github, Column::Mine)));
    host.advance(60 * SECOND);
    assert_eq!(told(&view), ["1 枚のカードの列が変わりました。"]);
    assert!(card_says(&view, "a").contains(&"自分の番から".into()));
    assert!(!card_says(&view, "b").contains(&"自分の番から".into()));
    let tree = view.render();
    let frame = |label: &str| match &tree.nodes[node_of(&tree, &format!("m1/o/r:/r/{label}")) as usize].part {
        Part::Card(c) => Some(c.tone),
        _ => None,
    };
    assert_eq!((frame("a"), frame("b")), (Some(Tone::Accent), None));
    // The person closes it, here.
    let other = open(&host);
    let close = tree.nodes.iter().find_map(|n| match &n.part {
        Part::Button(b) if b.tooltip.as_deref() == Some("閉じる") => Some(b.press.clone()),
        _ => None,
    });
    let Some(Press::Action(close)) = close else {
        panic!("a button")
    };
    view.handle(action(close)).unwrap();
    assert!(told(&view).is_empty() && !told(&other).is_empty());
    assert!(!card_says(&view, "a").contains(&"自分の番から".into()));

    // The next reading tells anew; one that moved nothing tells nothing.
    daemons.board("m1", &read(2, cards(Column::Done, Column::Done)));
    host.advance(60 * SECOND);
    assert_eq!(told(&view), ["2 枚のカードの列が変わりました。"]);
    daemons.board("m1", &read(3, cards(Column::Done, Column::Done)));
    host.advance(60 * SECOND);
    assert!(told(&view).is_empty());
}
