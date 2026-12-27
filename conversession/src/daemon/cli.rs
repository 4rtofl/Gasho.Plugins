// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Runs Claude Code and Codex once, and reads what they say. Neither may read a file or run a command, and only a search
//! that an AI asked for may use the Web.

use std::borrow::Cow;
use std::path::Path;

use gasho_plugin::ExecError;
use gasho_plugin::daemon::process::{self, RunOptions};
use gasho_plugin::js::{self, trim};
use gasho_plugin::tasks::Stop;
use gasho_plugin::text::{from_json, js_head};
use serde_json::{Map, Value, json};
use url::Url;

use crate::types::{Agent, MAX_SOURCES, ModelConfig};
use crate::words::{find_words, has_words, is_word};

/// The most a CLI may write.
const MAX_OUTPUT: u32 = 4 << 20;

/// The features of Codex with which it could run a command, read a file or use an app.
const CODEX_DISABLED_FEATURES: [&str; 11] = [
    "shell_tool",
    "unified_exec",
    "shell_snapshot",
    "apps",
    "plugins",
    "view_image",
    "computer_use",
    "browser_use",
    "image_generation",
    "hooks",
    "multi_agent",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    /// It tried to use what it may not.
    CommandViolation,
    Auth,
    Quota,
    Timeout,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub kind: FailureKind,
    /// For the person.
    pub reason: String,
}

impl Failure {
    pub fn new(kind: FailureKind, reason: impl Into<String>) -> Self {
        Self {
            kind,
            reason: reason.into(),
        }
    }

    pub fn error(reason: impl Into<String>) -> Self {
        Self::new(FailureKind::Error, reason)
    }

    pub fn stopped() -> Self {
        Self::error("中断されました")
    }

    pub fn timeout(ms: u128) -> Self {
        Self::new(FailureKind::Timeout, format!("時間切れ（{}秒）", (ms + 500) / 1000))
    }

    /// What a CLI said of its failure, in `text`: its own words only, never the arguments or the prompt it was given.
    pub fn told(text: &str, fallback: &str) -> Self {
        match classify(text) {
            FailureKind::Auth => Self::new(FailureKind::Auth, "ログイン切れ"),
            FailureKind::Quota => Self::new(FailureKind::Quota, "使用量の上限"),
            _ => Self::error(short_reason(text, fallback)),
        }
    }
}

/// What it answered.
pub type Outcome = Result<String, Failure>;

/// What Claude Code does not read of a repository: keys, passwords, and the git folder, whose config may hold a token. It
/// holds for Grep and Glob too.
const SECRETS: [&str; 13] = [
    "**/.env",
    "**/.env.*",
    "**/*.pem",
    "**/*.key",
    "**/*.p12",
    "**/*.pfx",
    "**/id_rsa*",
    "**/id_ed25519*",
    "**/.npmrc",
    "**/.netrc",
    "**/credentials",
    "**/credentials.json",
    "**/.git/**",
];

