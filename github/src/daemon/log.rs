// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The end of a failed job's log, from its text as GitHub gives it: each line with the time it was written, colors, and
//! markers ("##[group]…", "##[error]…").

use gasho_plugin::gh::cut;
use gasho_plugin::js;

/// Lines sent of a log, and characters of one.
const LINES: usize = 80;
const LINE_MAX: usize = 500;

struct Line {
    /// ms since the epoch, to the second; none without a timestamp.
    at: Option<i64>,
    text: String,
}

/// The timestamp a line starts with ("2026-11-17T10:00:04.1000000Z "), to the second and without the Z, and what
/// follows it.
fn stamp(line: &str) -> Option<(&str, &str)> {
    let line = line.strip_prefix('\u{feff}').unwrap_or(line);
    let time = line.get(..19)?;
    let like = |(b, p): (u8, u8)| if p == b'0' { b.is_ascii_digit() } else { b == p };
    if !time.bytes().zip(*b"0000-00-00T00:00:00").all(like) {
        return None;
    }
    let mut rest = &line[19..];
    if let Some(fraction) = rest.strip_prefix('.') {
        let after = fraction.trim_start_matches(|c: char| c.is_ascii_digit());
        if after.len() < fraction.len() {
            rest = after;
        }
    }
    let rest = rest.strip_prefix('Z')?;
    Some((time, rest.strip_prefix(' ').unwrap_or(rest)))
}

/// The length of the escape sequence (a color, say) or the control character that `bytes` starts with; the tab is none.
fn escape(bytes: &[u8]) -> Option<usize> {
    let run = |from: usize, of: std::ops::RangeInclusive<u8>| {
        from + bytes[from..].iter().take_while(|b| of.contains(b)).count()
    };
    match bytes {
        [0x1b, b'[', ..] => {
            let last = run(run(2, b'0'..=b'?'), b' '..=b'/');
            let whole = bytes.get(last).is_some_and(|b| (b'@'..=b'~').contains(b));
            Some(if whole { last + 1 } else { 2 })
        }
        [0x1b, b']', rest @ ..] => {
            let end = rest.iter().position(|b| matches!(b, 0x07 | 0x1b)).map(|n| n + 2);
            Some(match end.map(|n| (n, &bytes[n..])) {
                Some((n, [0x07, ..])) => n + 1,
                Some((n, [0x1b, b'\\', ..])) => n + 2,
                _ => 2,
            })
        }
        [0x1b, b'@'..=b'_', ..] => Some(2),
        [0x00..=0x08 | 0x0b..=0x1f | 0x7f, ..] => Some(1),
        _ => None,
    }
}

fn without_escapes(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let (mut copied, mut at) = (0, 0);
    while at < bytes.len() {
        match escape(&bytes[at..]) {
            // It starts and ends with ASCII, so between characters.
            Some(n) => {
                out.push_str(&text[copied..at]);
                at += n;
                copied = at;
            }
            None => at += 1,
        }
    }
    out.push_str(&text[copied..]);
    out
}

fn lines_of(log: &str) -> Vec<Line> {
    log.split('\n')
        .map(|line| {
            let (at, text) = match stamp(line) {
                Some((time, rest)) => (js::time(&format!("{time}Z")), rest),
                None => (None, line),
            };
            // The "\r" of a line's end is one of the control characters.
            Line {
                at,
                text: without_escapes(text),
            }
        })
        .collect()
}

const CLEANUP: &str = "Post job cleanup.";

fn starts_step(text: &str) -> bool {
    text.starts_with("##[group]Run ") || text.starts_with("##[start-action ") || text == CLEANUP
}

fn is_error(line: &Line) -> bool {
    line.text.starts_with("##[error]")
}

/// Where the job's own steps start among `lines`: "##[group]Run …" and "Post job cleanup.", but those of the steps of
/// a composite action, which newer runners put between "##[start-action …]" and "##[end-action …]".
fn job_step_starts(lines: &[&Line]) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut depth = 0_usize;
    for (i, line) in lines.iter().enumerate() {
        if line.text.starts_with("##[start-action ") {
            depth += 1;
        } else if line.text.starts_with("##[end-action ") {
            depth = depth.saturating_sub(1);
        } else if depth == 0 && starts_step(&line.text) {
            starts.push(i);
        }
    }
    starts
}

/// The lines of the step that ran from `start` to `end` and failed; none when nothing is written there.
fn step_part(lines: &[Line], start: i64, end: i64) -> Option<Vec<&Line>> {
    // The step's times are to the second: its lines are those of [start, end + 1 s). Steps that ran in its first second
    // before it, and in its last second after it (one of `if: failure()` that fails too), are inside as well. Those
    // before it succeeded, so its error is the first, and it is the last of the job's steps to start before that.
    // Its script may print "::group::Run …" too, so only starts in those seconds are taken for those of other steps.
    let inside: Vec<&Line> = lines
        .iter()
        .filter(|l| l.at.is_some_and(|at| at >= start && at < end + 1000))
        .collect();
    let starts = job_step_starts(&inside);
    let mut opening = starts.iter().copied().filter(|i| inside[*i].at < Some(start + 1000));
    let error = inside.iter().position(|l| is_error(l));
    let first = match error {
        Some(error) => opening.rfind(|i| *i < error),
        None => opening.next(),
    };
    // None is before 0.
    let next = starts
        .iter()
        .copied()
        .find(|i| Some(*i) > error.max(first) && inside[*i].at >= Some(end));
    let mut part = inside[first.unwrap_or(0)..next.unwrap_or(inside.len())].to_vec();
    // The steps of a composite action start with "##[group]Run " too, and run until the one that fails: the step ends
    // at the first start after its last error (else after its own start).
    let last_error = part.iter().rposition(|l| is_error(l)).unwrap_or(0);
    let after = (last_error + 1..part.len()).find(|i| starts_step(&part[*i].text));
    part.truncate(after.unwrap_or(part.len()));
    part.iter().any(|l| !js::trim(&l.text).is_empty()).then_some(part)
}

/// A line as it is shown; none for a marker.
fn shown(text: &str) -> Option<String> {
    let marker = text == "##[endgroup]" || text.starts_with("##[start-action ") || text.starts_with("##[end-action ");
    if marker {
        return None;
    }
    let text = text.strip_prefix("##[group]").unwrap_or(text);
    let told = [
        ("##[error]", "Error: "),
        ("##[warning]", "Warning: "),
        ("##[notice]", "Notice: "),
    ];
    let text = told
        .iter()
        .find_map(|(mark, word)| Some(format!("{word}{}", text.strip_prefix(mark)?)))
        .unwrap_or_else(|| text.to_owned());
    Some(cut(&text, LINE_MAX, "…"))
}

/// The end of a failed job's log: the part of the first step that failed (its lines, by the step's start and end, from
/// its "##[group]Run …" to the next step or the cleanup after its last error), else of the whole log. Timestamps,
/// colors and GitHub's markers go.
pub fn log_tail(log: &str, started: Option<&str>, completed: Option<&str>) -> Vec<String> {
    let lines = lines_of(log);
    let part = started
        .and_then(js::time)
        .zip(completed.and_then(js::time))
        .and_then(|(start, end)| step_part(&lines, start, end));
    let mut shown: Vec<String> = part
        .unwrap_or_else(|| lines.iter().collect())
        .into_iter()
        .filter_map(|l| shown(&l.text))
        .collect();
    while shown.last().is_some_and(|l| js::trim(l).is_empty()) {
        shown.pop();
    }
    shown.split_off(shown.len().saturating_sub(LINES))
}
