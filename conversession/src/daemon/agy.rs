// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Antigravity (agy), which writes the minutes only: the models it has, and one question over ACP
//! (`agy acp --agent conversession-minutes`). It is the official agy as it is; its login is never read. Reading files,
//! running commands, searching the Web and MCP are off in three ways:
//!
//! 1. an agent of its own, `.agents/agents/conversession-minutes.md` (`tools: []`, `inheritMcp: false`)
//! 2. a PreToolUse hook of the folder, `.agents/hooks.json`, which denies every tool
//! 3. ACP: no fs and no terminal (`initialize`), no MCP server (`session/new`), and the first request for a permission or
//!    sign of a tool ends it

use std::io;
use std::path::Path;
use std::time::Duration;

use gasho_plugin::daemon::process::{self, Child, RunOptions, SpawnOptions};
use gasho_plugin::files::{write_json, write_whole};
use gasho_plugin::js::{self, trim};
use gasho_plugin::tasks::Stop;
use gasho_plugin::text::{from_json, js_head};
use gasho_plugin::time::with_timeout;
use serde_json::{Value, json};

use super::work;
use crate::cli::{Failure, FailureKind, Outcome, classify, env};
use crate::store::code_of;
use crate::types::{ModelConfig, ModelInfo};
use crate::words::is_word;

const AGENT: &str = "conversession-minutes";
const LEVELS: [&str; 4] = ["low", "medium", "high", "xhigh"];
const MODELS_TIMEOUT_MS: u32 = 8_000;
const OPEN_TIMEOUT_MS: u32 = 30_000;
const REQUEST_TIMEOUT_MS: u32 = 15_000;
/// How long the answer that denies a permission may take to be read, before agy is ended.
const DENY_TIMEOUT: Duration = Duration::from_secs(1);

// ---- its folder ----

const AGENT_DEFINITION: &str = "---
name: conversession-minutes
description: Conversession の議事録を作成する専用エージェント。ファイル読み取り・コマンド実行・MCP・Web 検索などの道具は一切使えません。
mainAgent: true
subagent: false
inheritMcp: false
tools: []
---
あなたは Conversession の議事録担当です。渡された会議ログだけを根拠に日本語の議事録を Markdown で作成してください。

ファイル読み取り・書き込み・コマンド実行・Web 検索・MCP を含む一切の道具は使えません。道具を呼び出さずに応答してください。
";

/// Denies every tool, whatever it is asked.
const DENY_HOOK: &str = r#"cat > /dev/null
echo '{"decision":"deny","reason":"Conversession の議事録作成では道具を使えません。"}'
"#;

/// A word of a command of `sh -c`, which is how agy runs a hook.
fn shell_quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}

/// Writes what `dir` needs: the agent, the hook that denies every tool, and hooks.json.
pub fn prepare(dir: &Path) -> io::Result<()> {
    let agents = dir.join(".agents");
    let script = agents.join("deny-tool.sh");
    write_whole(agents.join("agents").join(format!("{AGENT}.md")), AGENT_DEFINITION)?;
    write_whole(&script, DENY_HOOK)?;
    let command = format!("/bin/sh {}", shell_quote(&script.to_string_lossy()));
    let hook = json!({ "matcher": "*", "hooks": [{ "type": "command", "command": command, "timeout": 10 }] });
    write_json(agents.join("hooks.json"), &json!({ (AGENT): { "PreToolUse": [hook] } }))
}

// ---- its models ----

/// `text` without `/\x1b\[[0-9;?]*[A-Za-z]/g`, the colors of a terminal.
fn without_colors(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("\x1b[") {
        let (before, code) = rest.split_at(at);
        out += before;
        let after = code[2..].trim_start_matches(|c: char| c.is_ascii_digit() || c == ';' || c == '?');
        if after.starts_with(|c: char| c.is_ascii_alphabetic()) {
            rest = &after[1..];
        } else {
            out += "\x1b[";
            rest = &code[2..];
        }
    }
    out + rest
}

