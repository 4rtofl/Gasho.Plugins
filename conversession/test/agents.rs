// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! claude, codex and agy as the plugin talks with them: scripts of commands in their place (fake.rs), never the real ones.

use std::cell::RefCell;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::ExecError;
use gasho_plugin::daemon::process::FakeChild;
use gasho_plugin::tasks::Stop;
use gasho_plugin::testing::FakeHost;
use gasho_plugin::time::{now, sleep};
use gasho_plugin_conversession::agy;
use gasho_plugin_conversession::cli::{self, Ask, Failure, FailureKind, Outcome};
use gasho_plugin_conversession::types::{Agent, ModelConfig};
use serde_json::{Value, json};

mod fake;
use fake::{Part, clis, is_finished};

fn config(agent: Agent, model: &str, effort: &str) -> ModelConfig {
    ModelConfig {
        agent,
        model: model.into(),
        model_label: String::new(),
        effort: effort.into(),
    }
}

// ---- claude and codex ----

fn ask(host: &FakeHost, agent: Agent, prompt: &str) -> Outcome {
    let config = config(agent, "", "");
    let ask = Ask {
        config: &config,
        prompt: prompt.into(),
        timeout_ms: 60_000,
        web_search: false,
    };
    host.run_until(cli::ask(ask, Path::new("/work"), &Stop::new()))
}

#[test]
fn a_long_prompt_goes_on_stdin_as_it_is_and_not_in_the_arguments() {
    let host = FakeHost::new();
    clis(&host, |_, _| None);
    let prompt = "会議のログ\n".repeat(20_000);
    for agent in [Agent::Claude, Agent::Codex] {
        ask(&host, agent, &prompt).unwrap();
    }
    for (child, call) in host.children().iter().zip(host.spawns()) {
        assert!(child.stdin() == prompt && child.is_stdin_closed());
        assert!(!call.args.iter().any(|a| a.contains("会議")));
        assert_eq!(call.options.env, [("NO_COLOR".to_owned(), "1".to_owned())]);
    }
}

#[test]
fn a_cli_that_ends_without_reading_the_prompt_is_told_by_its_words() {
    let host = FakeHost::new();
    host.on_spawn(|_, child| {
        Ok(Box::pin(async move {
            child.eprint("Not logged in\n").await;
            1
        }))
    });
    let told = ask(&host, Agent::Claude, &"長い".repeat(100_000));
    assert_eq!(told, Err(Failure::new(FailureKind::Auth, "ログイン切れ")));
}

