// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Actions: the repository's runs, filtered by workflow and branch (the session's branch one press away), and one run
//! with its jobs, steps and the end of a failed job's log, at its latest attempt or an earlier one. While a run shown is
//! going, both read again by themselves.

use std::collections::BTreeSet;
use std::time::Duration;

use gasho_plugin::js;
use gasho_plugin::reads::Reads;
use gasho_plugin::time;
use gasho_plugin::tree::{EventValue, Icon, NodeRef, SelectOption, Tone, Tree, UiEvent};
use gasho_plugin::view::{Screen, ViewContext};

use super::{Ask, Folds, Params, Place, Shown, Shows, ago, empty, small, typed};
use crate::data::{Job, Run, RunDetail, RunState, Runs};

/// How often a panel reads again while a run it shows is going.
const LIVE: Duration = Duration::from_secs(15);
/// How many nodes the steps and the logs of the jobs take at most: a tree has 10,000, and a run may have hundreds of jobs.
const STEP_NODES: usize = 6_000;
/// As high as a log is before it scrolls, in pixels.
const LOG_HEIGHT: u32 = 384;

gasho_plugin::part_static! {
    static RUNS: Reads<Ask, Runs> = Reads::new(|ask: Ask, fresh| async move {
        typed::<Runs>(crate::runs(&ask.repo, &ask.params(fresh)).await)
    })
    .every(|_, read| read?.runs.iter().any(|r| is_running(r.state)).then_some(LIVE))
    .shows_time();
    static RUN: Reads<Ask, RunDetail> = Reads::new(|ask: Ask, fresh| async move {
        typed::<RunDetail>(crate::run(&ask.repo, &ask.params(fresh)).await)
    })
    .every(|_, read| is_running(read?.run.state).then_some(LIVE))
    .shows_time();
}

fn is_running(state: RunState) -> bool {
    matches!(state, RunState::InProgress | RunState::Queued | RunState::Waiting)
}

fn label(state: RunState) -> &'static str {
    match state {
        RunState::Success => "成功",
        RunState::Failure => "失敗",
        RunState::Cancelled => "取り消し",
        RunState::Skipped => "スキップ",
        RunState::Neutral => "完了",
        RunState::InProgress => "実行中",
        RunState::Queued => "待ち",
        RunState::Waiting => "承認待ち",
        RunState::ActionRequired => "承認が必要",
    }
}

fn icon(state: RunState) -> Icon {
    let (name, tone) = match state {
        RunState::Success => ("circle-check", Tone::Success),
        RunState::Failure => ("circle-x", Tone::Danger),
        RunState::Cancelled => ("circle-slash", Tone::Neutral),
        RunState::Skipped | RunState::Neutral => ("circle-minus", Tone::Neutral),
        RunState::InProgress => ("loader-circle", Tone::Warning),
        RunState::Queued => ("circle-dashed", Tone::Warning),
        RunState::Waiting => ("clock", Tone::Warning),
        RunState::ActionRequired => ("circle-alert", Tone::Warning),
    };
    Icon::new(name).tone(tone).label(label(state))
}

/// What set a run off.
fn event(name: &str) -> &str {
    match name {
        "pull_request" | "pull_request_target" => "Pull request",
        "workflow_dispatch" => "手動",
        "schedule" => "定期",
        "release" => "リリース",
        "workflow_run" => "ほかの実行のあと",
        "merge_group" => "マージキュー",
        other => other,
    }
}

/// "1分23秒", "45秒", "2時間5分": from `from` to `to`, or to now while it runs.
fn duration(from: Option<&String>, to: Option<&String>, running: bool) -> Option<String> {
    let from = js::time(from?)?;
    let to = match to {
        Some(to) => js::time(to)?,
        None if running => i64::try_from(time::now()).ok()?,
        None => return None,
    };
    let s = to.checked_sub(from).filter(|ms| *ms >= 0)?.saturating_add(500) / 1000;
    let (m, h) = (s / 60, s / 3600);
    Some(match (h, m % 60, s % 60) {
        (0, 0, s) => format!("{s}秒"),
        (0, m, 0) => format!("{m}分"),
        (0, m, s) => format!("{m}分{s}秒"),
        (h, 0, _) => format!("{h}時間"),
        (h, m, _) => format!("{h}時間{m}分"),
    })
}

/// A run's workflow, also when GitHub could not read the name in its file.
fn workflow_name(run: &Run) -> &str {
    match run.workflow.as_str() {
        "" => "ワークフロー",
        name => name,
    }
}

