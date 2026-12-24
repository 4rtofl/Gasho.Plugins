// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! GitHub Actions of a repository: its runs (filtered by workflow and branch) and one run with its jobs, steps and, for
//! a failed job, the end of its log. `gh run list`, `gh workflow list` and `gh run view` give JSON; a job's log comes
//! from the REST API (`gh api repos/<repo>/actions/jobs/<id>/logs`) as text. A run run again is read at its latest
//! attempt, or at an earlier one (`gh run view --attempt`).

use gasho_plugin::ExecError;
use gasho_plugin::daemon::github::ReadOptions;
use gasho_plugin::futures::future::{OptionFuture, join_all, try_join, try_join3};
use gasho_plugin::gh::{filled as text, github_url, json_num, list, num, says, too_large};
use serde_json::{Map, Value};

use crate::args;
use crate::gh::{filled, map, nonzero, odd, or_empty, read, read_json};
use crate::log::log_tail;

/// Runs sent per list.
const RUNS_LIMIT: usize = 50;
/// Failed jobs whose log is read per run.
const LOGS_MAX: usize = 3;

const RUN_FIELDS: &str = "attempt,conclusion,createdAt,databaseId,displayTitle,event,headBranch,name,number,startedAt,\
                          status,updatedAt,url,workflowDatabaseId,workflowName";

/// A run's, job's or step's status and conclusion, in a few words.
fn run_state(of: &Value) -> &'static str {
    let lower = |v: &Value| v.as_str().unwrap_or_default().to_lowercase();
    let status = lower(&of["status"]);
    match status.as_str() {
        "in_progress" => return "in_progress",
        "waiting" => return "waiting",
        "action_required" => return "action_required",
        "" | "completed" => {}
        _ => return "queued",
    }
    match lower(&of["conclusion"]).as_str() {
        "success" => "success",
        "cancelled" => "cancelled",
        "skipped" => "skipped",
        "neutral" | "stale" => "neutral",
        "action_required" => "action_required",
        "" if status == "completed" => "neutral",
        "" => "queued",
        // failure, timed_out, startup_failure
        _ => "failure",
    }
}

/// A time of gh's output; gh gives year 1 for one that has not come yet (a step not started, a job not finished).
fn time(v: &Value) -> Option<Value> {
    text(v).filter(|t| !t.starts_with("0001-")).map(Into::into)
}

fn parse_run(r: &Value) -> Option<Map<String, Value>> {
    Some(map([
        ("id", Some(nonzero(&r["databaseId"])?)),
        ("url", Some(github_url(&r["url"])?.into())),
        ("number", nonzero(&r["number"])),
        ("workflow", filled(&r["workflowName"]).or_else(|| or_empty(&r["name"]))),
        ("workflowId", nonzero(&r["workflowDatabaseId"])),
        ("title", or_empty(&r["displayTitle"])),
        ("branch", filled(&r["headBranch"])),
        ("event", or_empty(&r["event"])),
        ("state", Some(run_state(r).into())),
        (
            "startupFailure",
            (r["conclusion"] == "startup_failure").then(|| true.into()),
        ),
        ("attempt", nonzero(&r["attempt"])),
        ("createdAt", Some(time(&r["createdAt"]).unwrap_or_else(|| "".into()))),
        ("startedAt", time(&r["startedAt"])),
        ("updatedAt", time(&r["updatedAt"])),
    ]))
}

/// `gh run list --json …` output; anything malformed is left out.
fn parse_runs(json: &str) -> Vec<Value> {
    list(&read_json(json))
        .iter()
        .filter_map(|r| Some(parse_run(r)?.into()))
        .collect()
}

/// `gh workflow list --json id,name,path,state` output.
fn parse_workflows(json: &str) -> Vec<Value> {
    list(&read_json(json))
        .iter()
        .filter_map(|w| {
            let workflow = map([
                ("id", Some(nonzero(&w["id"])?)),
                ("name", Some(filled(&w["name"])?)),
                ("path", or_empty(&w["path"])),
                ("active", Some((w["state"] == "active").into())),
            ]);
            Some(workflow.into())
        })
        .collect()
}

fn parse_step(s: &Value) -> Option<(f64, Value)> {
    let number = num(&s["number"])?;
    let step = map([
        ("number", Some(json_num(number))),
        ("name", Some(filled(&s["name"])?)),
        ("state", Some(run_state(s).into())),
        ("startedAt", time(&s["startedAt"])),
        ("completedAt", time(&s["completedAt"])),
    ]);
    Some((number, step.into()))
}

fn parse_job(j: &Value) -> Option<Map<String, Value>> {
    let id = nonzero(&j["databaseId"])?;
    let mut steps: Vec<(f64, Value)> = list(&j["steps"]).iter().filter_map(parse_step).collect();
    steps.sort_by(|(a, _), (b, _)| a.total_cmp(b));
    let steps: Vec<Value> = steps.into_iter().map(|(_, step)| step).collect();
    Some(map([
        ("id", Some(id)),
        ("name", or_empty(&j["name"])),
        ("state", Some(run_state(j).into())),
        ("startedAt", time(&j["startedAt"])),
        ("completedAt", time(&j["completedAt"])),
        ("url", github_url(&j["url"]).map(Into::into)),
        ("steps", Some(steps.into())),
    ]))
}

// ---- reading ----

fn options(max_age: u32) -> ReadOptions {
    ReadOptions {
        max_age_seconds: Some(max_age),
        timeout_ms: Some(25_000),
        ..ReadOptions::default()
    }
}

/// The branches of `runs`, each once, in their order.
fn branches_of(runs: &[Value]) -> Vec<Value> {
    let mut branches: Vec<Value> = Vec::new();
    for branch in runs.iter().filter_map(|r| r.get("branch")) {
        if !branches.contains(branch) {
            branches.push(branch.clone());
        }
    }
    branches
}

