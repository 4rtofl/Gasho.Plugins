// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The failed jobs of a workflow run of GitHub Actions, run again.

use std::time::Duration;

use gasho_plugin::ExecError;
use gasho_plugin::daemon::github::ReadOptions;
use gasho_plugin::gh::{list, repo_arg, says};
use gasho_plugin::time::sleep;
use serde_json::Value;

use super::{Answer, done};
use crate::args;
use crate::core::{ask_fresh, failed, log, read_json, write};
use crate::gh::{actions_id_arg, own_words};

/// Seconds to wait for the jobs run again to show on GitHub.
const WAIT_SECONDS: usize = 10;

/// { repo, run }: all of them at once, with the jobs that need them, as GitHub runs no job of a run again while another
/// job of it runs.
pub async fn rerun(p: &Value) -> Answer {
    let repo = repo_arg(&p["repo"])?;
    let run = actions_id_arg(&p["run"])?;
    let running = |e: ExecError| {
        if says(&e.stderr, "already running") {
            return own_words("このワークフローのほかのジョブが、まだ動いています。終わってから再実行してください。");
        }
        e
    };
    let ran = write(repo, args!["run", "rerun", run, "--failed", "--repo", repo]).await;
    ran.map_err(running)
        .map_err(failed(&format!("run the failed jobs of run {run} again")))?;
    if let Err(e) = wait_for_start(repo, run).await {
        log(&format!("could not see run {run} start again"), &e);
    }
    // What was read while it waited (by another page, or in the background) has the checks from before.
    ask_fresh(repo);
    done()
}

/// GitHub answers before the jobs are queued, and until they are, the pull request's checks leave them out or show them
/// failed. The screen reads the checks again when the call returns.
async fn wait_for_start(repo: &str, run: u64) -> Result<(), ExecError> {
    for _ in 0..WAIT_SECONDS {
        sleep(Duration::from_secs(1)).await;
        let args = args![
            "api",
            format!("repos/{repo}/actions/runs/{run}/jobs?filter=latest&per_page=100"),
        ];
        let options = ReadOptions {
            max_age_seconds: Some(0),
            ..ReadOptions::default()
        };
        let answer = read_json(args, options).await?;
        if list(&answer["jobs"]).iter().any(|j| j["status"] != "completed") {
            break;
        }
    }
    Ok(())
}