fn numbered(run: &Run) -> String {
    let number = run.number.map(|n| format!(" #{n}")).unwrap_or_default();
    format!("{}{number}", workflow_name(run))
}

fn title(run: &Run) -> &str {
    match run.title.as_str() {
        "" => workflow_name(run),
        title => title,
    }
}

/// What a run says under its title.
fn about<'t>(t: &'t Tree, run: &Run) -> Vec<NodeRef<'t>> {
    let running = is_running(run.state);
    let mut about = vec![small(t, numbered(run))];
    about.extend(run.branch.as_ref().map(|b| t.text(b).mono()));
    about.push(small(t, event(&run.event)));
    let state = if run.startup_failure {
        "始められなかった"
    } else {
        label(run.state)
    };
    about.push(small(t, state).tone(match run.state {
        RunState::Failure => Tone::Danger,
        RunState::ActionRequired => Tone::Warning,
        _ if running => Tone::Warning,
        _ => Tone::Neutral,
    }));
    // A run waiting for approval, or whose workflow could not start, has not run at all.
    if run.state != RunState::ActionRequired && !run.startup_failure {
        let from = run.started_at.as_ref().unwrap_or(&run.created_at);
        let to = run.updated_at.as_ref().filter(|_| !running);
        about.extend(duration(Some(from), to, running).map(|took| small(t, took)));
    }
    about.extend(ago(t, Some(&run.created_at)));
    let again = run.attempt.filter(|n| *n > 1);
    about.extend(again.map(|n| small(t, format!("{n} 回目"))));
    about
}

/// The filters of the list, which one of its runs keeps to go back with.
struct Filters {
    workflow: String,
    branch: String,
}

impl Filters {
    fn of(context: &ViewContext) -> Self {
        Self {
            workflow: context.param("workflow").unwrap_or_default(),
            branch: context.param("branch").unwrap_or_default(),
        }
    }

    fn params(&self) -> [(&'static str, &str); 2] {
        [("workflow", &self.workflow), ("branch", &self.branch)]
    }
}

impl Shows for Runs {
    const ONE: bool = false;

    fn reads() -> Reads<Ask, Self> {
        RUNS.with(Reads::clone)
    }

    fn params(context: &ViewContext, _place: &Place) -> Option<Params> {
        let filters = Filters::of(context);
        Some(vec![("workflow", filters.workflow), ("branch", filters.branch)])
    }

    fn draw<'t>(t: &'t Tree, shown: &Shown<'_, Self>) -> NodeRef<'t> {
        let on_github = shown.place.repo.as_ref().ok();
        shown.head(t, "Actions", on_github.map(|r| format!("{}/actions", r.url())), None);
        let filters = Filters::of(&shown.context);
        let read = shown.read.value.as_ref();
        let mut under = vec![choices(t, shown, &filters)];
        under.extend(shown.status(t, ""));
        if let Some(read) = read {
            if read.runs.is_empty() {
                let filtered = !filters.workflow.is_empty() || !filters.branch.is_empty();
                under.push(empty(
                    t,
                    if filtered {
                        "この条件の実行はありません。"
                    } else {
                        "まだ実行がありません。"
                    },
                ));
            } else {
                let row = |run: &Run| {
                    let id = run.id.to_string();
                    let [workflow, branch] = filters.params();
                    t.item(title(run))
                        .wrap()
                        .icon(icon(run.state))
                        .meta(about(t, run))
                        .press(shown.target("actions", &[("id", &id), workflow, branch]))
                        .key(id)
                };
                under.push(t.rows(read.runs.iter().map(row)));
            }
            if read.truncated {
                let first = read.runs.len();
                let first = format!("新しいものから {first} 件を表示しています。すべては GitHub で見られます。");
                under.push(small(t, first));
            }
            if read.runs.iter().any(|r| is_running(r.state)) {
                under.push(small(t, "実行中のものがあるあいだ、15 秒ごとに読み直します。"));
            }
        }
        under.extend(shown.read.loaded_at(t));
        // Each choice has a place of its own to scroll.
        let key = format!("runs {} {}", filters.workflow, filters.branch);
        shown.tabbed(t, t.column(under)).key(key)
    }

