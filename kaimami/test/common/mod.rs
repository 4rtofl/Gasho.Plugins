// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A fake gasho-daemon whose copies of sessions answer in time: a question that ends in a number is answered after that
//! many seconds, "<the session>: <the question>", and one that does not is answered at once.
#![allow(dead_code)]

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gasho_plugin::daemon::host;
use gasho_plugin::testing::{FakeHost, FakeView};
use gasho_plugin::time::sleep;
use gasho_plugin::tree::{EventValue, FieldValue, Part, UiEvent, WitTree, action, children};
use gasho_plugin::view::{Session, ViewContext};
use gasho_plugin_kaimami::Panel;

pub const STOPPED: &str = "覗くのを止めました。";
pub const WAITING: &str = "順番を待っています…";
pub const PEEKING: &str = "覗いています…";
/// What the panel says of an error that is not for the person.
pub const FAILED: &str = "処理に失敗しました。詳しくは、working server の gasho-daemon のログを見てください。";

pub fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

/// The time of this machine, which the files have too.
pub fn real_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64
}

/// The person's question of a prompt; "" when it has none.
pub fn question_of(prompt: &str) -> &str {
    let after = prompt.split_once("利用者の質問: ").map_or("", |(_, q)| q);
    after.rsplit_once('\n').map_or("", |(q, _)| q)
}

pub fn new_host() -> FakeHost {
    let host = FakeHost::new();
    host.now(real_now()).on_ask_copy(|call| {
        let question = question_of(&call.prompt).to_owned();
        let answer = format!("{}: {question}", call.id);
        let after = question.rsplit(' ').next().and_then(|n| n.parse().ok()).unwrap_or(0);
        Ok(Box::pin(async move {
            sleep(secs(after)).await;
            Ok(answer)
        }))
    });
    host
}

/// The session `id`, of Claude Code.
pub fn session(id: &str) -> Session {
    Session {
        id: id.into(),
        machine: "m1".into(),
        agent: "claude".into(),
        cwd: "/work/app".into(),
        name: Some("123-markdown-perf".into()),
        ..Session::default()
    }
}

pub fn panel_of(session: Session) -> ViewContext {
    ViewContext {
        slot: "session-panel".into(),
        id: "peek".into(),
        session: Some(session),
        ..ViewContext::default()
    }
}

/// The panel of a session, which has read the answers kept.
pub fn open(host: &FakeHost, session: Session) -> FakeView<Panel> {
    let view = host.view(panel_of(session));
    host.run_tasks();
    view
}

/// The form of the panel, sent with this question.
pub fn sent(question: &str) -> UiEvent {
    let fields = vec![("question".to_owned(), FieldValue::Text(question.into()))];
    UiEvent {
        value: EventValue::Form(fields),
        ..action("peek")
    }
}

/// Sends the form of the panel with this question.
pub fn ask(host: &FakeHost, view: &FakeView<Panel>, question: &str) {
    view.handle(sent(question)).unwrap();
    host.run_tasks();
}

/// × of the card `at`, the first for 0, pressed.
pub fn pressed_stop(view: &FakeView<Panel>, at: usize) -> UiEvent {
    let tree = view.render();
    let card = cards_of(&tree)[at];
    let button = below(&tree, card)
        .into_iter()
        .find(|i| matches!(&tree.nodes[*i as usize].part, Part::Button(b) if b.tooltip.as_deref() == Some("止める")));
    let button = &tree.nodes[button.expect("the card has ×") as usize];
    assert!(matches!(&button.part, Part::Button(b) if b.label.is_empty() && b.icon.as_deref() == Some("x")));
    UiEvent {
        key: button.key.clone(),
        ..action("stop")
    }
}

/// Presses × of the card `at`, the first for 0.
pub fn stop(host: &FakeHost, view: &FakeView<Panel>, at: usize) {
    view.handle(pressed_stop(view, at)).unwrap();
    host.run_tasks();
}

