// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The daemon part of GitHub Review (daemon.wasm): on each working server, the repositories that can be watched (from the
//! folders Gasho can start sessions in), the pull requests of the review page with where each is here, and the
//! notification of a review that ended. gh runs through gasho-daemon (`github::read`); git only in the clones of those
//! folders.
//!
//! Until gasho-plugin.json has a `wasm`, the daemon part is the one in TypeScript beside this: making and removing the
//! worktrees is still only there.
#![cfg(feature = "daemon")]

mod cleanups;
mod gh;
mod git;
mod kept;
mod review_sessions;
mod reviewer;
mod search;
mod session_removals;
mod verdict;
mod waiting;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::{Call, DaemonPlugin, Notification, images};
use gasho_plugin::gh::{number_arg, repo_arg};
use gasho_plugin::text::from_json;
use gasho_plugin::view::{NoViews, Session};
use serde_json::Value;

pub struct GithubReview;

impl DaemonPlugin for GithubReview {
    type View = NoViews;

    async fn run() -> Result<(), PluginError> {
        reviewer::run().await;
        Ok(())
    }

    async fn stop() {
        reviewer::stop();
    }

    async fn call(method: String, params: String, _call: Call) -> Result<String, PluginError> {
        let p: Value = from_json(&params).map_err(|e| PluginError::internal(format!("{method}: {e}")))?;
        // { fresh: true } reads without what gasho-daemon kept of gh.
        let fresh = p["fresh"] == true;
        let answer = match method.as_str() {
            // The repositories that can be watched (RepoOption[] of ../types.ts).
            "options" => reviewer::offered().await,
            // The page (Listing) for { query } (GitHub's search words).
            "list" => json(&reviewer::list(&p["query"], fresh).await?)?,
            // What the side panel shows of { repo, number } (PrDetail).
            "detail" => json(&reviewer::detail(repo_arg(&p["repo"])?, number_arg(&p["number"])?, fresh).await?)?,
            // { urls } → { url: data: URL }, of the images of a pull request that GitHub shows only to people signed in.
            "images" => images::copies(&p["urls"]).await?,
            // The primary checkouts watched, read without gh: the page chooses from them while it has no list.
            "watched" => reviewer::watching()?,
            // Watches { paths } (primary checkouts from `options`) from now on; returns them.
            "watch" => reviewer::watch(&p["paths"]).await?,
            _ => return Err(PluginError::internal(format!("no method {method}"))),
        };
        Ok(answer.to_string())
    }

    /// A session that was sent a review ended a turn: once the review of the head now is posted, the notification says
    /// so, once. Until then (the Agent asks something, GitHub cannot be read) Gasho's own notification goes out.
    async fn session_stopped(session: Session) -> Option<Notification> {
        review_sessions::stopped(&session.id).await.unwrap_or_else(|e| {
            kept::log("could not tell whether the review ended", e.message());
            None
        })
    }
}

fn json(answer: &impl serde::Serialize) -> Result<Value, PluginError> {
    serde_json::to_value(answer).map_err(|e| PluginError::internal(e.to_string()))
}

gasho_plugin::daemon_plugin!(GithubReview);
