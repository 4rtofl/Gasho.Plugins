// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A fake claude, codex and agy for the tests: scripts, which run beside the plugin with no process and never ask an AI.
#![allow(dead_code)]

use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::daemon::process::{FakeChild, SpawnCall};
use gasho_plugin::testing::FakeHost;
use gasho_plugin::time::sleep;
use gasho_plugin_conversession::engine::Engine;
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Occasion,
    Router,
    Minutes,
    Research,
    /// What is read of the code before the talk.
    CodeNotes,
    Code,
    Opening,
    /// The turn of a talk for ideas before its last round.
    MoreIdeas,
    Closing,
    Discussing,
}

pub fn kind_of(prompt: &str) -> Kind {
    let marks = [
        ("どんな場かを読み取ってください", Kind::Occasion),
        ("次に話す人を選ぶ進行係です", Kind::Router),
        ("あなたは会議の議事録担当です", Kind::Minutes),
        ("公開 Web を調べています", Kind::Research),
        ("コードのメモを作ってください", Kind::CodeNotes),
        ("のコードを調べています", Kind::Code),
        ("今は「最初の一巡」です", Kind::Opening),
        ("今は、もう一度案を出す番です", Kind::MoreIdeas),
        ("現在の段階：ラスト1周", Kind::Closing),
    ];
    let mark = marks.iter().find(|(mark, _)| prompt.contains(mark));
    mark.map_or(Kind::Discussing, |(_, kind)| *kind)
}

/// What a command does.
pub enum Does {
    /// Says this, in the shape its CLI has, after a second.
    Says(String),
    /// Prints this on stderr and exits with 1.
    Fails(&'static str),
    /// Never ends by itself.
    Hangs,
}

pub fn turn(speech: &str) -> String {
    json!({ "speech": speech, "monologue": null, "research": null }).to_string()
}

pub fn searching() -> String {
    json!({ "speech": "調べます", "monologue": null, "research": "採用事例" }).to_string()
}

fn usual(kind: Kind) -> String {
    match kind {
        // Not of the shape asked for: the meeting goes on without what it was to tell.
        Kind::Occasion => "{}".into(),
        Kind::Router => json!({ "next": "p1", "prompt": null }).to_string(),
        Kind::Minutes => "## 合意点\n- 議事録まで進んだ".into(),
        Kind::CodeNotes => "読み終えました。\n\n- リポジトリ：お店".into(),
        Kind::Code => json!({ "found": true, "summary": "上限は 5（cart.rs:42）" }).to_string(),
        Kind::Research => json!({ "found": true, "summary": "3 社", "sources": [] }).to_string(),
        _ => turn("発言"),
    }
}

fn printed(command: &str, text: &str) -> String {
    match command {
        "claude" => json!({ "type": "result", "result": text }).to_string(),
        _ => format!(
            "{}\n{}\n",
            json!({ "type": "item.completed", "item": { "type": "agent_message", "text": text } }),
            json!({ "type": "turn.completed" })
        ),
    }
}

/// Lets claude and codex do what `over` says, or go well.
pub fn clis(host: &FakeHost, over: impl Fn(Kind, &SpawnCall) -> Option<Does> + 'static) {
    let over = Rc::new(over);
    host.on_spawn(move |call, child| {
        let (over, call) = (over.clone(), call.clone());
        Ok(Box::pin(async move { run(child, &call, &*over).await }))
    });
}

pub async fn run(child: FakeChild, call: &SpawnCall, over: &dyn Fn(Kind, &SpawnCall) -> Option<Does>) -> i32 {
    let prompt = String::from_utf8(child.read_to_end().await).unwrap();
    let kind = kind_of(&prompt);
    match over(kind, call).unwrap_or_else(|| Does::Says(usual(kind))) {
        Does::Says(text) => {
            sleep(Duration::from_secs(1)).await;
            child.print(printed(&call.command, &text)).await;
            0
        }
        Does::Fails(why) => {
            sleep(Duration::from_secs(1)).await;
            child.eprint(why).await;
            1
        }
        Does::Hangs => std::future::pending().await,
    }
}

/// The settings of a meeting of an Opus and a GPT-5.4, with `over` in their place.
pub fn params(over: &Value) -> Value {
    let mut params = json!({
        "topic": "社内ツールを書き直すべきか",
        "maxTurns": 4,
        "participants": [
            { "agent": "claude", "model": "opus", "modelLabel": "Opus", "effort": "medium" },
            { "agent": "codex", "model": "gpt-5.4", "modelLabel": "GPT-5.4", "effort": "medium" },
        ],
        "router": { "agent": "claude", "model": "haiku", "modelLabel": "Haiku", "effort": "low" },
        "minutesWriter": { "agent": "claude", "model": "opus", "modelLabel": "Opus", "effort": "high" },
    });
    for (key, value) in over.as_object().unwrap() {
        params[key] = value.clone();
    }
    params
}

/// A part started anew on the data-dir of the host.
pub struct Part {
    pub host: FakeHost,
    pub engine: Rc<Engine>,
}

impl Part {
    pub fn new(host: &FakeHost) -> Self {
        let engine = Rc::new(Engine::new(&host.data_dir()));
        engine.ready().unwrap();
        Self {
            host: host.clone(),
            engine,
        }
    }

    pub fn try_call(&self, method: &str, params: &Value) -> Result<Value, String> {
        let (engine, method, params) = (self.engine.clone(), method.to_owned(), params.to_string());
        let called = self.host.start(async move { engine.call(&method, &params).await });
        let answer = called.take().expect("a method that waits");
        answer
            .map(|t| serde_json::from_str(&t).unwrap())
            .map_err(|e| e.message().to_owned())
    }

    pub fn call(&self, method: &str, params: &Value) -> Value {
        self.try_call(method, params)
            .unwrap_or_else(|e| panic!("{method}: {e}"))
    }

    /// Starts a meeting: its id.
    pub fn start(&self, over: &Value) -> String {
        self.call("start", &params(over))["id"].as_str().unwrap().to_owned()
    }

    pub fn get(&self, id: &str) -> Value {
        self.call("get", &json!({ "id": id }))
    }

    pub fn advance(&self, secs: u64) {
        self.host.advance(Duration::from_secs(secs));
    }

    /// Lets the time go on until the meeting is as `is_so` says.
    pub fn until(&self, id: &str, is_so: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..600 {
            let m = self.get(id);
            if is_so(&m) {
                return m;
            }
            self.host.advance(Duration::from_millis(500));
        }
        panic!("it does not come to that: {}", self.get(id));
    }

    pub fn file(&self, id: &str) -> PathBuf {
        PathBuf::from(self.host.data_dir())
            .join("meetings")
            .join(format!("{id}.json"))
    }

    pub fn saved(&self, id: &str) -> Value {
        serde_json::from_str(&fs::read_to_string(self.file(id)).unwrap()).unwrap()
    }
}

pub fn is_finished(m: &Value) -> bool {
    m["status"] == "finished"
}

/// The lines of the log that hold `part`.
pub fn told(m: &Value, part: &str) -> Vec<String> {
    let texts = m["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == "system");
    let texts = texts.map(|e| e["text"].as_str().unwrap().to_owned());
    texts.filter(|t| t.contains(part)).collect()
}