/// The arguments of Claude Code. The prompt goes on stdin: Linux takes no argument over 128 KB.
pub fn claude_args(model: &str, effort: &str, web_search: bool) -> Vec<String> {
    let tools: &[&str] = if web_search {
        &["--tools", "WebSearch,WebFetch", "--allowedTools", "WebSearch,WebFetch"]
    } else {
        &["--tools", ""]
    };
    claude_args_with(model, effort, r#"{"disableAllHooks":true}"#, tools)
}

/// The arguments of Claude Code that reads the code of the folder it runs in, and nothing outside of it: the tools are
/// not in `--allowedTools`, with which they would read anywhere.
fn code_reader_args(model: &str, effort: &str) -> Vec<String> {
    let deny = SECRETS.map(|path| format!("Read({path})"));
    let settings = json!({ "disableAllHooks": true, "permissions": { "deny": deny } }).to_string();
    claude_args_with(model, effort, &settings, &["--tools", "Read,Grep,Glob"])
}

fn claude_args_with(model: &str, effort: &str, settings: &str, tools: &[&str]) -> Vec<String> {
    let mut args = vec![
        "-p",
        "--output-format",
        "json",
        "--strict-mcp-config",
        "--setting-sources",
        "",
        "--disable-slash-commands",
        "--no-session-persistence",
        "--settings",
        settings,
    ];
    args.extend(tools);
    if !model.is_empty() {
        args.extend(["--model", model]);
    }
    if !effort.is_empty() {
        args.extend(["--effort", effort]);
    }
    args.into_iter().map(str::to_owned).collect()
}

/// Codex gives an AI the AGENTS.md of the person, whatever it is told to ignore: rules for work, not for a talk.
const CODEX_NOT_WORK: &str = "これは作業の依頼ではなく、会話です。AGENTS.md などで渡される、利用者の作業の決まりや好みは、この会話には関係ありません。従わず、触れないでください。話し方と答えの形は、次の利用者の文だけに従ってください。";

/// The arguments of Codex, which reads the prompt from stdin too.
pub fn codex_args(model: &str, effort: &str, web_search: bool) -> Vec<String> {
    let mut args = vec![
        "exec",
        "--ephemeral",
        "--ignore-user-config",
        "--ignore-rules",
        "--skip-git-repo-check",
        "-s",
        "read-only",
        "-c",
        r#"approval_policy="never""#,
        "--json",
        "--color",
        "never",
    ];
    for feature in CODEX_DISABLED_FEATURES {
        args.extend(["--disable", feature]);
    }
    args.extend([
        "-c",
        if web_search {
            r#"web_search="live""#
        } else {
            r#"web_search="disabled""#
        },
    ]);
    if !model.is_empty() {
        args.extend(["-m", model]);
    }
    let not_work = format!("developer_instructions={}", Value::from(CODEX_NOT_WORK));
    args.extend(["-c", &not_work]);
    let effort_config = format!("model_reasoning_effort={}", Value::from(effort));
    if !effort.is_empty() {
        args.extend(["-c", &effort_config]);
    }
    args.extend(["--", "-"]);
    args.into_iter().map(str::to_owned).collect()
}

// ---- why it failed ----

pub fn classify(message: &str) -> FailureKind {
    let text = message.to_ascii_lowercase();
    let any = |phrases: &[&str]| phrases.iter().any(|p| has_words(&text, p));
    let auth = [
        "not logged in",
        "login required",
        "please login",
        "please log in",
        "authentication",
        "unauthenticated",
        "unauthorized",
        "invalid api key",
        "token expired",
        "session expired",
    ];
    if any(&auth) || has_status_code(&text, "401") || text.contains("ログイン") || text.contains("認証") {
        return FailureKind::Auth;
    }
    let quota = [
        "rate limit",
        "out of usage",
        "out of extra usage",
        "quota",
        "too many requests",
        "limit reached",
    ];
    if any(&quota)
        || has_status_code(&text, "429")
        || says_usage_limit(&text)
        || says_limit_hit(&text)
        || says_usage_is_up(&text)
        || text.contains("利用上限")
    {
        return FailureKind::Quota;
    }
    FailureKind::Error
}

/// An HTTP status code ("401", "429"), not part of a version ("2.1.401"), a decimal ("1.429", ".401+09:00") or a
/// hyphenated id ("req-429-abc").
fn has_status_code(text: &str, code: &str) -> bool {
    find_words(text, code).any(|at| {
        let before = &text[..at];
        let after = &text[at + code.len()..];
        let in_dotted = before.ends_with('.')
            || (after.strip_prefix('.')).is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()));
        let in_hyphenated = (before.strip_suffix('-')).is_some_and(|b| b.ends_with(is_word))
            || (after.strip_prefix('-')).is_some_and(|r| r.starts_with(is_word));
        !in_dotted && !in_hyphenated
    })
}

/// `/(?<!\bnot your )\busage limit\b/`: Claude Code says "(not your usage limit)" when the server itself is busy.
fn says_usage_limit(text: &str) -> bool {
    find_words(text, "usage limit").any(|at| {
        text[..at]
            .strip_suffix("not your ")
            .is_none_or(|before| before.ends_with(is_word))
    })
}

/// `/\bhit your (?:\w+ )?limit\b/`: "You've hit your limit", "… your session limit", "… your weekly limit".
fn says_limit_hit(text: &str) -> bool {
    let is_limit = |rest: &str| rest.strip_prefix("limit").is_some_and(|r| !r.starts_with(is_word));
    text.match_indices("hit your ").any(|(at, found)| {
        let rest = &text[at + found.len()..];
        let word_less = rest.trim_start_matches(is_word);
        let after_word = word_less.strip_prefix(' ').filter(|_| word_less.len() < rest.len());
        !text[..at].ends_with(is_word) && (is_limit(rest) || after_word.is_some_and(is_limit))
    })
}

/// `/使用量.*上限/`.
fn says_usage_is_up(text: &str) -> bool {
    text.split(['\n', '\r', '\u{2028}', '\u{2029}'])
        .any(|line| line.split_once("使用量").is_some_and(|(_, rest)| rest.contains("上限")))
}