    fn handle(event: &UiEvent, shown: &Shown<'_, Self>, screen: &Screen) {
        let mut filters = Filters::of(&shown.context);
        match (event.action.as_str(), &event.value) {
            ("workflow", EventValue::Text(id)) => filters.workflow.clone_from(id),
            ("branch", EventValue::Text(name)) => filters.branch.clone_from(name),
            ("this-branch", _) => {
                let here = shown.place.branch(&shown.context).unwrap_or_default();
                filters.branch = if filters.branch == here { String::new() } else { here };
            }
            _ => return,
        }
        screen.replace_panel("actions", &shown.place.params(&filters.params()));
    }
}

/// The selects of the workflow and the branch, and the button of the session's branch.
fn choices<'t>(t: &'t Tree, shown: &Shown<'_, Runs>, filters: &Filters) -> NodeRef<'t> {
    let read = shown.read.value.as_ref();
    let workflow = |w: &crate::data::Workflow| {
        let off = if w.active { "" } else { "（無効）" };
        SelectOption::new(w.id.to_string(), format!("{}{off}", w.name))
    };
    let workflows = read.iter().flat_map(|r| &r.workflows).map(workflow);
    let workflows = [SelectOption::new("", "すべてのワークフロー")]
        .into_iter()
        .chain(workflows);
    // The branches to choose from: the session's, the one chosen, and those of the runs of any branch.
    let mut branches: Vec<&String> = Vec::new();
    let chosen = Some(&filters.branch).filter(|b| !b.is_empty());
    let here = shown.place.branch(&shown.context);
    let here = here.as_ref();
    for branch in here
        .into_iter()
        .chain(chosen)
        .chain(read.iter().flat_map(|r| &r.branches))
    {
        if !branches.contains(&branch) {
            branches.push(branch);
        }
    }
    let branches = branches.into_iter().map(|b| SelectOption::new(b, b));
    let branches = [SelectOption::new("", "すべてのブランチ")].into_iter().chain(branches);
    let mut choices = vec![
        t.select("workflow", "ワークフロー", &filters.workflow, workflows)
            .on_change("workflow"),
        t.select("branch", "ブランチ", &filters.branch, branches)
            .on_change("branch"),
    ];
    choices.extend(here.map(|here| {
        t.button("このブランチ", "this-branch")
            .icon("git-branch")
            .tooltip(format!("このセッションのブランチ（{here}）の実行だけにする"))
            .pressed(filters.branch == *here)
    }));
    t.row(choices)
}

/// A run's number and its attempt, of the params.
fn asked(context: &ViewContext) -> (Option<String>, Option<String>) {
    let digits = |name: &str, most: usize| {
        let given = context.param(name)?;
        ((1..=most).contains(&given.len()) && given.bytes().all(|b| b.is_ascii_digit())).then_some(given)
    };
    (digits("id", 16), digits("attempt", 4))
}

impl Shows for RunDetail {
    const ONE: bool = true;

    fn reads() -> Reads<Ask, Self> {
        RUN.with(Reads::clone)
    }

    fn params(context: &ViewContext, _place: &Place) -> Option<Params> {
        let (id, attempt) = asked(context);
        Some(vec![("id", id?), ("attempt", attempt.unwrap_or_default())])
    }

    fn draw<'t>(t: &'t Tree, shown: &Shown<'_, Self>) -> NodeRef<'t> {
        let read = shown.read.value.as_ref();
        let (id, _) = asked(&shown.context);
        let title = read.map_or("Actions の実行".into(), |r| numbered(&r.run));
        // gh gives an earlier attempt's url with its /attempts/<n>.
        let url = read.map(|r| r.run.url.clone()).or_else(|| {
            let repo = shown.place.repo.as_ref().ok()?;
            Some(format!("{}/actions/runs/{}", repo.url(), id.as_ref()?))
        });
        let back = shown.target("actions", &Filters::of(&shown.context).params());
        shown.head(t, &title, url, Some(back));
        let mut under = shown.status(t, "実行の番号が正しくありません。");
        if let Some(read) = read {
            let run = &read.run;
            let head = t
                .item(self::title(run))
                .wrap()
                .icon(icon(run.state))
                .meta(about(t, run));
            under.push(t.rows([head.key("run")]));
            under.extend(attempts(t, read));
            if read.jobs.is_empty() {
                under.push(empty(t, no_jobs(run)));
            } else {
                under.extend(jobs(t, &read.jobs, shown.folds));
            }
            if is_running(run.state) {
                under.push(small(t, "実行が終わるまで、15 秒ごとに読み直します。"));
            }
        }
        under.extend(shown.read.loaded_at(t));
        t.column(under).key(format!("run {}", id.unwrap_or_default()))
    }