/// `/^([a-z0-9][a-z0-9._-]*)\s{2,}(.+)$/i`: the id and the name of a model.
fn id_and_name(line: &str) -> Option<(&str, &str)> {
    let end = line.find(|c: char| !(is_word(c) || c == '.' || c == '-'))?;
    let (id, rest) = line.split_at(end);
    let name = rest.trim_start_matches(js::is_space);
    let spaces = rest[..rest.len() - name.len()].chars().count();
    (id.starts_with(|c: char| c.is_ascii_alphanumeric()) && spaces >= 2 && !name.is_empty()).then_some((id, name))
}

/// "Gemini 4 Neon (High)" without its level.
fn without_level(name: &str) -> &str {
    let stripped = name.strip_suffix(')').and_then(|n| {
        let (name, level) = n.rsplit_once('(')?;
        LEVELS.iter().any(|l| l.eq_ignore_ascii_case(level)).then(|| trim(name))
    });
    stripped.unwrap_or(name)
}

/// What `agy models` prints, a model and a level a line, by model: as the options of `agy acp` have them.
pub fn parse_models(stdout: &str) -> Vec<ModelInfo> {
    let mut models: Vec<ModelInfo> = Vec::new();
    for line in without_colors(stdout).split('\n') {
        // It turns a wheel on the same line, before "\r".
        let line = trim(line.rsplit('\r').next().unwrap_or_default());
        let Some((id, name)) = id_and_name(line) else { continue };
        let level = id.rsplit_once('-').and_then(|(base, level)| {
            let level = LEVELS.iter().find(|l| l.eq_ignore_ascii_case(level))?;
            Some((base, (*level).to_owned()))
        });
        let (id, name) = match &level {
            Some((base, _)) => (
                *base,
                Some(without_level(name)).filter(|n| !n.is_empty()).unwrap_or(base),
            ),
            None => (id, name),
        };
        let at = models.iter().position(|m| m.id == id).unwrap_or_else(|| {
            models.push(ModelInfo {
                id: id.to_owned(),
                name: name.to_owned(),
                efforts: Vec::new(),
                default_effort: level.as_ref().map(|(_, l)| l.clone()),
            });
            models.len() - 1
        });
        if let Some((_, level)) = level
            && !models[at].efforts.contains(&level)
        {
            models[at].efforts.push(level);
        }
    }
    for m in &mut models {
        m.efforts.sort_by_key(|e| LEVELS.iter().position(|l| l == e));
    }
    models
}

/// Runs `agy models`, which asks no AI. None on a failure.
pub async fn read_models(cwd: &Path) -> Vec<ModelInfo> {
    read_models_until(cwd, &Stop::new()).await
}

/// Runs `agy models`, ending it when `stop` is told to.
pub async fn read_models_until(cwd: &Path, stop: &Stop) -> Vec<ModelInfo> {
    let options = RunOptions {
        cwd: Some(cwd.to_string_lossy().into_owned()),
        env: env(),
        timeout_ms: Some(MODELS_TIMEOUT_MS),
        ..RunOptions::default()
    };
    match work::track(process::collect("agy", ["models"], options, stop)).await {
        Ok(out) => parse_models(&out.stdout),
        Err(_) => Vec::new(),
    }
}

// ---- the minutes ----

fn not_found() -> Failure {
    Failure::error("Antigravity (agy) が見つかりません")
}

fn used_a_tool() -> Failure {
    Failure::new(
        FailureKind::CommandViolation,
        "議事録作成中に許可されていない道具を使おうとしたため中断しました",
    )
}

/// Why agy failed, in its words.
fn told(text: &str, fallback: &str) -> Failure {
    match classify(text) {
        FailureKind::Error => {
            let line = text.split('\n').map(trim).find(|l| !l.is_empty());
            Failure::error(line.map_or_else(|| fallback.to_owned(), |l| js_head(l, 160)))
        }
        _ => Failure::told(text, fallback),
    }
}