/// The first line of `message` that says something, cut to 160 characters.
pub fn short_reason(message: &str, fallback: &str) -> String {
    message
        .split('\n')
        .map(trim)
        .find(|l| !l.is_empty() && !l.starts_with("WARNING:"))
        .map_or_else(|| fallback.to_owned(), |l| js_head(l, 160))
}

// ---- Claude Code ----

struct ClaudeResult {
    is_error: bool,
    text: String,
}

/// The JSON of `--output-format json`; none when stdout holds none.
fn read_claude(stdout: &str) -> Option<ClaudeResult> {
    let stdout = trim(stdout);
    // Warnings may come before it.
    let said = from_json::<Value>(stdout)
        .ok()
        .or_else(|| stdout.rsplit('\n').find_map(|line| from_json(line).ok()))?;
    if !said.is_object() && !said.is_array() {
        return None;
    }
    let nested_error = said["error"].as_object().and_then(|e| {
        e.get("message")
            .and_then(Value::as_str)
            .or_else(|| e.get("type").and_then(Value::as_str))
    });
    let text = [said["result"].as_str(), said["error"].as_str(), nested_error]
        .into_iter()
        .flatten()
        .next();
    let is_error = said["is_error"] == true || (said["type"] == "error" && said["result"].as_str().is_none());
    Some(ClaudeResult {
        is_error,
        text: text.unwrap_or_default().to_owned(),
    })
}

pub fn parse_claude(stdout: &str) -> Outcome {
    if trim(stdout).is_empty() {
        return Err(Failure::error("応答が空でした"));
    }
    let Some(result) = read_claude(stdout) else {
        return Err(Failure::error("応答の形式が不正です"));
    };
    if result.is_error {
        return Err(Failure::told(&result.text, "実行に失敗しました"));
    }
    if trim(&result.text).is_empty() {
        return Err(Failure::error("応答が空でした"));
    }
    Ok(result.text)
}

// ---- Codex ----

/// Whether an item of `--json` is of a command, a file or a tool: all but those known.
fn is_disallowed_item(kind: &str, web_search: bool) -> bool {
    match kind.to_lowercase().as_str() {
        // "error" is a warning Codex goes on after; what stops it comes as an event `error` or `turn.failed`.
        "agent_message" | "reasoning" | "plan" | "todo_list" | "error" => false,
        "web_search" | "web_search_call" => !web_search,
        _ => true,
    }
}

fn is_disallowed_event(kind: &str) -> bool {
    let kind = kind.to_lowercase();
    [
        "command_execution",
        "exec_command",
        "shell_call",
        "file_change",
        "patch_apply",
    ]
    .iter()
    .any(|k| kind.contains(k))
}

fn message_of(item: &Value) -> Cow<'_, str> {
    if let Some(text) = item["text"].as_str() {
        return text.into();
    }
    let parts = item["content"].as_array().map_or(&[][..], Vec::as_slice);
    let texts: Vec<&str> = parts.iter().filter_map(|p| p["text"].as_str()).collect();
    texts.join("\n").into()
}

#[derive(Default)]
struct CodexEvents {
    saw_json: bool,
    /// It ran a command, or used a file or a tool.
    violated: bool,
    last_message: String,
    error: String,
    completed: bool,
}

fn read_codex(stdout: &str, web_search: bool) -> CodexEvents {
    let mut events = CodexEvents::default();
    for line in stdout.split('\n') {
        let Ok(event) = from_json::<Value>(trim(line)) else {
            continue;
        };
        if !event.is_object() && !event.is_array() {
            continue;
        }
        events.saw_json = true;
        let kind = event["type"].as_str().unwrap_or_default();
        let item = &event["item"];
        let item_kind = item["type"].as_str().unwrap_or_default();
        // Codex 0.180 uses its tools, the search too, from within a call of "exec", which runs no command itself: each
        // tool it uses is told as an item of its own.
        let holds_others = item_kind == "tool_call" && item["tool"] == "exec";
        let is_allowed = item_kind.is_empty() || holds_others || !is_disallowed_item(item_kind, web_search);
        if is_disallowed_event(kind) || !is_allowed {
            events.violated = true;
            return events;
        }
        if item_kind == "agent_message" {
            let text = message_of(item);
            if !trim(&text).is_empty() {
                events.last_message = text.into_owned();
            }
        }
        match kind {
            "error" => {
                if let Some(message) = event["message"].as_str() {
                    events.error = message.to_owned();
                }
            }
            "turn.failed" => {
                if let Some(message) = event["error"]["message"].as_str() {
                    events.error = message.to_owned();
                }
            }
            "turn.completed" => events.completed = true,
            _ => {}
        }
    }
    events
}