/// The runs of `repo`, newest first, of one workflow and branch if given, its workflows, and the branches to choose
/// from: those of the runs read without the branch (the same read as without one, so gasho-daemon answers it when it
/// kept it).
pub async fn list_runs(
    repo: &str,
    workflow: Option<u64>,
    branch: Option<&str>,
    max_age: u32,
) -> Result<Map<String, Value>, ExecError> {
    // What changes rarely is kept longer, unless read afresh.
    let at_least = |seconds: u32| options(if max_age == 0 { 0 } else { max_age.max(seconds) });
    let mut all = args![
        "run",
        "list",
        "--repo",
        repo,
        "--limit",
        RUNS_LIMIT + 1,
        "--json",
        RUN_FIELDS
    ];
    if let Some(workflow) = workflow {
        all.extend(args!["--workflow", workflow]);
    }
    let mut args = all.clone();
    if let Some(branch) = branch {
        args.extend(args!["--branch", branch]);
    }
    let workflows = args![
        "workflow",
        "list",
        "--repo",
        repo,
        "--all",
        "--limit",
        200,
        "--json",
        "id,name,path,state"
    ];
    let unfiltered: OptionFuture<_> = branch.map(|_| read(all, at_least(60))).into();
    let (runs, workflows, unfiltered) =
        try_join3(read(args, options(max_age)), read(workflows, at_least(300)), async {
            unfiltered.await.transpose()
        })
        .await?;
    let mut runs = parse_runs(&runs);
    let branches = match unfiltered {
        Some(all) => branches_of(&parse_runs(&all)),
        None => branches_of(&runs),
    };
    let truncated = runs.len() > RUNS_LIMIT;
    runs.truncate(RUNS_LIMIT);
    Ok(map([
        ("workflows", Some(parse_workflows(&workflows).into())),
        ("runs", Some(runs.into())),
        ("truncated", Some(truncated.into())),
        ("branches", Some(branches.into())),
    ]))
}

/// The text of a job's log. `--allow-escape-sequences`: gh 2.8x and later refuse to print the colors of a log without
/// it.
async fn job_log(repo: &str, job: &Value) -> Result<String, ExecError> {
    let path = format!("repos/{repo}/actions/jobs/{job}/logs");
    let options = || ReadOptions {
        max_age_seconds: Some(600),
        timeout_ms: Some(45_000),
        max_output: Some(32 * 1024 * 1024),
        ..ReadOptions::default()
    };
    match read(args!["api", "--allow-escape-sequences", path], options()).await {
        // An older gh has no such flag (and prints the log as it is).
        Err(e) if says(&e.stderr, "unknown flag") => read(args!["api", path], options()).await,
        log => log,
    }
}

/// Puts the end of its log in a failed job, or why there is none.
async fn add_log(repo: &str, job: &mut Map<String, Value>) {
    let failed = list(&job["steps"]).iter().find(|s| s["state"] == "failure");
    let error = match job_log(repo, &job["id"]).await {
        Ok(log) => {
            let time = |key: &str| failed.and_then(|s| s[key].as_str());
            let lines = log_tail(&log, time("startedAt"), time("completedAt"));
            job.insert("log".into(), lines.into());
            return;
        }
        Err(e) if ["HTTP 410", "HTTP 404", "gone"].iter().any(|w| says(&e.stderr, w)) => {
            "ログはもう GitHub にありません。"
        }
        Err(e) if too_large(&e) => "ログが大きすぎて読めませんでした。GitHub で見られます。",
        Err(_) => "ログを読めませんでした。GitHub で見られます。",
    };
    job.insert("logError".into(), error.into());
}

/// One run of `repo` with its jobs and steps, at its latest attempt or at `attempt`; failed jobs that have finished get
/// the end of their log. An earlier attempt is read with the latest one, which says how many there are.
pub async fn view_run(
    repo: &str,
    id: u64,
    attempt: Option<u64>,
    max_age: u32,
) -> Result<Map<String, Value>, ExecError> {
    let view = |attempt: Option<u64>| {
        let mut args = args!["run", "view", id, "--repo", repo];
        if let Some(attempt) = attempt {
            args.extend(args!["--attempt", attempt]);
        }
        args.extend(args!["--json", format!("{RUN_FIELDS},jobs")]);
        read(args, options(max_age))
    };
    let chosen: OptionFuture<_> = attempt.map(|_| view(attempt)).into();
    let (latest, chosen) = try_join(view(None), async { chosen.await.transpose() }).await?;
    let latest = read_json(&latest);
    let raw = chosen.map(|c| read_json(&c));
    let raw = raw.as_ref().unwrap_or(&latest);
    let mut run = parse_run(raw).ok_or_else(|| odd(format!("gh returned no run {id}")))?;
    if let Some(attempts) = parse_run(&latest).and_then(|mut r| r.remove("attempt")) {
        run.insert("attempts".into(), attempts);
    }

    let mut jobs: Vec<Map<String, Value>> = list(&raw["jobs"]).iter().filter_map(parse_job).collect();
    let mut failed: Vec<&mut Map<String, Value>> = jobs
        .iter_mut()
        .filter(|j| j["state"] == "failure" && j.contains_key("completedAt"))
        .collect();
    for job in failed.iter_mut().skip(LOGS_MAX) {
        let why = format!("ログは、失敗したジョブのうち最初の {LOGS_MAX} 件だけ読みます。GitHub で見られます。");
        job.insert("logError".into(), why.into());
    }
    join_all(failed.into_iter().take(LOGS_MAX).map(|job| add_log(repo, job))).await;
    run.insert("jobs".into(), jobs.into_iter().map(Value::from).collect());
    Ok(run)
}