/// Writes the minutes once. It does not try again, nor another model.
pub async fn write_minutes(config: &ModelConfig, prompt: &str, dir: &Path, timeout_ms: u32, stop: &Stop) -> Outcome {
    if let Err(e) = prepare(dir) {
        let why = code_of(&e);
        let dir = dir.display();
        return Err(Failure::error(format!(
            "Antigravity の作業フォルダー {dir} を用意できませんでした（{why}）"
        )));
    }
    if stop.is_stopped() {
        return Err(Failure::stopped());
    }
    let options = SpawnOptions {
        cwd: Some(dir.to_string_lossy().into_owned()),
        env: env(),
    };
    let child = match process::spawn("agy", ["acp", "--agent", AGENT], options) {
        Ok(child) => child.max_line(16 << 20).max_stdout(64 << 20).max_stderr(16 << 10),
        Err(e) if e.not_found => return Err(not_found()),
        Err(e) => return Err(told(&e.message, "Antigravity を起動できませんでした")),
    };
    let mut acp = Acp {
        child,
        next_id: 1,
        said: String::new(),
        timeout_ms,
    };
    let limit = Duration::from_millis(timeout_ms.into());
    let asked = with_timeout(limit, acp.minutes(config, prompt, dir));
    let outcome = match stop.unless_stopped(asked).await {
        Some(Ok(outcome)) => outcome,
        Some(Err(_)) => Err(Failure::timeout(timeout_ms.into())),
        None => Err(Failure::stopped()),
    };
    work::end(acp.child);
    outcome
}

/// One of the settings of a session of ACP.
struct Select<'a> {
    id: &'a str,
    current: &'a str,
    /// Its values, in groups or not.
    values: Vec<&'a str>,
}

fn select<'a>(options: &'a Value, category: &'a str) -> Option<Select<'a>> {
    let option = options.as_array()?.iter().find(|o| o["category"] == category)?;
    let mut values = Vec::new();
    for item in option["options"].as_array().into_iter().flatten() {
        match item["options"].as_array() {
            Some(group) => values.extend(group.iter().filter_map(|i| i["value"].as_str())),
            None => values.extend(item["value"].as_str()),
        }
    }
    Some(Select {
        id: option["id"].as_str().unwrap_or(category),
        current: option["currentValue"].as_str().unwrap_or_default(),
        values,
    })
}

struct Acp {
    child: Child,
    next_id: u32,
    /// What the AI said so far.
    said: String,
    timeout_ms: u32,
}

impl Acp {
    async fn minutes(&mut self, config: &ModelConfig, prompt: &str, dir: &Path) -> Outcome {
        let hello = json!({
            "protocolVersion": 1,
            "clientInfo": { "name": "gasho-conversession", "title": "Conversession", "version": "1.0.0" },
            "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false },
        });
        self.request("initialize", hello, OPEN_TIMEOUT_MS).await?;
        let session = json!({ "cwd": dir.to_string_lossy(), "mcpServers": [] });
        let opened = self.request("session/new", session, OPEN_TIMEOUT_MS).await?;
        let Some(session) = opened["sessionId"].as_str().filter(|id| !id.is_empty()) else {
            return Err(Failure::error("Antigravity がセッションの ID を返しませんでした"));
        };
        let mut options = opened["configOptions"].clone();

        let ModelConfig { model, effort, .. } = config;
        let is_not_of = |s: &Select<'_>, value: &str| !s.values.is_empty() && !s.values.contains(&value);
        if !model.is_empty() {
            let Some(of) = select(&options, "model").filter(|s| !is_not_of(s, model)) else {
                return Err(Failure::error(format!(
                    "このモデルは、この Antigravity にありません：{model}"
                )));
            };
            if of.current != model {
                let set = json!({ "sessionId": session, "configId": of.id, "value": model });
                let mut set = self
                    .request("session/set_config_option", set, REQUEST_TIMEOUT_MS)
                    .await?;
                // Its levels are those of the new model.
                if let Some(new) = set.get_mut("configOptions") {
                    options = new.take();
                }
            }
        }
        if !effort.is_empty()
            && let Some(of) = select(&options, "thought_level")
        {
            if is_not_of(&of, effort) {
                return Err(Failure::error(format!("この思考レベルは選べません：{effort}")));
            }
            if of.current != effort {
                let set = json!({ "sessionId": session, "configId": of.id, "value": effort });
                self.request("session/set_config_option", set, REQUEST_TIMEOUT_MS)
                    .await?;
            }
        }

        let prompt = json!({ "sessionId": session, "prompt": [{ "type": "text", "text": prompt }] });
        let done = self.request("session/prompt", prompt, self.timeout_ms).await?;
        if done["stopReason"] == "cancelled" {
            return Err(Failure::error("議事録の生成が中断されました"));
        }
        match trim(&self.said) {
            "" => Err(Failure::error("応答が空でした")),
            text => Ok(text.to_owned()),
        }
    }

