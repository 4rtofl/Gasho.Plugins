// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The Gasho server with working servers whose daemon parts answer what a test gives, and what a view says, for the tests
//! of the hub part.
#![allow(dead_code, unused_imports)]

pub use std::cell::RefCell;
pub use std::collections::BTreeMap;
pub use std::rc::Rc;
pub use std::time::Duration;

pub use gasho_plugin::PluginError;
pub use gasho_plugin::daemons::{Agent, WorkingServer};
pub use gasho_plugin::hub::HubPlugin;
pub use gasho_plugin::testing::{FakeHost, FakeView};
pub use gasho_plugin::tree::{
    EventValue, FieldValue, MenuEntry, Part, Press, SubmitOn, Target, Tone, UiEvent, WitTree, action, children, to_json,
};
pub use gasho_plugin::view::{MachineInfo, Notice, NoticeTone, ScreenAction, Session, ViewContext};
pub use gasho_plugin_kanban::Kanban;
pub use gasho_plugin_kanban::card::{
    Action, Blocked, Card, CardPr, CardSession, Cards, Chat, ChatState, Column, Desk, Heading, Mark, Problem, Reason,
    RepoError, RepoHeadings, StateCard, Watched,
};
pub use gasho_plugin_kanban::hub::Views;
pub use serde_json::{Value, json};

/// 2026-12-24T03:04:05Z: 12:04 in Japan.
pub const NOW: u64 = 1_798_081_445_000;
pub const SECOND: Duration = Duration::from_secs(1);

// ---- what the working servers answer ----

