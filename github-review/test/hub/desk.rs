// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The review page and the panel on a fake host, with a daemon part that answers what a test puts there.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use gasho_plugin::PluginError;
use gasho_plugin::daemons::{Agent, WorkingServer};
use gasho_plugin::hub::{Call, HubPlugin};
use gasho_plugin::testing::{FakeHost, FakeView, block_on};
use gasho_plugin::tree::{EventValue, Press, Target, UiEvent, WitTree, action};
use gasho_plugin::view::{MachineInfo, NoticeTone, ScreenAction, Session, ViewContext};
use gasho_plugin_github_review::hub::{Hub, Views};
use serde_json::{Value, json};

use crate::drawn::all;

pub const SHA: &str = "0123456789abcdef0123456789abcdef01234567";
/// The folder of the review worktree of #7.
pub const DIR: &str = "/work/review-app-7";

type Answers = Rc<RefCell<BTreeMap<String, Vec<Result<Value, String>>>>>;

pub struct Desk {
    pub host: FakeHost,
    /// What the daemon part answers, by method: one after another, the last one from then on.
    answers: Answers,
}

/// Runs `f` by itself: what the hub part keeps (its lists, its questions, what was asked) goes by the thread, and a second
/// desk of a test would find what the first left.
pub fn apart<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| s.spawn(f).join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
}

pub fn with(mut a: Value, b: Value) -> Value {
    a.as_object_mut().unwrap().extend(b.as_object().unwrap().clone());
    a
}

pub fn url(number: u32) -> String {
    format!("https://github.com/4rtofl/app/pull/{number}")
}

/// A pull request without a worktree.
pub fn pr(number: u32) -> Value {
    json!({
        "repo": "4rtofl/app", "number": number, "title": format!("直す {number}"), "url": url(number), "state": "open",
        "author": "octocat", "createdAt": "2026-11-17T12:00:00Z", "branch": format!("fix/{number}"), "head": SHA,
        "place": { "primary": "/work/app" },
    })
}

/// #7 with its review worktree, and what `over` has of it.
pub fn placed(over: Value) -> Value {
    let worktree = json!({ "path": DIR, "branch": "fix/7", "review": true });
    with(
        pr(7),
        with(
            json!({ "place": { "primary": "/work/app", "worktree": worktree } }),
            over,
        ),
    )
}

/// The verdict of the head now, as a field of a pull request.
pub fn verdict(verdict: &str) -> Value {
    json!({ "mark": { "verdict": verdict, "sha": SHA, "url": format!("{}#c", url(7)), "at": "2026-11-18T10:00:00Z" } })
}

pub fn server(id: &str, can_launch: bool) -> WorkingServer {
    WorkingServer {
        machine: MachineInfo {
            id: id.into(),
            name: format!("{id} の名前"),
        },
        online: true,
        plugin_version: Some("1.44.0".into()),
        agents: vec![Agent {
            id: "claude".into(),
            can_launch,
            ..Agent::default()
        }],
        ..WorkingServer::default()
    }
}

pub fn session(id: &str) -> Session {
    Session {
        id: id.into(),
        machine: "m1".into(),
        cwd: DIR.into(),
        managed: true,
        status: "idle".into(),
        ..Session::default()
    }
}

impl Desk {
    /// On one working server, m1, whose list holds `prs` in the upper part.
    pub fn new(prs: Vec<Value>) -> Self {
        let host = FakeHost::new();
        host.now(1_795_143_600_000).working_servers(&[server("m1", true)]);
        let templates = json!([{ "name": "レビュー", "body": "\n #{number} を見て \nよく" }, { "name": "速く 見る", "body": "速く" }]);
        host.settings(json!({ "templates": templates.to_string() }));
        let answers: Answers = Rc::default();
        let given = Rc::clone(&answers);
        host.on_daemon_call(move |call| {
            let mut given = given.borrow_mut();
            let all = given.get_mut(&call.method).unwrap_or_else(|| panic!("{}", call.method));
            let answer = if all.len() > 1 { all.remove(0) } else { all[0].clone() };
            answer.map(|v| v.to_string()).map_err(PluginError::User)
        });
        let desk = Self { host, answers };
        desk.lists(prs);
        desk.gives("create", json!({ "path": DIR, "created": true, "branch": "fix/7" }));
        desk.gives("start", json!({ "sessionId": "new", "path": DIR, "trusted": false }));
        desk.gives("review", json!({ "queued": false }));
        desk.gives("ask", json!({ "queued": false }));
        desk.gives("mergeOptions", json!({ "method": "squash", "deleteBranch": true }));
        desk
    }

    pub fn lists(&self, prs: Vec<Value>) {
        self.gives("list", json!({ "watched": ["/work/app"], "requested": prs }));
    }

    pub fn gives(&self, method: &str, answer: Value) {
        self.answers(method, vec![Ok(answer)]);
    }