#[test]
fn codex_that_ran_a_command_before_its_time_was_over_did_so() {
    let host = FakeHost::new();
    host.on_spawn(|call, child| {
        let says = call.command == "codex";
        Ok(Box::pin(async move {
            if says {
                child
                    .println(r#"{"type":"item.started","item":{"type":"command_execution"}}"#)
                    .await;
            }
            std::future::pending().await
        }))
    });
    let start = now();
    assert_eq!(
        ask(&host, Agent::Codex, "").unwrap_err().kind,
        FailureKind::CommandViolation
    );
    assert_eq!(now() - start, 60_000);
    let told = ask(&host, Agent::Claude, "");
    assert_eq!(told, Err(Failure::new(FailureKind::Timeout, "時間切れ（60秒）")));
    assert!(host.children().iter().all(|c| c.is_killed()));
}

#[test]
fn a_cli_that_says_too_much_or_is_not_there_is_told() {
    let host = FakeHost::new();
    host.on_spawn(|call, child| {
        if call.command == "codex" {
            return Err(ExecError::not_found("codex"));
        }
        Ok(Box::pin(async move {
            loop {
                child.print([b'x'; 60_000]).await;
            }
        }))
    });
    assert_eq!(ask(&host, Agent::Claude, "").unwrap_err().kind, FailureKind::Timeout);
    assert_eq!(
        ask(&host, Agent::Codex, ""),
        Err(Failure::error("Codex が見つかりません"))
    );
}

// ---- the minutes of agy ----

type Requests = Rc<RefCell<Vec<Value>>>;

async fn send(child: &FakeChild, message: Value) {
    child.println(message.to_string()).await;
}

/// An agy that answers with what `on` gives for the method; what it was asked is kept.
fn agy_that(host: &FakeHost, on: impl Fn(&Value) -> Vec<Value> + 'static) -> Requests {
    let asked = Requests::default();
    let (kept, on) = (asked.clone(), Rc::new(on));
    host.on_spawn(move |call, child| {
        assert_eq!(
            (call.command.as_str(), &call.args[..]),
            (
                "agy",
                &["acp".into(), "--agent".into(), "conversession-minutes".into()][..]
            )
        );
        let (kept, on) = (kept.clone(), on.clone());
        Ok(Box::pin(async move {
            while let Some(line) = child.read_line().await {
                let request: Value = serde_json::from_str(&line).unwrap();
                kept.borrow_mut().push(request.clone());
                for answer in on(&request) {
                    send(&child, answer).await;
                }
            }
            0
        }))
    });
    asked
}

fn result(request: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": request["id"], "result": result })
}

fn chunk(text: &str) -> Value {
    let update = json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": text } });
    json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": "s1", "update": update } })
}

fn options(model: &str, level: &str) -> Value {
    json!([
        { "id": "model", "category": "model", "currentValue": model, "options": [{ "value": "neon" }, { "name": "More", "options": [{ "value": "carbon" }] }] },
        { "id": "level", "category": "thought_level", "currentValue": level, "options": [{ "value": "low" }, { "value": "high" }] },
    ])
}

/// What a well agy answers.
fn well(request: &Value) -> Vec<Value> {
    match request["method"].as_str().unwrap_or_default() {
        "session/new" => vec![result(
            request,
            json!({ "sessionId": "s1", "configOptions": options("neon", "high") }),
        )],
        "session/set_config_option" => {
            let value = request["params"]["value"].as_str().unwrap();
            vec![result(request, json!({ "configOptions": options(value, "high") }))]
        }
        "session/prompt" => vec![
            chunk("## 合意点\n"),
            json!({ "id": 7, "method": "elicitation/create", "params": {} }),
            json!({ "id": 8, "method": "fs/read_text_file", "params": {} }),
            chunk("- テスト\n"),
            result(request, json!({ "stopReason": "end_turn" })),
        ],
        "" => vec![],
        _ => vec![result(request, json!({ "protocolVersion": 1 }))],
    }
}

fn minutes(host: &FakeHost, model: &str, effort: &str) -> Outcome {
    let dir = Path::new(&host.data_dir()).join("agy-minutes");
    let config = config(Agent::Antigravity, model, effort);
    host.run_until(agy::write_minutes(
        &config,
        "議事録を書いて",
        &dir,
        120_000,
        &Stop::new(),
    ))
}

#[test]
fn agy_writes_the_minutes_with_the_model_and_level_asked_for_and_no_tool() {
    let host = FakeHost::new();
    agy_that(&host, well);
    assert_eq!(minutes(&host, "carbon", "low"), Ok("## 合意点\n- テスト".into()));
    let dir = format!("{}/agy-minutes", host.data_dir());
    // All that was written, also what it did not read before it was ended.
    let stdin = host.children()[0].stdin();
    let asked: Vec<Value> = stdin.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let requests: Vec<Value> = asked.iter().map(|r| json!([r["method"], r["params"]])).collect();
    let capabilities = json!({ "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false });
    assert_eq!(asked[0]["params"]["clientCapabilities"], capabilities);
    assert_eq!(
        requests[1..5],
        [
            json!(["session/new", { "cwd": dir, "mcpServers": [] }]),
            json!(["session/set_config_option", { "sessionId": "s1", "configId": "model", "value": "carbon" }]),
            json!(["session/set_config_option", { "sessionId": "s1", "configId": "level", "value": "low" }]),
            json!(["session/prompt", { "sessionId": "s1", "prompt": [{ "type": "text", "text": "議事録を書いて" }] }]),
        ]
    );
    assert_eq!(
        asked[5],
        json!({ "jsonrpc": "2.0", "id": 7, "result": { "action": "decline" } })
    );
    assert_eq!(asked[6]["error"]["code"], -32601);
    assert_eq!(host.spawns()[0].options.cwd, Some(dir));
}

#[test]
fn agy_may_say_much_before_the_minutes() {
    let host = FakeHost::new();
    agy_that(&host, |r| match r["method"].as_str() {
        Some("session/prompt") => {
            let thought = |size: usize| {
                let update = json!({ "sessionUpdate": "agent_thought_chunk", "content": { "type": "text", "text": "x".repeat(size) } });
                json!({ "method": "session/update", "params": { "sessionId": "s1", "update": update } })
            };
            let mut said = vec![thought(9 << 20), thought(3 << 20)];
            said.extend(well(r));
            said
        }
        _ => well(r),
    });
    assert_eq!(minutes(&host, "", ""), Ok("## 合意点\n- テスト".into()));
}

#[test]
fn agy_that_already_has_the_model_and_level_is_not_told_them() {
    let host = FakeHost::new();
    let asked = agy_that(&host, well);
    minutes(&host, "neon", "high").unwrap();
    minutes(&host, "", "").unwrap();
    assert!(
        !asked
            .borrow()
            .iter()
            .any(|r| r["method"] == "session/set_config_option")
    );
}

#[test]
fn agy_without_the_model_or_level_is_not_asked_with_another() {
    let host = FakeHost::new();
    let asked = agy_that(&host, well);
    let model = minutes(&host, "unknown", "");
    assert_eq!(
        model,
        Err(Failure::error("このモデルは、この Antigravity にありません：unknown"))
    );
    let level = minutes(&host, "neon", "xhigh");
    assert_eq!(level, Err(Failure::error("この思考レベルは選べません：xhigh")));
    assert!(!asked.borrow().iter().any(|r| r["method"] == "session/prompt"));
}

#[test]
fn agy_that_wants_a_tool_is_denied_and_ended() {
    let tool = || {
        let update = json!({ "sessionUpdate": "tool_call", "toolCallId": "t1" });
        json!({ "method": "session/update", "params": { "update": update } })
    };
    let permission = || {
        let options = json!([{ "kind": "allow_once", "optionId": "yes" }, { "kind": "reject_once", "optionId": "no" }]);
        json!({ "id": 99, "method": "session/request_permission", "params": { "options": options } })
    };
    for wants in [tool as fn() -> Value, permission] {
        let host = FakeHost::new();
        agy_that(&host, move |r| {
            if r["method"] == "session/prompt" {
                vec![wants()]
            } else {
                well(r)
            }
        });
        let told = minutes(&host, "", "").unwrap_err();
        assert_eq!(told.kind, FailureKind::CommandViolation);
        assert_eq!(
            told.reason,
            "議事録作成中に許可されていない道具を使おうとしたため中断しました"
        );
        host.run_tasks();
        assert!(host.children()[0].is_killed());
        if wants()["id"] == 99 {
            let denied = json!({ "outcome": { "outcome": "selected", "optionId": "no" } });
            // It is ended as soon as the answer is written, read or not.
            assert!(host.children()[0].stdin().contains(&denied.to_string()));
        }
    }
}

#[test]
fn why_agy_failed_is_told() {
    let error = |code: i32, message: &'static str| {
        move |r: &Value| match r["method"].as_str() {
            Some("session/prompt") => vec![json!({ "id": r["id"], "error": { "code": code, "message": message } })],
            _ => well(r),
        }
    };
    let host = FakeHost::new();
    agy_that(&host, error(-32000, "Authentication required"));
    assert_eq!(
        minutes(&host, "", ""),
        Err(Failure::new(FailureKind::Auth, "Antigravity にログインしていません"))
    );
    agy_that(&host, error(-1, "\n temporary minutes error \n"));
    assert_eq!(minutes(&host, "", ""), Err(Failure::error("temporary minutes error")));
    agy_that(&host, error(-1, "quota"));
    assert_eq!(
        minutes(&host, "", ""),
        Err(Failure::new(FailureKind::Quota, "使用量の上限"))
    );
    agy_that(&host, |r| match r["method"].as_str() {
        Some("session/prompt") => vec![result(r, json!({ "stopReason": "cancelled" }))],
        _ => well(r),
    });
    assert_eq!(
        minutes(&host, "", ""),
        Err(Failure::error("議事録の生成が中断されました"))
    );

    // One that does not answer: 30 s to begin, and 120 s in all.
    let start = now();
    agy_that(&host, |_| vec![]);
    assert_eq!(
        minutes(&host, "", ""),
        Err(Failure::new(FailureKind::Timeout, "時間切れ（30秒）"))
    );
    assert_eq!(now() - start, 30_000);
    agy_that(&host, |r| {
        if r["method"] == "session/prompt" {
            vec![]
        } else {
            well(r)
        }
    });
    assert_eq!(
        minutes(&host, "", ""),
        Err(Failure::new(FailureKind::Timeout, "時間切れ（120秒）"))
    );

    // One that ends.
    for (code, stderr, told) in [
        (0, "", Failure::error("Antigravity との接続が切れました")),
        (1, "Not logged in\n", Failure::new(FailureKind::Auth, "ログイン切れ")),
        (127, "", Failure::error("Antigravity (agy) が見つかりません")),
    ] {
        host.on_spawn(move |_, child| {
            Ok(Box::pin(async move {
                child.eprint(stderr).await;
                code
            }))
        });
        assert_eq!(minutes(&host, "", ""), Err(told));
    }
    host.on_spawn(|_, _| Err(ExecError::not_found("agy")));
    assert_eq!(
        minutes(&host, "", ""),
        Err(Failure::error("Antigravity (agy) が見つかりません"))
    );
}

#[test]
fn a_meeting_whose_minutes_agy_writes_asks_it_once_and_again_when_told() {
    let host = FakeHost::new();
    let times = Rc::new(RefCell::new(0));
    let counted = times.clone();
    host.on_spawn(move |call, child| {
        let (times, call) = (counted.clone(), call.clone());
        Ok(Box::pin(async move {
            if call.command != "agy" {
                return fake::run(child, &call, &|_, _| None).await;
            }
            *times.borrow_mut() += 1;
            let fails = *times.borrow() == 1;
            while let Some(line) = child.read_line().await {
                let request: Value = serde_json::from_str(&line).unwrap();
                if fails && request["method"] == "session/prompt" {
                    send(
                        &child,
                        json!({ "id": request["id"], "error": { "message": "temporary" } }),
                    )
                    .await;
                    continue;
                }
                for answer in well(&request) {
                    send(&child, answer).await;
                }
            }
            0
        }))
    });
    let part = Part::new(&host);
    let agy_dir = Path::new(&host.data_dir()).join("agy-minutes");
    fs::write(&agy_dir, "not a folder").unwrap();
    let id = part.start(&json!({ "minutesWriter": { "agent": "antigravity", "model": "neon", "effort": "high" } }));
    let failed = part.until(&id, |m| !m["minutesError"].is_null());
    let why = failed["minutesError"].as_str().unwrap();
    assert!(
        why.contains(&*agy_dir.to_string_lossy()) && why.ends_with("（ENOTDIR）"),
        "{why}"
    );
    assert_eq!((&failed["generatingMinutes"], *times.borrow()), (&json!(false), 0));

    fs::remove_file(&agy_dir).unwrap();
    part.call("retryMinutes", &json!({ "id": id }));
    let failed = part.until(&id, |m| !m["minutesError"].is_null());
    assert_eq!((&failed["minutesError"], *times.borrow()), (&json!("temporary"), 1));
    part.advance(300);
    assert_eq!(*times.borrow(), 1, "not again by itself");
    part.call("retryMinutes", &json!({ "id": id }));
    let done = part.until(&id, is_finished);
    assert_eq!((&done["minutes"], *times.borrow()), (&json!("## 合意点\n- テスト"), 2));
}

#[test]
fn removing_a_meeting_ends_agy() {
    let host = FakeHost::new();
    host.on_spawn(|call, child| {
        let call = call.clone();
        Ok(Box::pin(async move {
            if call.command == "agy" {
                return std::future::pending().await;
            }
            fake::run(child, &call, &|_, _| None).await
        }))
    });
    let part = Part::new(&host);
    let id = part.start(&json!({ "minutesWriter": { "agent": "antigravity" } }));
    part.until(&id, |m| m["generatingMinutes"] == true);
    part.advance(1);
    part.call("remove", &json!({ "id": id }));
    assert!(host.children().iter().all(|c| !c.is_running()));
    assert_eq!(host.pending_tasks(), 0);
}

#[test]
fn the_hook_of_agy_denies_every_tool() {
    let host = FakeHost::new();
    // A folder whose name a shell would take apart.
    let dir = Path::new(&host.data_dir()).join("it's a folder");
    agy::prepare(&dir).unwrap();
    let read = |file: &str| fs::read_to_string(dir.join(".agents").join(file)).unwrap();
    let agent = read("agents/conversession-minutes.md");
    assert!(agent.starts_with("---\nname: conversession-minutes\n"));
    for line in ["mainAgent: true", "subagent: false", "inheritMcp: false", "tools: []"] {
        assert!(agent.lines().any(|l| l == line), "{line}");
    }
    let hooks: Value = serde_json::from_str(&read("hooks.json")).unwrap();
    let hook = &hooks["conversession-minutes"]["PreToolUse"][0];
    assert_eq!(
        (&hook["matcher"], &hook["hooks"][0]["type"]),
        (&json!("*"), &json!("command"))
    );
    for asked in [
        r#"{"toolCall":{"name":"read_file"}}"#.to_owned(),
        "x".repeat(300_000),
        String::new(),
    ] {
        let mut sh = Command::new("sh")
            .args(["-c", hook["hooks"][0]["command"].as_str().unwrap()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        sh.stdin.take().unwrap().write_all(asked.as_bytes()).unwrap();
        let out = sh.wait_with_output().unwrap();
        let decision: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!((out.status.code(), &decision["decision"]), (Some(0), &json!("deny")));
    }
}

// ---- the models ----

/// A codex and an agy with models; `pages` is what `model/list` gives, one after another.
fn models_of(host: &FakeHost, pages: Vec<Value>, agy: &'static str) {
    host.on_spawn(move |call, child| {
        let (is_codex, pages) = (call.command == "codex", pages.clone());
        let args = if is_codex { "app-server" } else { "models" };
        assert_eq!(call.args, [args]);
        Ok(Box::pin(async move {
            if !is_codex {
                child.print(agy).await;
                return i32::from(agy.is_empty());
            }
            let hello: Value = serde_json::from_str(&child.read_line().await.unwrap()).unwrap();
            assert_eq!((&hello["id"], &hello["method"]), (&json!(1), &json!("initialize")));
            child.println("a line that is no JSON").await;
            send(&child, json!({ "id": 1, "result": {} })).await;
            let mut cursor = Value::Null;
            for page in pages {
                let request: Value = serde_json::from_str(&child.read_line().await.unwrap()).unwrap();
                assert_eq!(
                    (&request["method"], &request["params"]["cursor"]),
                    (&json!("model/list"), &cursor)
                );
                cursor = page["nextCursor"].clone();
                send(&child, json!({ "id": request["id"], "result": page })).await;
            }
            0
        }))
    });
}

fn models(host: &FakeHost, part: &Part, params: &Value) -> Value {
    let answer = host.run_until(part.engine.call("models", &params.to_string())).unwrap();
    serde_json::from_str(&answer).unwrap()
}

#[test]
fn the_models_are_those_of_app_server_and_of_agy_kept_for_5_minutes() {
    let host = FakeHost::new();
    let part = Part::new(&host);
    let model = |name: &str| json!({ "model": name.to_lowercase(), "displayName": name });
    let pages = vec![
        json!({ "data": [model("GPT-A")], "nextCursor": "c2" }),
        json!({ "data": [model("GPT-A"), model("GPT-B")] }),
    ];
    models_of(&host, pages, "gemini-4-neon-high   Gemini 4 Neon (High)\n");
    let codex =
        json!([{ "id": "gpt-a", "name": "GPT-A", "efforts": [] }, { "id": "gpt-b", "name": "GPT-B", "efforts": [] }]);
    let agy = json!([{ "id": "gemini-4-neon", "name": "Gemini 4 Neon", "efforts": ["high"], "defaultEffort": "high" }]);
    assert_eq!(models(&host, &part, &json!({})), json!({ "codex": codex }));
    assert_eq!(
        models(&host, &part, &json!({ "wantAntigravity": true })),
        json!({ "codex": codex, "antigravity": agy })
    );
    assert_eq!(
        models(&host, &part, &json!({ "wantCodex": false })),
        json!({ "codex": [] })
    );
    assert_eq!(host.spawns().len(), 2);
    host.advance(Duration::from_secs(301));
    models(&host, &part, &json!({}));
    assert_eq!(host.spawns().len(), 3);
}

#[test]
fn the_models_read_until_codex_ends_are_given_and_none_are_not_kept() {
    let host = FakeHost::new();
    let part = Part::new(&host);
    let data = json!([{ "model": "m" }]);
    // It ends with a page still to come; then six pages, of which five are read.
    models_of(&host, vec![json!({ "data": data, "nextCursor": "c2" })], "");
    let one = json!([{ "id": "m", "name": "m", "efforts": [] }]);
    assert_eq!(
        models(&host, &part, &json!({ "wantAntigravity": true })),
        json!({ "codex": one, "antigravity": [] })
    );

    let part = Part::new(&host);
    let page = |n: usize| json!({ "data": [{ "model": format!("m{n}") }], "nextCursor": format!("c{n}") });
    models_of(&host, (0..6).map(page).collect(), "");
    assert_eq!(models(&host, &part, &json!({}))["codex"].as_array().unwrap().len(), 5);

    // None within 8 s, or no codex at all.
    let part = Part::new(&host);
    host.on_spawn(|_, _| {
        Ok(Box::pin(async {
            sleep(Duration::from_secs(3600)).await;
            0
        }))
    });
    let start = now();
    assert_eq!(
        models(&host, &part, &json!({ "wantAntigravity": true })),
        json!({ "codex": [], "antigravity": [] })
    );
    assert_eq!(now() - start, 8_000);
    host.on_spawn(|call, _| Err(ExecError::not_found(&call.command)));
    assert_eq!(models(&host, &part, &json!({})), json!({ "codex": [] }));
}
