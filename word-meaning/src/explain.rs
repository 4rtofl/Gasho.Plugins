// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The meaning of a word selected in one of Claude's answers, in the text around it: as src/daemon/explain.ts of the
//! daemon.js of plugin API 1. A Claude Code started with -p in this plugin's own folder (host.data-dir, where
//! gasho-daemon does not take it for a session) is asked, with no tools and no hooks, and a short system prompt in
//! place of Claude Code's.
//!
//! The lengths are counted as JavaScript counts them (UTF-16), as gasho-plugin.json's contextChars and the web part of
//! plugin API 1 do: an emoji is two.

use gasho_plugin::PluginError;
use gasho_plugin::daemon::{host, process};
use gasho_plugin::error::ExecError;
use serde_json::Value;

/// The longest text that is taken for a word, in code points: longer ones are sentences.
pub const MAX_WORD: usize = 40;
/// The range of the setting contextChars (gasho-plugin.json): the word and the text around it given to Claude Code.
pub const CONTEXT_DEFAULT: usize = 600;
pub const CONTEXT_MAX: usize = 4000;
/// A longer answer is cut: one sentence was asked for.
pub const MEANING_CHARS: usize = 300;
/// How long Claude Code may take; the method waits 60 s (gasho-plugin.json).
const RUN_MS: u32 = 50_000;
const MODELS: [&str; 2] = ["haiku", "sonnet"];

const SYSTEM_PROMPT: &str = "You explain words to someone reading an answer of a coding agent. Answer with the explanation only: no preface, no quotes, no Markdown.";

/// Whether text selected in an answer (trimmed) is a word to look up.
pub fn is_word(text: &str) -> bool {
    !text.is_empty() && text.chars().count() <= MAX_WORD && !text.contains('\n')
}

/// The length of a text in JavaScript's characters (UTF-16 code units).
pub fn js_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn is_high_surrogate(c: u16) -> bool {
    (0xd800..=0xdbff).contains(&c)
}

fn is_low_surrogate(c: u16) -> bool {
    (0xdc00..=0xdfff).contains(&c)
}

/// The last `n` characters of `text` (UTF-16), without half of a surrogate pair.
pub fn js_tail(text: &str, n: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut from = units.len().saturating_sub(n);
    if from < units.len() && is_low_surrogate(units[from]) {
        from += 1;
    }
    String::from_utf16_lossy(&units[from..])
}

/// The first `n` characters of `text` (UTF-16), without half of a surrogate pair.
pub fn js_head(text: &str, n: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut to = n.min(units.len());
    if to > 0 && to < units.len() && is_high_surrogate(units[to - 1]) {
        to -= 1;
    }
    String::from_utf16_lossy(&units[..to])
}

/// The setting contextChars, a whole number in its range, its default when it is not a number.
pub fn context_chars_of(v: Option<&Value>) -> usize {
    match v.and_then(Value::as_f64) {
        Some(n) if n.is_finite() => n.round().clamp(0.0, CONTEXT_MAX as f64) as usize,
        _ => CONTEXT_DEFAULT,
    }
}

fn model_of(v: Option<&Value>) -> &'static str {
    let model = v.and_then(Value::as_str).unwrap_or_default();
    MODELS.into_iter().find(|m| *m == model).unwrap_or("haiku")
}

/// The text given with the word: `chars` characters with the word, half before it and half after; when one side has
/// less, the other gets the rest. An emoji's surrogate pair is not cut in two.
pub fn around_of(before: &str, word: &str, after: &str, chars: usize) -> (String, String) {
    let (b, a) = (js_len(before), js_len(after));
    let room = chars.saturating_sub(js_len(word));
    let half = room / 2;
    let after_chars = a.min(room - b.min(half));
    let before_chars = b.min(room - after_chars);
    (js_tail(before, before_chars), js_head(after, after_chars))
}

/// What Claude Code is asked: the word, marked in the text around it ("…" where the text was cut).
fn prompt_of(word: &str, around: &(String, String), cut: (bool, bool)) -> String {
    let passage = format!(
        "{}{}<selected>{word}</selected>{}{}",
        if cut.0 { "…" } else { "" },
        around.0,
        around.1,
        if cut.1 { "…" } else { "" }
    );
    [
        format!("In one short sentence, explain what \"{word}\" means in the passage below, where it is marked with <selected>."),
        "Write it in the language of the passage, for someone who does not know the word, and fit it to how the passage uses it.".into(),
        String::new(),
        "<passage>".into(),
        passage,
        "</passage>".into(),
    ]
    .join("\n")
}