/// What `codex exec --json` said. Any sign of a command, a file or a tool is a violation, whatever else it said.
pub fn parse_codex(stdout: &str, web_search: bool) -> Outcome {
    let events = read_codex(stdout, web_search);
    if events.violated {
        return Err(Failure::new(
            FailureKind::CommandViolation,
            "許可されていないコマンドを実行しようとしたため退席にしました",
        ));
    }
    // Codex tells each reconnection as an `error` too, and goes on: a completed turn with a message did not fail.
    if !events.error.is_empty() && !(events.completed && !events.last_message.is_empty()) {
        return Err(Failure::told(&events.error, "実行に失敗しました"));
    }
    if !events.last_message.is_empty() {
        return Ok(events.last_message);
    }
    let plain = trim(stdout);
    if !events.saw_json && !plain.is_empty() {
        return Ok(plain.to_owned());
    }
    Err(Failure::error("応答が空でした"))
}

// ---- running them ----

/// Why a run that ended with an error did so, in the CLI's own words: its JSON when it printed one, else what it printed.
fn error_text(agent: Agent, stdout: &str, stderr: &str) -> String {
    let said = if agent == Agent::Claude {
        read_claude(stdout).map(|r| if r.is_error { r.text } else { String::new() })
    } else {
        let events = read_codex(stdout, true);
        events.saw_json.then_some(events.error)
    };
    match said {
        Some(text) if !text.is_empty() => text,
        Some(_) => stderr.to_owned(),
        None => format!("{stderr}\n{stdout}"),
    }
}

/// How a command that did not start or was not ended by us is told after "発言の生成に失敗しました": "（終了コード 1）", or
/// the system's code, "（EACCES）".
fn ended(e: &ExecError) -> String {
    if let Some(code) = e.exit_code {
        return format!("（終了コード {code}）");
    }
    // gasho-daemon tells why a command did not start with the system's words, "Permission denied (os error 13)".
    let number = (e.message.rsplit_once("(os error ")).and_then(|(_, rest)| rest.split_once(')'));
    let code = match number.map(|(n, _)| n) {
        Some("7") => "E2BIG",
        Some("8") => "ENOEXEC",
        Some("11") => "EAGAIN",
        Some("12") => "ENOMEM",
        Some("13") => "EACCES",
        Some("20") => "ENOTDIR",
        Some("23") => "ENFILE",
        Some("24") => "EMFILE",
        Some("26") => "ETXTBSY",
        _ => return String::new(),
    };
    format!("（{code}）")
}

/// What became of a run of `agent` that failed.
pub fn failed_run(agent: Agent, web_search: bool, timeout_ms: u32, e: &ExecError) -> Failure {
    let (command, name) = match agent {
        Agent::Claude => ("claude", "Claude Code"),
        _ => ("codex", "Codex"),
    };
    // It may have run a command before it failed or was stopped.
    if agent != Agent::Claude
        && let Err(f) = parse_codex(&e.stdout, web_search)
        && f.kind == FailureKind::CommandViolation
    {
        return f;
    }
    // `killed` is also of one that a signal of another ended, which only the message tells apart.
    if e.killed && !e.message.starts_with(&format!("{command} が失敗しました")) {
        return Failure::timeout(timeout_ms.into());
    }
    if e.not_found || e.exit_code == Some(127) {
        return Failure::error(format!("{name} が見つかりません"));
    }
    let fallback = format!("発言の生成に失敗しました{}", ended(e));
    Failure::told(&error_text(agent, &e.stdout, &e.stderr), &fallback)
}

/// One question to Claude Code or Codex.
pub struct Ask<'a> {
    pub config: &'a ModelConfig,
    pub prompt: String,
    pub timeout_ms: u32,
    pub web_search: bool,
}

/// The environment of claude, codex and agy, beside gasho-daemon's own.
pub fn env() -> Vec<(String, String)> {
    vec![("NO_COLOR".into(), "1".into())]
}