/// The node and all it holds, in the order they show.
pub fn below(tree: &WitTree, node: u32) -> Vec<u32> {
    let held = children(&tree.nodes[node as usize].part);
    let held = held.into_iter().flat_map(|c| below(tree, c));
    std::iter::once(node).chain(held).collect()
}

pub fn root(tree: &WitTree) -> u32 {
    tree.nodes.len() as u32 - 1
}

pub fn cards_of(tree: &WitTree) -> Vec<u32> {
    let all = below(tree, root(tree)).into_iter();
    all.filter(|i| matches!(tree.nodes[*i as usize].part, Part::Card(_)))
        .collect()
}

/// The words of the node and of all it holds.
pub fn words(tree: &WitTree, node: u32) -> Vec<String> {
    let of = |i: u32| match &tree.nodes[i as usize].part {
        Part::Text(t) => Some(t.text.clone()),
        Part::Markdown(m) => Some(m.text.clone()),
        Part::Progress(p) => p.label.clone(),
        _ => None,
    };
    below(tree, node).into_iter().filter_map(of).collect()
}

/// The words of each card, the first shown first: its question, when it was peeked at (of an answer), and the answer, why
/// there is none, or what it waits for.
pub fn cards(view: &FakeView<Panel>) -> Vec<Vec<String>> {
    let tree = view.render();
    cards_of(&tree).into_iter().map(|c| words(&tree, c)).collect()
}

/// A peek from a panel of its own, as from another tab.
pub struct Peek(FakeView<Panel>);

pub fn peek(host: &FakeHost, id: &str, question: &str) -> Peek {
    peek_of(host, session(id), question)
}

pub fn peek_of(host: &FakeHost, session: Session, question: &str) -> Peek {
    let view = open(host, session);
    ask(host, &view, question);
    Peek(view)
}

impl Peek {
    fn last(&self) -> String {
        cards(&self.0)[0].last().unwrap().clone()
    }

    /// It waits for its turn.
    pub fn is_queued(&self) -> bool {
        self.last() == WAITING
    }

    pub fn is_done(&self) -> bool {
        ![WAITING, PEEKING].contains(&&*self.last())
    }

    /// Its answer, or why there is none.
    pub fn said(&self) -> String {
        assert!(self.is_done(), "the peek is over");
        self.last()
    }

    /// When it was peeked at, as its card has it.
    pub fn at(&self) -> String {
        cards(&self.0)[0][1].clone()
    }

    /// Presses its ×.
    pub fn stop(&self, host: &FakeHost) {
        let before = cards(&self.0).len();
        stop(host, &self.0, 0);
        assert_eq!(cards(&self.0).len(), before - 1);
    }

    /// Closes its panel.
    pub fn close(self, host: &FakeHost) {
        drop(self);
        host.run_tasks();
    }
}

pub fn said(peek: &Peek) -> String {
    peek.said()
}

/// Which of the peeks wait for their turn.
pub fn queued(peeks: &[Peek]) -> Vec<usize> {
    (0..peeks.len()).filter(|n| peeks[*n].is_queued()).collect()
}

/// The questions asked so far, in order.
pub fn asked(host: &FakeHost) -> Vec<String> {
    let copies = host.copies();
    copies.iter().map(|c| question_of(&c.call.prompt).to_owned()).collect()
}

pub fn data(path: &str) -> PathBuf {
    PathBuf::from(host::data_dir()).join(path)
}

/// The names in a folder of the data-dir; none when it is not there.
pub fn listed(dir: &str) -> Vec<String> {
    let entries = std::fs::read_dir(data(dir)).into_iter().flatten();
    let mut names: Vec<String> = entries.map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

/// Says that a file or a folder was last written `age` before now.
pub fn written_ago(path: &str, age: Duration) {
    let file = std::fs::File::open(data(path)).unwrap();
    file.set_modified(SystemTime::now() - age).unwrap();
}