    async fn send(&mut self, message: Value) {
        // One that has ended does not read it: what comes next says so.
        let _ = self.child.write(format!("{message}\n")).await;
    }

    /// Asks agy, and does what it says until the answer comes.
    async fn request(&mut self, method: &str, params: Value, timeout_ms: u32) -> Result<Value, Failure> {
        let id = self.next_id;
        self.next_id += 1;
        let limit = timeout_ms.min(self.timeout_ms);
        let answer = async {
            self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
                .await;
            loop {
                let message = self.next_message().await?;
                if message.get("id").is_none() || message.get("method").is_some() {
                    self.handle(&message).await?;
                } else if number_of(&message["id"]) == f64::from(id) {
                    return answer_of(message);
                }
            }
        };
        with_timeout(Duration::from_millis(limit.into()), answer)
            .await
            .unwrap_or_else(|_| Err(Failure::timeout(limit.into())))
    }

    /// The next message it writes; why it ended when none comes.
    async fn next_message(&mut self) -> Result<Value, Failure> {
        while let Ok(Some(line)) = self.child.next_line().await {
            if let Ok(message @ Value::Object(_)) = from_json(trim(&line)) {
                return Ok(message);
            }
        }
        let status = self.child.wait().await;
        if status.code == Some(127) {
            return Err(not_found());
        }
        Err(told(&self.child.stderr(), "Antigravity との接続が切れました"))
    }

    /// Does what agy asks or tells by itself.
    async fn handle(&mut self, message: &Value) -> Result<(), Failure> {
        let params = &message["params"];
        let method = message["method"].as_str().unwrap_or_default();
        if let Some(id) = message.get("id") {
            let answer = |of: &str, what: Value| json!({ "jsonrpc": "2.0", "id": id, (of): what });
            match method {
                "" => {}
                "session/request_permission" => {
                    let options = params["options"].as_array().map_or(&[][..], Vec::as_slice);
                    let reject = options.iter().find(|o| o["kind"] == "reject_once");
                    let outcome = match reject.and_then(|o| o["optionId"].as_str()).filter(|o| !o.is_empty()) {
                        Some(option) => json!({ "outcome": "selected", "optionId": option }),
                        None => json!({ "outcome": "cancelled" }),
                    };
                    let deny = self.send(answer("result", json!({ "outcome": outcome })));
                    let _ = with_timeout(DENY_TIMEOUT, deny).await;
                    return Err(used_a_tool());
                }
                "elicitation/create" => self.send(answer("result", json!({ "action": "decline" }))).await,
                _ => {
                    let error = json!({ "code": -32601, "message": "Method not found" });
                    self.send(answer("error", error)).await;
                }
            }
            return Ok(());
        }
        let update = &params["update"];
        if method == "session/update" {
            match update["sessionUpdate"].as_str() {
                Some("agent_message_chunk") => self.said += update["content"]["text"].as_str().unwrap_or_default(),
                Some("tool_call" | "tool_call_update") => return Err(used_a_tool()),
                _ => {}
            }
        }
        Ok(())
    }
}

/// `Number(id)`, for an answer whose id came back as a text.
fn number_of(id: &Value) -> f64 {
    match id {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => js::number(s),
        _ => f64::NAN,
    }
}

/// The result of an answer, or why it failed.
fn answer_of(mut message: Value) -> Result<Value, Failure> {
    let error = &message["error"];
    if !error.is_object() {
        return Ok(message["result"].take());
    }
    if error["code"] == -32000 {
        return Err(Failure::new(FailureKind::Auth, "Antigravity にログインしていません"));
    }
    let text = error["message"]
        .as_str()
        .unwrap_or("Antigravity の呼び出しに失敗しました");
    if text.starts_with("時間切れ") {
        return Err(Failure::new(FailureKind::Timeout, text));
    }
    Err(told(text, "議事録の生成に失敗しました"))
}