pub async fn ask(ask: Ask<'_>, cwd: &Path, stop: &Stop) -> Outcome {
    let ModelConfig {
        agent, model, effort, ..
    } = ask.config;
    let (command, args) = match agent {
        Agent::Claude => ("claude", claude_args(model, effort, ask.web_search)),
        _ => ("codex", codex_args(model, effort, ask.web_search)),
    };
    let options = options(&cwd.to_string_lossy(), ask.prompt, ask.timeout_ms);
    match process::collect(command, args, options, stop).await {
        Ok(out) if *agent == Agent::Claude => parse_claude(&out.stdout),
        Ok(out) => parse_codex(&out.stdout, ask.web_search),
        Err(_) if stop.is_stopped() => Err(Failure::stopped()),
        Err(e) => Err(failed_run(*agent, ask.web_search, ask.timeout_ms, &e)),
    }
}

/// Has Claude Code read the code of `repository`, whichever AI wants to know: Codex reads files outside of it too.
pub async fn read_code(
    reader: &ModelConfig,
    prompt: String,
    timeout_ms: u32,
    repository: &str,
    stop: &Stop,
) -> Outcome {
    let args = code_reader_args(&reader.model, &reader.effort);
    match process::collect("claude", args, options(repository, prompt, timeout_ms), stop).await {
        Ok(out) => parse_claude(&out.stdout),
        Err(_) if stop.is_stopped() => Err(Failure::stopped()),
        Err(e) => Err(failed_run(Agent::Claude, false, timeout_ms, &e)),
    }
}

fn options(cwd: &str, prompt: String, timeout_ms: u32) -> RunOptions {
    RunOptions {
        cwd: Some(cwd.to_owned()),
        env: env(),
        stdin: Some(prompt.into_bytes()),
        timeout_ms: Some(timeout_ms),
        max_output: Some(MAX_OUTPUT),
    }
}

// ---- what the AIs answer ----

/// The single JSON object in `text`, when prose around it may hold braces of its own.
fn unique_json_object(text: &str) -> Option<Map<String, Value>> {
    if let Some(slice) = text.get(text.find('{')?..=text.rfind('}')?)
        && let Ok(obj) = from_json::<Map<String, Value>>(slice)
    {
        return Some(obj);
    }
    let mut found: Option<Map<String, Value>> = None;
    let mut from = 0;
    while let Some(rel) = text[from..].find('{') {
        let start = from + rel;
        let mut stream = serde_json::Deserializer::from_str(&text[start..]).into_iter::<Map<String, Value>>();
        if let Some(Ok(obj)) = stream.next() {
            if found.is_some() {
                return None;
            }
            let end = start + stream.byte_offset();
            found = Some(obj);
            from = end.max(start + 1);
        } else {
            from = start + 1;
        }
    }
    found
}

/// The JSON object in a text, which may be raw JSON (with or without code blocks in its strings), in a code block
/// (`` /```(?:json)?\s*([\s\S]*?)```/i ``) or among words.
fn json_object(text: &str) -> Option<Map<String, Value>> {
    let text = trim(text);
    if let Ok(obj) = from_json::<Map<String, Value>>(text) {
        return Some(obj);
    }
    let fenced = text.split_once("```").and_then(|(_, rest)| {
        let rest = match rest.split_at_checked(4) {
            Some((lang, after)) if lang.eq_ignore_ascii_case("json") => after,
            _ => rest,
        };
        rest.rsplit_once("```")
            .or_else(|| rest.split_once("```"))
            .map(|(inside, _)| trim(inside))
    });
    unique_json_object(fenced.unwrap_or(text))
}

/// Strips a single outer ```` ```markdown … ``` ```` fence when the writer wrapped the whole minutes document in one,
/// leaving inner code blocks untouched.
pub fn unwrap_markdown_fence(text: &str) -> &str {
    let text = trim(text);
    let ticks = text.bytes().take_while(|b| *b == b'`').count();
    if ticks < 3 {
        return text;
    }
    let fence = &text[..ticks];
    let Some((first_line, body_and_end)) = text[ticks..].split_once('\n') else {
        return text;
    };
    let tag = trim(first_line);
    if !tag.is_empty() && !tag.eq_ignore_ascii_case("markdown") && !tag.eq_ignore_ascii_case("md") {
        return text;
    }
    let Some((body, last_line)) = body_and_end.rsplit_once('\n') else {
        return text;
    };
    if trim(last_line) != fence {
        return text;
    }
    let closes_early = body.lines().any(|line| {
        let l = trim(line);
        l.len() >= ticks && l.bytes().all(|b| b == b'`')
    });
    if closes_early { text } else { trim(body) }
}