    fn handle(event: &UiEvent, shown: &Shown<'_, Self>, screen: &Screen) {
        let ("attempt", EventValue::Text(attempt)) = (event.action.as_str(), &event.value) else {
            return;
        };
        let latest = shown.read.value.as_deref().map(latest).unwrap_or_default().to_string();
        // The latest one is that of a link without it.
        let attempt = if *attempt == latest { "" } else { attempt };
        let id = asked(&shown.context).0.unwrap_or_default();
        let filters = Filters::of(&shown.context);
        let [workflow, branch] = filters.params();
        let params = [("id", id.as_str()), ("attempt", attempt), workflow, branch];
        screen.replace_panel(&shown.context.id, &shown.place.params(&params));
    }
}

fn latest(read: &RunDetail) -> u64 {
    read.attempts.or(read.run.attempt).unwrap_or(1)
}

/// The select of the attempt, of a run that was run again.
fn attempts<'t>(t: &'t Tree, read: &RunDetail) -> Option<NodeRef<'t>> {
    let latest = latest(read);
    if latest < 2 {
        return None;
    }
    let option = |n: u64| {
        let last = if n == latest { "（最新）" } else { "" };
        SelectOption::new(n.to_string(), format!("{n} 回目{last}"))
    };
    let shown = read.run.attempt.unwrap_or(latest).to_string();
    let options = (1..=latest).rev().map(option);
    Some(t.select("attempt", "実行した回", shown, options).on_change("attempt"))
}

/// What a run without jobs says: why there are none.
fn no_jobs(run: &Run) -> &'static str {
    match run.state {
        _ if run.startup_failure => "実行を始められませんでした。理由は GitHub で見られます。",
        RunState::ActionRequired => "GitHub で承認されると、ジョブが始まります。",
        RunState::Cancelled => "ジョブが始まる前に取り消されました。",
        state if is_running(state) => "ジョブはまだありません。",
        _ => "ジョブはありません。",
    }
}

/// The jobs, those that failed or run open. Of more steps than a tree has room for, a job has them once it is opened.
fn jobs<'t>(t: &'t Tree, jobs: &[Job], folds: &Folds) -> Vec<NodeRef<'t>> {
    let opens = |job: &Job| job.state == RunState::Failure || is_running(job.state);
    let opened = |job: &Job| {
        let key = job.id.to_string();
        folds.iter().rposition(|(k, open)| *open && *k == key)
    };
    // Those the person opened first, the last one before the others; then those that are open by themselves.
    let mut order: Vec<&Job> = jobs.iter().collect();
    order.sort_by_key(|job| (std::cmp::Reverse(opened(job)), !opens(job)));
    let mut room = STEP_NODES;
    let mut full = BTreeSet::new();
    for job in order {
        let Some(left) = room.checked_sub(2 * job.steps.len() + 6) else {
            break;
        };
        room = left;
        full.insert(job.id);
    }
    let folded = full.len() < jobs.len();
    let card = |job: &Job| {
        let inside = full.contains(&job.id);
        let under = if inside {
            steps(t, job)
        } else {
            vec![t.progress("読み込み中…")]
        };
        let took = duration(
            job.started_at.as_ref(),
            job.completed_at.as_ref(),
            is_running(job.state),
        );
        t.disclosure(&job.name, under)
            .icon(icon(job.state))
            .trailing(took.map(|took| small(t, took)))
            .when(inside && opens(job), NodeRef::open)
            .when(folded, |d| d.on_toggle("fold"))
            .key(job.id.to_string())
    };
    jobs.iter().map(card).collect()
}

fn steps<'t>(t: &'t Tree, job: &Job) -> Vec<NodeRef<'t>> {
    let step = |s: &crate::data::Step| {
        let took = duration(s.started_at.as_ref(), s.completed_at.as_ref(), is_running(s.state));
        let took = took.filter(|_| s.state != RunState::Skipped);
        t.item(&s.name)
            .icon(icon(s.state))
            .trailing(took.map(|took| small(t, took)))
            .key(s.number.to_string())
    };
    let mut under = Vec::new();
    if !job.steps.is_empty() {
        under.push(t.rows(job.steps.iter().map(step)));
    }
    if !job.log.is_empty() {
        let lines = job.log.len();
        under.push(small(t, format!("失敗したステップのログ（末尾 {lines} 行）")));
        // Shown from its end, where the error is.
        let log = t.scroll(t.code(job.log.join("\n")), Some(LOG_HEIGHT));
        under.push(log.follow_end().key(format!("log {}", job.id)));
    }
    under.extend(job.log_error.as_ref().map(|why| small(t, why)));
    under.extend(job.url.as_ref().map(|url| t.link("GitHub でログ全体を見る", url)));
    under
}
