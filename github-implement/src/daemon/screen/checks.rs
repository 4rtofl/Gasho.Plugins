// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The checks of a pull request's latest commit: how many failed, run and passed, and each with the way to its details. A
//! failed job of GitHub Actions opens to the end of its log.

use std::collections::BTreeSet;

use gasho_plugin::gh::{self, CheckState, parts};
use gasho_plugin::reads::Latest;
use gasho_plugin::tree::{NodeRef, Target, Tone, Tree};
use serde_json::json;

use super::change::{Change, Op};
use super::look::Scope;
use super::model::{Check, Item, Level, Log};

/// Opens and closes a failed job, whose key names it.
pub const LOG: &str = "log";
/// Reads a log again: the job's number follows.
pub const RELOAD_LOG: &str = "reload-log:";
/// Of a log, in pixels: then it scrolls.
const LOG_HEIGHT: u32 = 320;
/// The run of a workflow follows.
pub const RERUN: &str = "rerun";

fn key(job: u64) -> String {
    format!("job:{job}")
}

/// The job of a key.
pub fn job_of(key: Option<&str>) -> Option<u64> {
    key?.strip_prefix("job:")?.parse().ok()
}

impl Check {
    /// The job whose log tells why it failed.
    fn failed_job(&self) -> Option<u64> {
        self.job.filter(|_| self.state == CheckState::Failure)
    }

    /// A check of GitHub Actions has its job's page; the others without a link of their own have the pull request's checks.
    fn link(&self, item: &Item) -> Option<String> {
        let all = self.job.is_none().then(|| format!("{}/checks", item.url));
        self.url.clone().or(all)
    }

    fn of_gh(&self, item: &Item) -> gh::Check {
        gh::Check {
            name: self.name.clone(),
            state: self.state,
            url: self.link(item),
            description: None,
            started_at: None,
        }
    }
}

pub fn checks<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item, open: &BTreeSet<u64>) -> NodeRef<'t> {
    if item.checks.is_empty() {
        return t
            .text("この Pull request の最新のコミットには、チェックがありません。")
            .muted();
    }
    let mut checks: Vec<(usize, &Check)> = item.checks.iter().enumerate().collect();
    checks.sort_by_key(|(_, c)| match c.state {
        CheckState::Failure => 0,
        CheckState::Pending => 1,
        _ => 2,
    });
    let counted: Vec<gh::Check> = item.checks.iter().map(|c| c.of_gh(item)).collect();
    let rows = checks.into_iter().map(|(i, c)| match c.failed_job() {
        Some(job) => failed(t, s, item, c, job, open.contains(&job)),
        // Two of the same name may be of a check and of a status.
        None => parts::check_row(t, &counted[i])
            .tooltip(&c.name)
            .key(format!("{}:{i}", c.name)),
    });
    let rows: Vec<_> = rows.collect();
    t.column([t.row(parts::check_counts(t, &counted)), t.rows(rows)])
}

fn failed<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item, c: &Check, job: u64, open: bool) -> NodeRef<'t> {
    let again = c.run.map(|run| {
        let button = t
            .button("再実行", s.to(format!("{RERUN}:{run}")))
            .icon("rotate-ccw")
            .ghost();
        let button = button.tooltip("このワークフローの失敗したジョブを、すべて再実行する");
        s.runs(button, &format!("rerun:{run}"))
    });
    let there = c.link(item).map(|url| {
        t.button("", Target::url(url))
            .icon("external-link")
            .ghost()
            .tooltip("GitHub で開く")
    });
    let under = match s.page.logs.get(&job).filter(|_| open) {
        Some(read) => log(t, s, read, job),
        None => Vec::new(),
    };
    t.disclosure(&c.name, under)
        .icon(parts::check(c.state).icon())
        .trailing(again.into_iter().chain(there))
        .when(open, NodeRef::open)
        .on_toggle(s.to(LOG))
        .key(key(job))
}

/// The end of a failed job's log, from its last line, where the error is.
fn log<'t>(t: &'t Tree, s: &Scope<'_>, read: &Latest<Log>, job: u64) -> Vec<NodeRef<'t>> {
    let mut parts = Vec::new();
    if let Some(error) = &read.error {
        let again = t.button("読み直す", s.to(format!("{RELOAD_LOG}{job}")));
        parts.push(t.callout(Tone::Danger, error, [again.when(read.reading, NodeRef::busy)]));
    }
    match read.value.as_deref() {
        None if read.reading => parts.push(t.progress("ログを読み込み中")),
        None => {}
        Some(log) if log.lines.is_empty() => parts.push(t.text("ログは空です。").muted()),
        Some(log) => {
            if log.cut {
                parts.push(t.text("ログの末尾です。前の部分は GitHub で読めます。").small());
            }
            let lines: Vec<&str> = log.lines.iter().map(|l| &*l.text).collect();
            let tones = log.lines.iter().zip(0..).filter_map(|(l, n)| match l.level? {
                Level::Error => Some((n, Tone::Danger)),
                Level::Warning => Some((n, Tone::Warning)),
                Level::Group => None,
            });
            let code = tones.fold(t.code(lines.join("\n")), |code, (n, tone)| code.line_tone(n, tone));
            parts.push(t.scroll(code, Some(LOG_HEIGHT)).follow_end());
        }
    }
    parts
}

/// Runs the failed jobs of the run `run` again.
pub fn rerun(s: &Scope<'_>, item: &Item, run: u64) -> Option<Change> {
    let check = item.checks.iter().find(|c| c.run == Some(run))?;
    let summary = format!(
        "{} の失敗したジョブを再実行する（{} のワークフロー）",
        s.id(),
        check.name
    );
    let op = Op::new("rerun", json!({ "run": run }), summary);
    Some(Change::new(
        format!("rerun:{run}"),
        op,
        "失敗したジョブを再実行しました",
    ))
}
