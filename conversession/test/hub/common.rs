// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use gasho_plugin::PluginError;
use gasho_plugin::daemons::{Agent, AgentModel, DaemonCall, WorkingServer};
use gasho_plugin::testing::{FakeHost, FakeView};
use gasho_plugin::tree::{EventValue, FieldValue, Part, Press, Target, UiEvent, WitTree, action, children};
use gasho_plugin::view::{MachineInfo, ViewContext};
use gasho_plugin_conversession::HubView;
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

    pub fn meetings(&self, machine: &str, meetings: &[Value]) {
        self.list(machine, meetings, None);
    }

    pub fn list(&self, machine: &str, meetings: &[Value], active: Option<&str>) {
        let list = json!({ "meetings": meetings, "activeMeetingId": active });
        self.set(machine, "list", Ok(list));
    }
}

pub fn model(id: &str, name: &str, efforts: &[&str]) -> AgentModel {
    AgentModel {
        id: id.into(),
        name: name.into(),
        efforts: efforts.iter().map(|e| (*e).into()).collect(),
        default_effort: None,
    }
}

pub fn agent(id: &str, status: &str, models: &[AgentModel]) -> Agent {
    Agent {
        id: id.into(),
        status: status.into(),
        can_launch: true,
        models: models.to_vec(),
        ..Agent::default()
    }
}

/// A working server with Claude Code, Codex and Antigravity.
pub fn server(id: &str, name: &str) -> WorkingServer {
    WorkingServer {
        machine: MachineInfo {
            id: id.into(),
            name: name.into(),
        },
        online: true,
        plugin_version: Some("1.1.0".into()),
        agents: vec![
            agent(
                "claude",
                "available",
                &[
                    model("opus", "Opus 5.5", &[]),
                    model("sonnet", "Sonnet 5.5", &[]),
                    model("haiku", "Haiku 5.5", &[]),
                ],
            ),
            agent(
                "codex",
                "available",
                &[model("gpt-5.4", "GPT-5.4", &["low", "medium", "high", "xhigh"])],
            ),
            agent(
                "antigravity",
                "available",
                &[model("gemini-3", "Gemini 3", &["low", "high"])],
            ),
        ],
        profiles: Vec::new(),
    }
}

pub fn studio() -> WorkingServer {
    server("m1", "studio")
}

pub fn laptop() -> WorkingServer {
    server("m2", "laptop")
}

/// A meeting that is finished, and was last changed `ago` milliseconds ago.
pub fn meeting(id: &str, topic: &str, ago: i64) -> Value {
    json!({
        "id": id, "topic": topic, "createdAt": NOW as i64 - ago - MINUTE, "updatedAt": NOW as i64 - ago,
        "finishedAt": NOW as i64 - ago, "status": "finished", "paused": false, "durationMinutes": 15,
        "elapsedMs": 120_000, "runningSince": null, "aiTurnCount": 3, "maxTurns": 80, "participantCount": 2,
        "entryCount": 3
    })
}

pub fn going_on(mut meeting: Value, paused: bool) -> Value {
    meeting["status"] = "discussing".into();
    meeting["paused"] = paused.into();
    meeting["finishedAt"] = Value::Null;
    meeting
}

pub fn ai(seq: i64, who: &str, speech: &str) -> Value {
    json!({
        "seq": seq, "at": NOW, "kind": "ai", "participantId": who, "stage": "discussing", "phase": "early",
        "speech": speech, "monologue": null
    })
}

pub fn participant(id: &str, name: &str, color: i64, turns: i64) -> Value {
    json!({
        "id": id, "agent": "claude", "model": "opus", "modelLabel": "Opus 5.5", "effort": "medium", "name": name,
        "colorIndex": color, "status": "active", "consecutiveFailures": 0, "turnCount": turns, "researching": null
    })
}

/// What `get` and the methods that change a meeting give, with `other` in place of what it has: one that began five
/// minutes ago, of a quarter of an hour.
pub fn told(other: Value) -> Value {
    let mut told = json!({
        "id": "a", "topic": "相談", "createdAt": NOW, "updatedAt": NOW, "durationMinutes": 15, "maxTurns": 80,
        "participants": [participant("p1", "Opus", 0, 2), participant("p2", "Codex", 1, 1)],
        "router": {}, "minutesWriter": {}, "status": "discussing", "phase": "early", "elapsedMs": 60_000,
        "runningSince": NOW as i64 - 4 * MINUTE, "aiTurnCount": 3, "maxResearch": 5, "researchCount": 0,
        "manualPaused": false, "handRaised": null, "paused": false, "wrapUpRequested": false,
        "speakingParticipantIds": [], "generatingMinutes": false, "lastSeq": 1, "entries": [ai(1, "p1", "はじめに")]
    });
    for (name, value) in other.as_object().unwrap() {
        told[name] = value.clone();
    }
    told
}

