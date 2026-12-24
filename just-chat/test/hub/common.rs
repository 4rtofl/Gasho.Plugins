// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::daemons::{Agent, DaemonCall, WorkingServer};
use gasho_plugin::hub::HubPlugin;
use gasho_plugin::testing::{FakeHost, FakeView};
use gasho_plugin::tree::{EventValue, FieldValue, Part, Press, Target, UiEvent, WitTree, action, children};
use gasho_plugin::view::{MachineInfo, Session, ViewContext};
use gasho_plugin_just_chat::{HubView, JustChatHub};
use serde_json::{Value, json};

/// 2026-12-24 12:00 in Japan.
pub const NOW: u64 = 1_798_081_200_000;
pub const MINUTE: i64 = 60_000;
pub const HOUR: i64 = 60 * MINUTE;

pub type Answer = Result<Value, PluginError>;

/// What the daemon parts answer, by working server and method.
#[derive(Clone, Default)]
pub struct Answers(Rc<RefCell<BTreeMap<(String, String), Answer>>>);

impl Answers {
    pub fn set(&self, machine: &str, method: &str, answer: Answer) {
        self.0.borrow_mut().insert((machine.into(), method.into()), answer);
    }

    pub fn chats(&self, machine: &str, chats: &[Value]) {
        self.set(machine, "list", Ok(json!({ "chats": chats })));
    }
}

pub fn seconds(n: u64) -> Duration {
    Duration::from_secs(n)
}

pub fn agent(id: &str, status: &str) -> Agent {
    Agent {
        id: id.into(),
        status: status.into(),
        can_launch: true,
        operations: vec!["chat".into()],
        ..Agent::default()
    }
}

/// A working server that starts chats of the three agents.
pub fn server(id: &str, name: &str) -> WorkingServer {
    WorkingServer {
        machine: MachineInfo {
            id: id.into(),
            name: name.into(),
        },
        online: true,
        plugin_version: Some("1.4.0".into()),
        agents: ["claude", "codex", "antigravity"].map(|a| agent(a, "available")).into(),
        profiles: vec!["chat".into()],
    }
}

pub fn studio() -> WorkingServer {
    server("m1", "studio")
}

pub fn laptop() -> WorkingServer {
    server("m2", "laptop")
}

/// A chat made `ago` milliseconds ago, as the daemon part answers it.
pub fn chat(id: &str, title: Option<&str>, session: Option<&str>, ago: i64) -> Value {
    let mut chat = json!({
        "id": id, "agent": "claude", "model": "opus", "createdAt": NOW as i64 - ago, "cwd": format!("/chats/{id}")
    });
    if let Some(title) = title {
        chat["title"] = title.into();
    }
    if let Some(session) = session {
        chat["sessionId"] = session.into();
    }
    chat
}

pub fn with(mut chat: Value, name: &str, value: impl Into<Value>) -> Value {
    chat[name] = value.into();
    chat
}

/// A session last used `ago` milliseconds ago.
pub fn session(machine: &str, id: &str, title: &str, ago: i64) -> Session {
    Session {
        id: id.into(),
        machine: machine.into(),
        title: Some(title.into()),
        last_activity_at: Some(NOW - ago as u64),
        profile: Some("chat".into()),
        ..Session::default()
    }
}

/// Gasho lists these from now on.
pub fn list_sessions(host: &FakeHost, sessions: &[Session]) {
    host.sessions(sessions);
    JustChatHub::changed("sessions".into(), None);
}

pub fn new_host(servers: &[WorkingServer]) -> (FakeHost, Answers) {
    let (host, answers) = (FakeHost::new(), Answers::default());
    let given = answers.clone();
    host.now(NOW).working_servers(servers).on_daemon_call(move |call| {
        let key = (call.machine.clone(), call.method.clone());
        let answer = given.0.borrow().get(&key).cloned();
        let answer = answer.unwrap_or_else(|| match &*call.method {
            "list" => Ok(json!({ "chats": [] })),
            other => panic!("{other} is not answered"),
        });
        answer.map(|v| v.to_string())
    });
    (host, answers)
}

pub type Page = FakeView<HubView>;

pub fn context(slot: &str, params: &[(&str, &str)]) -> ViewContext {
    let mut context = ViewContext {
        slot: slot.into(),
        id: "chat".into(),
        params: params_of(params),
        ..ViewContext::default()
    };
    context.app.utc_offset = 540;
    context
}

pub fn params_of(params: &[(&str, &str)]) -> Vec<(String, String)> {
    params.iter().map(|(n, v)| ((*n).into(), (*v).into())).collect()
}

/// The page, once what it reads was read.
pub fn page(host: &FakeHost, params: &[(&str, &str)]) -> Page {
    let page: Page = host.view(context("page", params));
    settle(host, &page);
    page
}