/// The first three http(s) addresses, as a browser writes them.
fn http_urls<'a>(raw: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut urls: Vec<String> = Vec::new();
    for text in raw {
        let Ok(url) = Url::parse(trim(text)) else { continue };
        if matches!(url.scheme(), "http" | "https") && !urls.iter().any(|u| u == url.as_str()) {
            urls.push(url.into());
            if urls.len() >= MAX_SOURCES {
                break;
            }
        }
    }
    urls
}

fn urls_of(sources: Option<&Value>) -> Vec<String> {
    let sources = sources.and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    http_urls(sources.iter().filter_map(Value::as_str))
}

/// `text`, trimmed; none when nothing is left.
fn said(text: &str) -> Option<String> {
    Some(trim(text)).filter(|t| !t.is_empty()).map(str::to_owned)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Turn {
    pub speech: Option<String>,
    pub monologue: Option<String>,
    /// What it wants to search for.
    pub research: Option<String>,
    /// What it wants to know of the code.
    pub code: Option<String>,
    pub sources: Option<Vec<String>>,
}

/// What an AI said in its turn; none when it is not of the shape it was asked for.
pub fn parse_turn(text: &str) -> Option<Turn> {
    let object = json_object(text)?;
    let field = |key: &str| match object.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(s)) => Some(said(s)),
        Some(_) => None,
    };
    let (speech, monologue, research) = (field("speech")?, field("monologue")?, field("research")?);
    if speech.is_none() && monologue.is_none() {
        return None;
    }
    let sources = urls_of(object.get("sources"));
    Some(Turn {
        speech,
        monologue,
        research,
        code: object.get("code").and_then(Value::as_str).and_then(said),
        sources: (!sources.is_empty()).then_some(sources),
    })
}

/// Who speaks next, by id or name, and the question for that one.
pub fn parse_router(text: &str) -> Option<(String, Option<String>)> {
    let object = json_object(text)?;
    let next = said(object.get("next")?.as_str()?)?;
    Some((next, object.get("prompt").and_then(Value::as_str).and_then(said)))
}

/// What an AI may begin with, and what it searches for first.
#[derive(Clone, Debug, PartialEq)]
pub struct Start {
    pub text: String,
    pub search: Option<String>,
}

/// What the router read of the topic.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Occasion {
    pub text: Option<String>,
    pub for_ideas: bool,
    pub starts: Option<Vec<Start>>,
}

/// What kind of talk the topic is for, and `count` things to begin with; either is none when it is not of the shape
/// asked for.
pub fn parse_opening_occasion(text: &str, count: usize) -> Occasion {
    let Some(object) = json_object(text) else {
        return Occasion::default();
    };
    let field = |start: &Value, key: &str| start[key].as_str().and_then(said);
    let starts = object.get("starts").and_then(Value::as_array).map(|starts| {
        let starts = starts.iter().filter_map(|s| {
            let text = field(s, "start")?;
            let search = field(s, "search");
            Some(Start { text, search })
        });
        starts.take(count).collect::<Vec<_>>()
    });
    Occasion {
        text: object.get("occasion").and_then(Value::as_str).and_then(said),
        for_ideas: object.get("ideas") == Some(&Value::Bool(true)),
        starts: starts.filter(|s| s.len() == count),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub found: bool,
    pub summary: String,
    pub sources: Vec<String>,
}

/// `Boolean(value)`.
fn is_truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// What a search found: from its JSON, or from what it said in its own way.
pub fn parse_research(text: &str) -> Found {
    let all = || js_head(trim(text), 600);
    let Some(object) = json_object(text) else {
        return Found {
            found: !trim(text).is_empty(),
            summary: all(),
            sources: http_urls(addresses(text)),
        };
    };
    let summary = object.get("summary");
    Found {
        found: (object.get("found").and_then(Value::as_bool)).unwrap_or_else(|| is_truthy(summary)),
        summary: summary.and_then(Value::as_str).and_then(said).unwrap_or_else(all),
        sources: urls_of(object.get("sources")),
    }
}

/// `` /https?:\/\/[^\s)>"'\]）」】]+/g ``.
fn addresses(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        loop {
            rest = &rest[rest.find("http")?..];
            let after = rest[4..].strip_prefix('s').unwrap_or(&rest[4..]);
            let Some(host) = after.strip_prefix("://") else {
                rest = &rest[4..];
                continue;
            };
            let len = host
                .find(|c| js::is_space(c) || ")>\"'])）」】".contains(c))
                .unwrap_or(host.len());
            let (address, left) = rest.split_at(rest.len() - host.len() + len);
            rest = left;
            if len > 0 {
                return Some(address);
            }
        }
    })
}