pub fn new_host(servers: &[WorkingServer]) -> (FakeHost, Answers) {
    let (host, answers) = (FakeHost::new(), Answers::default());
    let given = answers.clone();
    host.now(NOW).working_servers(servers).on_daemon_call(move |call| {
        let key = (call.machine.clone(), call.method.clone());
        let answer = given.0.borrow().get(&key).cloned();
        let answer = answer.unwrap_or_else(|| match &*call.method {
            "list" => Ok(json!({ "meetings": [], "activeMeetingId": null })),
            "models" => Ok(json!({ "codex": [] })),
            "repositories" => Ok(json!({ "repositories": [] })),
            "get" => Ok(told(json!({}))),
            other => panic!("{other} is not answered"),
        });
        answer.map(|v| v.to_string())
    });
    (host, answers)
}

pub type Page = FakeView<HubView>;

pub fn context(slot: &str, params: &[(&str, &str)]) -> ViewContext {
    ViewContext {
        slot: slot.into(),
        id: "conversession".into(),
        params: params_of(params),
        ..ViewContext::default()
    }
}

pub fn params_of(params: &[(&str, &str)]) -> Vec<(String, String)> {
    params.iter().map(|(n, v)| ((*n).into(), (*v).into())).collect()
}

/// The page, once what it reads was read.
pub fn page(host: &FakeHost, params: &[(&str, &str)]) -> Page {
    let page: Page = host.view(context("page", params));
    page.render();
    host.run_tasks();
    page.render();
    host.run_tasks();
    page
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

/// The list of meetings: the days, and the meetings under each.
pub fn listed(tree: &WitTree) -> Vec<(&str, Vec<&str>)> {
    let mut out: Vec<(&str, Vec<&str>)> = Vec::new();
    for part in parts(tree) {
        match part {
            Part::Section(s) => out.push((&s.title, Vec::new())),
            Part::Row(r) => out.last_mut().expect("a day").1.push(&r.title),
            _ => {}
        }
    }
    out.retain(|(_, meetings)| !meetings.is_empty());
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
        Press::Open(Target::Page(p)) if p.id == "conversession" => p.params.clone(),
        other => panic!("{other:?} opens no page"),
    }
}

/// The select read out as `label`: its key, and the select.
pub fn select<'t>(tree: &'t WitTree, label: &str) -> (&'t str, &'t gasho_plugin::tree::Select) {
    let found = tree.nodes.iter().find_map(|n| match &n.part {
        Part::Select(s) if s.label == label => Some((n.key.as_deref().unwrap_or_default(), s)),
        _ => None,
    });
    found.unwrap_or_else(|| panic!("no select {label}"))
}

/// The labels of the options that can be picked.
pub fn options(select: &gasho_plugin::tree::Select) -> Vec<&str> {
    let can = select.options.iter().filter(|o| !o.disabled);
    can.map(|o| &*o.label).collect()
}

pub fn pick(page: &Page, label: &str, option: &str) {
    let tree = page.render();
    let (key, select) = select(&tree, label);
    let option = select.options.iter().find(|o| o.label == option);
    let option = option.unwrap_or_else(|| panic!("{label} has no such option"));
    assert!(!option.disabled);
    let event = UiEvent {
        key: Some(key.into()),
        value: EventValue::Text(option.value.clone()),
        ..action(select.on_change.clone().unwrap())
    };
    page.handle(event).unwrap();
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

/// Stops typing in a field.
pub fn type_in(page: &Page, field: &str, text: &str) {
    let event = |name: &str, value| UiEvent {
        key: Some(field.into()),
        value,
        ..action(name)
    };
    if field == "topic" {
        page.handle(event("topic-edited", EventValue::Flag(!text.is_empty())))
            .unwrap();
    }
    page.handle(event(field, EventValue::Text(text.into()))).unwrap();
}

pub fn field<'t>(tree: &'t WitTree, name: &str) -> &'t gasho_plugin::tree::Field {
    let found = parts(tree).into_iter().find_map(|p| match p {
        Part::Field(f) if f.name == name => Some(f),
        _ => None,
    });
    found.unwrap_or_else(|| panic!("no field {name}"))
}

pub fn form(tree: &WitTree) -> &gasho_plugin::tree::Form {
    let found = parts(tree).into_iter().find_map(|p| match p {
        Part::Form(f) => Some(f),
        _ => None,
    });
    found.expect("the form of a new meeting")
}

pub fn can_start(page: &Page) -> bool {
    !form(&page.render()).submits[0].disabled
}

/// The form as it is sent with these texts: the selects have what they show.
pub fn sent(page: &Page, topic: &str, minutes: &str, turns: &str) -> UiEvent {
    let tree = page.render();
    let text = |name: &str, text: &str| (name.to_owned(), FieldValue::Text(text.into()));
    let mut fields = vec![text("topic", topic), text("minutes", minutes), text("turns", turns)];
    fields.extend(parts(&tree).into_iter().filter_map(|p| match p {
        Part::Select(s) => Some(text(&s.name, &s.value)),
        _ => None,
    }));
    UiEvent {
        value: EventValue::Form(fields),
        ..action(form(&tree).submits[0].action.clone())
    }
}