/// Draws the page until nothing is asked for any more.
pub fn settle(host: &FakeHost, page: &Page) {
    for _ in 0..3 {
        page.render();
        host.run_tasks();
    }
}

pub fn go(host: &FakeHost, page: &Page, params: &[(&str, &str)]) {
    page.change(|c| c.params = params_of(params));
    settle(host, page);
}

pub fn calls(host: &FakeHost, method: &str) -> Vec<DaemonCall> {
    let all = host.daemon_calls().into_iter();
    all.filter(|c| c.method == method).collect()
}

/// A node and all it holds, in the order they show.
pub fn below(tree: &WitTree, node: u32) -> Vec<u32> {
    let held = children(&tree.nodes[node as usize].part);
    let held = held.into_iter().flat_map(|c| below(tree, c));
    std::iter::once(node).chain(held).collect()
}

pub fn parts(tree: &WitTree) -> Vec<&Part> {
    let all = below(tree, tree.nodes.len() as u32 - 1).into_iter();
    all.map(|i| &tree.nodes[i as usize].part).collect()
}

pub fn title(tree: &WitTree) -> &str {
    tree.header.as_ref().map_or("", |h| &h.title)
}

/// The text of every text and callout.
pub fn texts(tree: &WitTree) -> Vec<&str> {
    let shown = parts(tree).into_iter();
    shown
        .filter_map(|p| match p {
            Part::Text(t) => Some(&*t.text),
            Part::Callout(c) => c.body.as_deref(),
            _ => None,
        })
        .collect()
}

/// The list of chats: the days, and the chats under each.
pub fn listed(tree: &WitTree) -> Vec<(&str, Vec<&str>)> {
    let mut out: Vec<(&str, Vec<&str>)> = Vec::new();
    for part in parts(tree) {
        match part {
            Part::Section(s) => out.push((&s.title, Vec::new())),
            Part::Row(r) => out.last_mut().expect("a day").1.push(&r.title),
            _ => {}
        }
    }
    out.retain(|(_, chats)| !chats.is_empty());
    out
}

pub fn button<'t>(tree: &'t WitTree, label: &str) -> &'t gasho_plugin::tree::Button {
    // Those of the head are in no other node.
    let found = tree.nodes.iter().find_map(|n| match &n.part {
        Part::Button(b) if b.label == label || b.tooltip.as_deref() == Some(label) => Some(b),
        _ => None,
    });
    found.unwrap_or_else(|| panic!("no button {label}"))
}

pub fn has_button(tree: &WitTree, label: &str) -> bool {
    let is = |p: &Part| matches!(p, Part::Button(b) if b.label == label);
    tree.nodes.iter().any(|n| is(&n.part))
}

/// The params of the page a press opens.
pub fn opens(press: &Press) -> Vec<(String, String)> {
    match press {
        Press::Open(Target::Page(p)) if p.id == "chat" => p.params.clone(),
        other => panic!("{other:?} opens no page"),
    }
}

pub fn press(page: &Page, label: &str) {
    let tree = page.render();
    let key = tree.nodes.iter().find_map(|n| match &n.part {
        Part::Button(b) if b.label == label || b.tooltip.as_deref() == Some(label) => Some((n.key.clone(), b.clone())),
        _ => None,
    });
    let (key, button) = key.unwrap_or_else(|| panic!("no button {label}"));
    assert!(!button.disabled, "{label} can be pressed");
    let Press::Action(name) = &button.press else {
        panic!("{label} is no action")
    };
    page.handle(UiEvent { key, ..action(name) }).unwrap();
}

/// The session whose conversation shows, with a chat box for it.
pub fn talks_with(tree: &WitTree) -> Option<(&str, &str)> {
    let of = |find: fn(&Part) -> Option<(&str, &str)>| parts(tree).into_iter().find_map(find);
    let said = of(|p| match p {
        Part::Transcript(t) => Some((&*t.machine, &*t.session_id)),
        _ => None,
    });
    let box_ = of(|p| match p {
        Part::MessageInput(i) => {
            assert!(i.pickers);
            Some((&*i.session.machine, &*i.session.session_id))
        }
        _ => None,
    });
    assert_eq!(said, box_);
    said
}

pub fn has_text(tree: &WitTree, text: &str) -> bool {
    texts(tree).contains(&text)
}

/// Sends the name typed in the form.
pub fn save_name(page: &Page, name: &str) -> Result<(), PluginError> {
    let tree = page.render();
    let form = parts(&tree).into_iter().find_map(|p| match p {
        Part::Form(f) => Some(f.submits[0].action.clone()),
        _ => None,
    });
    page.handle(UiEvent {
        value: EventValue::Form(vec![("title".into(), FieldValue::Text(name.into()))]),
        ..action(form.expect("the form of the name"))
    })
}
