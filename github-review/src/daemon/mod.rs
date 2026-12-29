// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The daemon part of GitHub Review (daemon.wasm): on each working server, the repositories that can be watched (from the
//! folders Gasho can start sessions in), the pull requests of the review page with where each is here, their review
//! worktrees, and the notification of a review that ended. gh runs through gasho-daemon (`github::read`); git only in the
//! clones of those folders.

mod agent;
mod cleanups;
mod gh;
mod git;
mod instructions;
mod kept;
mod remove;
mod review_sessions;
mod reviewer;
mod session_removals;
mod submodules;
mod tidy;
mod verdict;
mod worktrees;

use std::collections::{BTreeMap, BTreeSet};

use gasho_plugin::PluginError;
use gasho_plugin::daemon::{Call, DaemonPlugin, Notification, github};
use gasho_plugin::gh::{number_arg, repo_arg};
use gasho_plugin::tasks::map_concurrent;
use gasho_plugin::text::from_json;
use gasho_plugin::view::{NoViews, Session};
use serde_json::Value;

use crate::daemon::remove::Remove;
use crate::daemon::worktrees::Target;

/// How many images of a pull request are read at most.
const IMAGES_MAX: usize = 50;

pub struct GithubReview;

impl DaemonPlugin for GithubReview {
    type View = NoViews;

    async fn run() -> Result<(), PluginError> {
        tidy::watch();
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
            // The repositories that can be watched.
            "options" => reviewer::offered().await,
            // The page (Listing) for { query } (GitHub's search words).
            "list" => json(&reviewer::list(&p["query"], fresh).await?)?,
            // What the side panel shows of { repo, number } (PrDetail).
            "detail" => json(&reviewer::detail(repo_arg(&p["repo"])?, number_arg(&p["number"])?, fresh).await?)?,
            // { urls } → { url: what an image of a view takes }, of the images of a pull request that GitHub shows only to
            // people signed in.
            "attachments" => json(&attachments(&p["urls"]).await?)?,
            // The primary checkouts watched, read without gh: the page chooses from them while it has no list.
            "watched" => reviewer::watching()?,
            // Watches { paths } (primary checkouts from `options`) from now on; returns them.
            "watch" => reviewer::watch(&p["paths"]).await?,
            // Of the next four, { repo, number, url } is the pull request on the screen: GitHub is read again for the rest,
            // and nothing is done when it is another now, or cannot be read.
            //
            // Makes its review worktree, or finds the one it has.
            "create" => json(&worktrees::create(&shown(&p).await?).await?)?,
            // Starts a session in its worktree, or says what the person is asked first ({ fork, trust }: what they agreed to).
            // { ask }: the { kind, sha } it is started for.
            "start" => json(&agent::start(&shown(&p).await?, &p).await?)?,
            // Sends the session { sessionId } in its worktree the review, by { template } (a text).
            "review" => json(&agent::review(&shown(&p).await?, session_arg(&p["sessionId"])?, &p["template"]).await?)?,
            // Sends that session what a button asks: { kind, sha } of the verdict on the screen, and { cleanup }.
            "ask" => json(&agent::ask(&shown(&p).await?, session_arg(&p["sessionId"])?, &p).await?)?,
            // How a merge is asked: { method, deleteBranch }.
            "mergeOptions" => agent::merge_options(),
            // Removes the review worktree of { repo, number } and its local branch, when nothing in it would be lost; a
            // worktree of any other name only when "マージしてもらう" asked for it to be cleaned up. Files git does not
            // track go only with { agreed } (the `token` of an answer that listed them); { check: true } only says what
            // would go.
            "remove" => {
                let target = target(&p).await?;
                let how = Remove {
                    agreed: p["agreed"].as_str(),
                    check: p["check"] == true,
                    any_name: cleanups::after_merge(&target.repo, target.pr.number),
                };
                json(&remove::remove(&target, &how).await?)?
            }
            _ => return Err(PluginError::internal(format!("no method {method}"))),
        };
        Ok(answer.to_string())
    }

    /// A session that was sent a review ended a turn: once the review of the head now is posted, the notification says
    /// so, once. Until then (the Agent asks something, GitHub cannot be read) Gasho's own notification goes out.
    async fn session_stopped(session: Session) -> Option<Notification> {
        let notification = review_sessions::stopped(&session.id).await.unwrap_or_else(|e| {
            kept::log("could not tell whether the review ended", e.message());
            None
        });
        tidy::soon();
        notification
    }
}

async fn target(p: &Value) -> Result<Target, PluginError> {
    reviewer::target(repo_arg(&p["repo"])?, number_arg(&p["number"])?, None).await
}

/// The pull request on the screen, which must be the one GitHub has at that address.
async fn shown(p: &Value) -> Result<Target, PluginError> {
    let (repo, number) = (repo_arg(&p["repo"])?, number_arg(&p["number"])?);
    let url = p["url"]
        .as_str()
        .ok_or_else(|| PluginError::user("Pull request の指定が正しくありません。"))?;
    reviewer::target(repo, number, Some(url)).await
}

/// What an image of a view takes to show those of `urls` (a list of addresses of images pasted on GitHub) that GitHub shows
/// only to people signed in. Those anyone can read, and those that could not be read, are left out: the app has their
/// address.
async fn attachments(urls: &Value) -> Result<BTreeMap<String, String>, PluginError> {
    let Value::Array(urls) = urls else {
        return Err(PluginError::user("画像の指定が正しくありません。"));
    };
    let urls: BTreeSet<&str> = urls.iter().filter_map(Value::as_str).collect();
    let read = map_concurrent(urls.into_iter().take(IMAGES_MAX), 4, |url| async move {
        (url, github::attachment_src(url).await)
    })
    .await;
    let mut shown = BTreeMap::new();
    for (url, src) in read {
        match src {
            Ok(src) if src != url => {
                shown.insert(url.to_owned(), src);
            }
            Ok(_) => {}
            Err(e) => kept::log(&format!("could not read the image {url}"), &e.message),
        }
    }
    Ok(shown)
}

fn session_arg(v: &Value) -> Result<&str, PluginError> {
    let known = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-');
    v.as_str()
        .filter(|id| (1..=100).contains(&id.len()) && id.bytes().all(known))
        .ok_or_else(|| PluginError::user("セッションの指定が正しくありません。"))
}

fn json(answer: &impl serde::Serialize) -> Result<Value, PluginError> {
    serde_json::to_value(answer).map_err(|e| PluginError::internal(e.to_string()))
}

gasho_plugin::daemon_plugin!(GithubReview);