    pub fn fails(&self, method: &str, why: &str) {
        self.answers(method, vec![Err(why.into())]);
    }

    pub fn answers(&self, method: &str, all: Vec<Result<Value, String>>) {
        self.answers.borrow_mut().insert(method.into(), all);
    }

    fn view(&self, slot: &str, id: &str, params: &[(&str, &str)]) -> Shows {
        let view = self.host.view(ViewContext {
            slot: slot.into(),
            id: id.into(),
            params: params.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect(),
            ..ViewContext::default()
        });
        self.host.run_tasks();
        Shows {
            host: self.host.clone(),
            view,
        }
    }

    pub fn page(&self) -> Shows {
        self.view("page", "review", &[])
    }

    /// The panel of #7.
    pub fn panel(&self) -> Shows {
        self.view("page-panel", "pr", &[("repo", "4rtofl/app"), ("number", "7")])
    }

    pub fn sessions(&self, sessions: &[Session]) {
        self.host.sessions(sessions);
        Hub::changed("sessions".into(), None);
        self.host.run_tasks();
    }

    /// What was asked of the daemon part with this method.
    pub fn calls(&self, method: &str) -> Vec<Value> {
        let calls = self.host.daemon_calls().into_iter().filter(|c| c.method == method);
        calls.map(|c| serde_json::from_str(&c.params).unwrap()).collect()
    }

    /// The methods called of the daemon part, but for those that only read what a screen shows.
    pub fn methods(&self) -> Vec<String> {
        let calls = self.host.daemon_calls().into_iter().map(|c| c.method);
        calls
            .filter(|m| !["list", "detail", "watched"].contains(&m.as_str()))
            .collect()
    }

    /// The daemon part of `machine` calls a method of the hub part.
    pub fn daemon_calls(&self, machine: &str, method: &str, params: Value) -> Result<String, PluginError> {
        let call = Call {
            kind: "write".into(),
            caller: "daemon".into(),
            machine: Some(machine.into()),
            session: None,
        };
        let out = block_on(Hub::call(method.into(), params.to_string(), call));
        self.host.run_tasks();
        out
    }
}

/// A view a person sees.
pub struct Shows {
    host: FakeHost,
    pub view: FakeView<Views>,
}

impl Shows {
    pub fn draw(&self) -> WitTree {
        let tree = self.view.render();
        // What drawing it found that it is to read.
        self.host.run_tasks();
        tree
    }

    pub fn send(&self, event: UiEvent) {
        self.view.handle(event).unwrap();
        self.host.run_tasks();
    }

    /// Presses the button, or the item of a menu, with this label: the last one there is, as a dialog is over the page.
    /// What it goes to by itself is given: a session's id.
    pub fn press(&self, label: &str) -> Option<String> {
        let tree = self.draw();
        let press = all(&tree)
            .presses(label)
            .pop()
            .unwrap_or_else(|| panic!("no {label} that can be pressed in {:?}", all(&tree).texts()))
            .clone();
        match press {
            Press::Action(name) => self.send(action(name)),
            Press::Open(Target::Session(s)) => return Some(s.session_id),
            other => panic!("{other:?}"),
        }
        None
    }

    pub fn tick(&self, name: &str, key: Option<&str>, on: bool) {
        self.send(UiEvent {
            key: key.map(Into::into),
            value: EventValue::Flag(on),
            ..action(name)
        });
    }

    /// The titles of its dialogs.
    pub fn dialogs(&self) -> Vec<String> {
        all(&self.draw()).dialogs().into_iter().map(Into::into).collect()
    }

    /// The notices it showed: each text, whether it is an error, and the label of its button.
    pub fn notices(&self) -> Vec<(String, bool, Option<String>)> {
        let of = |a: ScreenAction| match a {
            ScreenAction::Notify { message, notice } => Some((
                message,
                notice.tone == NoticeTone::Error,
                notice.action.map(|(label, _)| label),
            )),
            _ => None,
        };
        self.view.screen_actions().into_iter().filter_map(of).collect()
    }

    /// The text of its last notice.
    pub fn said(&self) -> String {
        self.notices().pop().map(|n| n.0).unwrap_or_default()
    }

    /// Presses the button of its last notice.
    pub fn press_notice(&self) {
        let of = |a: ScreenAction| match a {
            ScreenAction::Notify { notice, .. } => notice.action,
            _ => None,
        };
        let (_, name) = self
            .view
            .screen_actions()
            .into_iter()
            .filter_map(of)
            .next_back()
            .unwrap();
        self.send(action(name));
    }

    /// The sessions it was made to open.
    pub fn opened(&self) -> Vec<String> {
        let of = |a: ScreenAction| match a {
            ScreenAction::OpenSession { session_id, .. } => Some(session_id),
            _ => None,
        };
        self.view.screen_actions().into_iter().filter_map(of).collect()
    }
}
