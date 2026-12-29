// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The end of a job's log of GitHub Actions, up to the step that failed.

use gasho_plugin::daemon::github::{self, ReadOptions};
use gasho_plugin::gh::{cut, repo_arg, says, too_large};
use gasho_plugin::{ExecError, js};
use serde_json::{Value, json};

use super::Answer;
use crate::args;
use crate::core::{KEEP_MAX_SECONDS, failed, large};
use crate::gh::{actions_id_arg, map, own_words};

/// Lines sent to the screen, and characters per line.
const LINES: usize = 100;
const LINE_MAX: usize = 1000;

/// { repo, job } → JobLog. A finished job's log does not change, so it is kept as long as gasho-daemon keeps anything.
pub async fn log(p: &Value) -> Answer {
    let repo = repo_arg(&p["repo"])?;
    let job = actions_id_arg(&p["job"])?;
    let text = read(repo, job).await.map_err(|e| {
        if too_large(&e) {
            own_words("ログが大きすぎて読めませんでした。GitHub で開いてください。")
        } else if e.stderr.contains("HTTP 404") || e.stderr.contains("HTTP 410") {
            own_words("このジョブのログは GitHub にありません。まだ書き終わっていないか、残しておく期限が過ぎました。")
        } else {
            e
        }
    });
    let text = text.map_err(failed(&format!("read the log of job {job}")))?;
    Ok(parse(&text))
}

/// The text of a job's log. `--allow-escape-sequences`: gh 2.97 and later refuse to print the colors of a log without it.
async fn read(repo: &str, job: u64) -> Result<String, ExecError> {
    let path = format!("repos/{repo}/actions/jobs/{job}/logs");
    let options = || ReadOptions {
        max_age_seconds: Some(KEEP_MAX_SECONDS as u32),
        ..large()
    };
    let read = match github::read(args!["api", "--allow-escape-sequences", path], options()).await {
        // An older gh has no such flag (and prints the log as it is).
        Err(e) if says(&e.stderr, "unknown flag") => github::read(args!["api", path], options()).await,
        read => read,
    };
    Ok(read?.stdout)
}

/// `line` without the time GitHub starts each with (2026-11-15T01:00:00.1234567Z).
fn unstamped(line: &str) -> &str {
    const SHAPE: &[u8] = b"0000-00-00T00:00:00";
    let b = line.as_bytes();
    let fits = |(b, s): (&u8, &u8)| if *s == b'0' { b.is_ascii_digit() } else { b == s };
    if b.len() < SHAPE.len() || !b.iter().zip(SHAPE).all(fits) {
        return line;
    }
    let mut rest = &line[SHAPE.len()..];
    if let Some(fraction) = rest.strip_prefix('.') {
        rest = fraction.trim_start_matches(|c: char| c.is_ascii_digit());
        if rest.len() == fraction.len() {
            return line;
        }
    }
    match rest.strip_prefix('Z') {
        Some(rest) => rest.strip_prefix(' ').unwrap_or(rest),
        None => line,
    }
}

/// `line` without the codes that color a terminal's text.
fn uncolored(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find("\u{1b}[") {
        let code = &rest[at + 2..];
        let end = code.trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, ';' | '?'));
        if end.starts_with(|c: char| c.is_ascii_alphabetic()) {
            out.push_str(&rest[..at]);
            rest = &end[1..];
        } else {
            out.push_str(&rest[..at + 2]);
            rest = code;
        }
    }
    out + rest
}

/// GitHub's command that a line is, and its text: ##[error] and ##[warning] are annotations; ##[group] starts a step ("Run
/// npm test") or a part of it.
fn command(line: &str) -> Option<(&str, &str)> {
    let (command, text) = line.strip_prefix("##[")?.split_once(']')?;
    let is_name = !command.is_empty() && command.bytes().all(|b| b.is_ascii_lowercase());
    is_name.then_some((command, text))
}

/// The lines up to the last error, from the start of its step when that is near: what comes after the error is the
/// clean-up of the job (Post Run actions/checkout…), which says nothing of why it failed.
fn parse(text: &str) -> Value {
    let mut all: Vec<&str> = text.strip_prefix('\u{feff}').unwrap_or(text).split('\n').collect();
    let last = all.len() - 1;
    for line in &mut all[..last] {
        *line = line.strip_suffix('\r').unwrap_or(line);
    }
    let all: Vec<String> = all.into_iter().map(|l| uncolored(unstamped(l))).collect();
    let end = all.iter().rposition(|l| !js::trim(l).is_empty()).map_or(0, |i| i + 1);
    let end = all[..end]
        .iter()
        .rposition(|l| l.starts_with("##[error]"))
        .map_or(end, |i| i + 1);
    let start = end.saturating_sub(LINES);
    let step = all[start..end].iter().rposition(|l| l.starts_with("##[group]Run "));
    let start = start + step.unwrap_or(0);
    let lines = all[start..end].iter().filter_map(|raw| {
        let (command, text) = command(raw).unwrap_or(("", raw));
        let level = Some(command).filter(|c| matches!(*c, "error" | "warning" | "group"));
        let line = map([
            ("text", Some(cut(text, LINE_MAX, "").into())),
            ("level", level.map(Into::into)),
        ]);
        (command != "endgroup").then(|| Value::from(line))
    });
    json!({ "lines": lines.collect::<Value>(), "cut": start > 0 })
}