pub fn card(label: &str, column: Column) -> Card {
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

pub fn with_pr(mut card: Card, number: u64, state: &str, updated_at: &str) -> Card {
    card.state.pr = Some(CardPr {
        number,
        url: format!("https://github.com/o/r/pull/{number}"),
        state: state.into(),
        draft: false,
    });
    card.state.updated_at = (!updated_at.is_empty()).then(|| updated_at.into());
    card
}

pub fn with_session(mut card: Card, id: &str, status: &str, managed: bool) -> Card {
    card.state.sessions.push(CardSession {
        session_id: id.into(),
        status: status.into(),
        managed,
    });
    card
}

pub fn with_actions(mut card: Card, names: &[&str]) -> Card {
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

pub fn board(cards: Vec<Card>) -> Cards {
    Cards {
        watched: vec!["/r/main".into()],
        read: vec!["/r/main".into()],
        cards,
        version: "v1".into(),
        updated_at: Some(NOW),
        ..Cards::default()
    }
}

pub fn session(machine: &str, id: &str, name: &str, at: u64) -> Session {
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

pub fn working_server(id: &str) -> WorkingServer {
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

pub type Answer = Result<Value, String>;

/// The daemon parts: by the working server and the method.
#[derive(Clone, Default)]
pub struct Daemons(pub Rc<RefCell<BTreeMap<(String, String), Answer>>>);

impl Daemons {
    pub fn give(&self, server: &str, method: &str, answer: Answer) {
        self.0.borrow_mut().insert((server.into(), method.into()), answer);
    }

    pub fn board(&self, server: &str, cards: &Cards) {
        let watched = cards.watched.iter().map(|path| Watched {
            path: path.clone(),
            repo: Some("o/r".into()),
            plugin: None,
        });
        let desk = Desk {
            dir: "/data/kanban/plugins".into(),
            version: cards.version.clone(),
            problems: cards.problems.clone(),
            watched: watched.collect(),
            working: cards.working.clone(),
            ..Desk::default()
        };
        self.desk(server, &desk);
        self.give(server, "cards", Ok(json!(cards)));
    }

    pub fn desk(&self, server: &str, desk: &Desk) {
        self.give(server, "desk", Ok(json!(desk)));
    }
}

/// The Gasho server with these boards, by their working servers.
pub fn hub(boards: &[(&str, Cards)]) -> (FakeHost, Daemons) {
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
    // Gasho refuses a method that the manifest does not name.
    let manifest: Value = serde_json::from_str(include_str!("../../gasho-plugin.json")).unwrap();
    host.on_daemon_call(move |call| {
        assert!(
            manifest["methods"][&call.method].is_object(),
            "{} is no method",
            call.method
        );
        let answers = all.0.borrow();
        let answer = answers.get(&(call.machine.clone(), call.method.clone()));
        match answer.unwrap_or_else(|| panic!("no answer for {call:?}")) {
            Ok(v) => Ok(v.to_string()),
            Err(why) => Err(PluginError::user(why)),
        }
    });
    (host, daemons)
}

pub fn open(host: &FakeHost) -> FakeView<Views> {
    open_on(host, false)
}

pub fn open_on(host: &FakeHost, narrow: bool) -> FakeView<Views> {
    show(host, "page", "board", &[], narrow)
}

/// A panel of the page, with its params.
pub fn panel(host: &FakeHost, id: &str, params: &[(&str, &str)]) -> FakeView<Views> {
    show(host, "page-panel", id, params, false)
}

pub fn show(host: &FakeHost, slot: &str, id: &str, params: &[(&str, &str)], narrow: bool) -> FakeView<Views> {
    let mut context = ViewContext {
        slot: slot.into(),
        id: id.into(),
        params: params.iter().map(|(n, v)| ((*n).into(), (*v).into())).collect(),
        ..ViewContext::default()
    };
    context.app.narrow = narrow;
    let view = host.view(context);
    host.run_tasks();
    view
}

pub fn shown(cards: Cards) -> (FakeHost, Daemons, FakeView<Views>) {
    let (host, daemons) = hub(&[("m1", cards)]);
    let view = open(&host);
    (host, daemons, view)
}

/// How many times `method` was called.
pub fn calls(host: &FakeHost, method: &str) -> usize {
    host.daemon_calls().iter().filter(|c| c.method == method).count()
}

// ---- what the page shows ----

/// What a node and those in it say, in order.
pub fn said(tree: &WitTree, node: u32) -> Vec<String> {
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
        Part::Section(p) => out.push(p.title.clone()),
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

pub fn root(tree: &WitTree) -> u32 {
    u32::try_from(tree.nodes.len()).unwrap() - 1
}

pub fn page(view: &FakeView<Views>) -> Vec<String> {
    let tree = view.render();
    said(&tree, root(&tree))
}

/// What stands above the board: the callouts, "title | body".
pub fn told(view: &FakeView<Views>) -> Vec<String> {
    let tree = view.render();
    let callouts = tree.nodes.iter().filter_map(|n| match &n.part {
        Part::Callout(p) => {
            let title = p.title.as_ref().map(|t| format!("{t} | ")).unwrap_or_default();
            let rows = p.children.iter().filter_map(|c| match &tree.nodes[*c as usize].part {
                Part::Row(r) => Some(r.title.clone()),
                _ => None,
            });
            let body = p.body.clone().into_iter().chain(rows).collect::<Vec<_>>();
            Some(title + &body.join("\n"))
        }
        _ => None,
    });
    callouts.collect()
}

/// The cards of each column that has some, by their names.
pub fn columns(view: &FakeView<Views>) -> Vec<(String, Vec<String>)> {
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

pub fn node_of(tree: &WitTree, key: &str) -> u32 {
    let at = tree.nodes.iter().position(|n| n.key.as_deref() == Some(key));
    u32::try_from(at.unwrap_or_else(|| panic!("no node {key}"))).unwrap()
}

pub fn card_says(view: &FakeView<Views>, label: &str) -> Vec<String> {
    let tree = view.render();
    said(&tree, node_of(&tree, &format!("m1/o/r:/r/{label}")))
}

/// The params a panel was opened or left with last.
pub fn params(view: &FakeView<Views>) -> Vec<(String, String)> {
    let of = |a: ScreenAction| match a {
        ScreenAction::OpenPanel { params, .. } | ScreenAction::ReplacePanel { params, .. } => Some(params),
        _ => None,
    };
    view.screen_actions().into_iter().rev().find_map(of).unwrap()
}

/// Opens the menu of a card, and gives its node.
pub fn open_menu(view: &FakeView<Views>, label: &str) -> (WitTree, u32) {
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
pub fn buttons(tree: &WitTree, node: u32) -> Vec<(String, Press, bool)> {
    let part = &tree.nodes[node as usize].part;
    let mut out = Vec::new();
    if let Part::Button(p) = part {
        out.push((p.label.clone(), p.press.clone(), !p.disabled));
    }
    out.extend(children(part).into_iter().flat_map(|c| buttons(tree, c)));
    out
}

pub fn press_in(tree: &WitTree, node: u32, label: &str) -> UiEvent {
    let all = buttons(tree, node);
    let found = all.iter().find(|(l, ..)| l == label);
    match found.unwrap_or_else(|| panic!("no button {label}: {all:?}")) {
        (_, Press::Action(a), true) => action(a.clone()),
        other => panic!("{other:?}"),
    }
}

/// Picks an entry of a card's menu.
pub fn pick(view: &FakeView<Views>, label: &str, entry: &str) {
    let (tree, menu) = open_menu(view, label);
    view.handle(press_in(&tree, menu, entry)).unwrap();
}

pub fn press(view: &FakeView<Views>, label: &str) {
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

pub fn dialog(view: &FakeView<Views>) -> Option<(WitTree, u32)> {
    let tree = view.render();
    let at = tree.nodes.iter().position(|n| matches!(n.part, Part::Dialog(_)))?;
    Some((tree, u32::try_from(at).unwrap()))
}

pub fn notices(view: &FakeView<Views>) -> Vec<(String, Notice)> {
    let of = |a: ScreenAction| match a {
        ScreenAction::Notify { message, notice } => Some((message, notice)),
        ScreenAction::Toast(message) => Some((message, Notice::default())),
        _ => None,
    };
    view.screen_actions().into_iter().filter_map(of).collect()
}

pub fn opened_sessions(view: &FakeView<Views>) -> Vec<String> {
    let of = |a: ScreenAction| match a {
        ScreenAction::OpenSession { session_id, .. } => Some(session_id),
        _ => None,
    };
    view.screen_actions().into_iter().filter_map(of).collect()
}

pub fn texts(all: &[&str]) -> Vec<String> {
    all.iter().map(|t| (*t).into()).collect()
}