/// Claude Code's arguments: no tools, hooks, MCP servers, skills or saved session, so it only answers. A low effort
/// thinks less, so that the meaning comes sooner.
pub fn args_of(prompt: &str, model: &str) -> Vec<String> {
    [
        "-p",
        prompt,
        "--model",
        model,
        "--effort",
        "low",
        "--output-format",
        "json",
        "--system-prompt",
        SYSTEM_PROMPT,
        "--tools",
        "",
        "--strict-mcp-config",
        "--disable-slash-commands",
        "--no-session-persistence",
        "--settings",
        r#"{"disableAllHooks":true}"#,
    ]
    .map(String::from)
    .to_vec()
}

/// What Claude Code answered (`--output-format json`: its `result`, on one line, and whether it is an error), none when
/// stdout is not that.
fn result_of(stdout: &str) -> Option<(String, bool)> {
    let Ok(Value::Object(out)) = serde_json::from_str::<Value>(stdout) else {
        return None;
    };
    let text = out
        .get("result")
        .and_then(Value::as_str)
        .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
        .unwrap_or_default();
    Some((text, out.get("is_error") == Some(&Value::Bool(true))))
}

fn not_explained(why: &str) -> PluginError {
    // "Not logged in · Please run /login", "Invalid API key · Please run /login": pressing again does not help.
    if why.contains("/login") {
        return PluginError::user(
            "このマシンの Claude Code にログインしてから、もう一度調べてください（claude を開いて /login）。",
        );
    }
    if why.is_empty() {
        PluginError::user("意味を調べられませんでした。")
    } else {
        PluginError::user(format!("意味を調べられませんでした（{}）。", js_head(why, 200)))
    }
}

/// The meaning in what Claude Code answered.
fn meaning_of(stdout: &str) -> Result<String, PluginError> {
    let Some((text, is_error)) = result_of(stdout) else {
        return Err(PluginError::user("Claude Code の答えを読めませんでした。"));
    };
    if is_error {
        return Err(not_explained(&text));
    }
    if text.is_empty() {
        return Err(PluginError::user("Claude Code が意味を答えませんでした。"));
    }
    Ok(if js_len(&text) > MEANING_CHARS {
        format!("{}…", js_head(&text, MEANING_CHARS))
    } else {
        text
    })
}

/// Why Claude Code gave no answer, for the person.
fn failure(e: &ExecError) -> PluginError {
    if e.killed {
        return PluginError::user("意味を、時間内に調べられませんでした。");
    }
    if e.not_found || e.exit_code == Some(127) {
        return PluginError::user("Claude Code が見つかりません（gasho-daemon の GASHO_CLAUDE_BIN）。");
    }
    // A Claude Code that fails (not logged in, a usage limit) exits with 1 and says why in its JSON on stdout, often
    // with nothing on stderr.
    let why = match result_of(&e.stdout) {
        Some((text, _)) if !text.is_empty() => text,
        Some(_) => e.stderr.clone(),
        None if !e.stderr.is_empty() => e.stderr.clone(),
        None => e.stdout.clone(),
    };
    not_explained(why.trim().lines().next().unwrap_or_default())
}

/// The params of `meaning` (the word, and the text before and after it): JSON from the app or the popup.
pub fn params_of(params: &str) -> Result<(String, String, String), PluginError> {
    let params: Value = serde_json::from_str(params).unwrap_or(Value::Null);
    let word = params
        .get("word")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|w| is_word(w));
    let Some(word) = word else {
        return Err(PluginError::user("選んだ語が正しくありません。"));
    };
    let text = |key: &str| {
        params
            .get(key)
            .and_then(Value::as_str)
            .filter(|t| js_len(t) <= CONTEXT_MAX)
    };
    let (Some(before), Some(after)) = (text("before"), text("after")) else {
        return Err(PluginError::user("語の前後の文が正しくありません。"));
    };
    Ok((word.to_owned(), before.to_owned(), after.to_owned()))
}

/// The meaning of `word` in the text around it, asked of the model of the settings.
pub async fn explain(word: &str, before: &str, after: &str) -> Result<String, PluginError> {
    // The settings change when the setting does: read at each call.
    let settings = host::settings();
    let around = around_of(before, word, after, context_chars_of(settings.get("contextChars")));
    let cut = (js_len(&around.0) < js_len(before), js_len(&around.1) < js_len(after));
    let prompt = prompt_of(word, &around, cut);
    let dir = host::data_dir();
    // gasho-daemon opens the data-dir for the component; it may not be made yet. Claude Code then fails, and says so.
    let _ = std::fs::create_dir_all(&dir);
    let options = process::RunOptions {
        cwd: Some(dir),
        timeout_ms: Some(RUN_MS),
        max_output: Some(1024 * 1024),
        ..Default::default()
    };
    match process::run("claude", args_of(&prompt, model_of(settings.get("model"))), options).await {
        Ok(out) => meaning_of(&out.stdout),
        Err(e) => Err(failure(&e)),
    }
}
