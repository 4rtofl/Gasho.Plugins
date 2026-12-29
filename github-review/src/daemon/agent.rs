// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The sessions in the worktree of a pull request: starting one there, and sending one its review or what a button asks.
//! The screen says which pull request and which session; the rest is read of GitHub here, right before.

use std::cell::RefCell;
use std::collections::HashMap;

use gasho_plugin::daemon::sessions::{self, InputOptions, InputResult, LaunchError, LaunchOptions};
use gasho_plugin::text::js_len;
use gasho_plugin::{PluginError, js, part_static};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::daemon::gh::Pr;
use crate::daemon::git::PrWorktree;
use crate::daemon::instructions::{self, Ask};
use crate::daemon::verdict::Mark;
use crate::daemon::worktrees::{self, Target};
use crate::daemon::{cleanups, kept, review_sessions, session_removals, tidy};

/// The longest template, in characters as JavaScript counts them (the setting takes no longer one).
const MAX_TEMPLATE: usize = 4000;
/// A review itself is done at this effort level.
const REVIEW_EFFORT: &str = "high";

part_static! {
    /// The sessions started here, by their ids, and where: gasho-daemon lists one only a little later.
    static STARTED: RefCell<HashMap<String, String>> = RefCell::default();
}

/// `dir`, or a folder below it.
fn is_in(cwd: &str, dir: &str) -> bool {
    cwd.strip_prefix(dir)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn worktree(t: &Target) -> Result<PrWorktree, PluginError> {
    let there = t.worktree().filter(|w| !w.missing);
    there.ok_or_else(|| PluginError::user(format!("Pull request #{} の worktree がありません。", t.pr.number)))
}

/// The worktree of the pull request, when the session `id` is Gasho's and in it.
fn worktree_with(t: &Target, id: &str) -> Result<PrWorktree, PluginError> {
    let wt = worktree(t)?;
    let is_there = match sessions::get(id) {
        Some(s) => s.managed && is_in(&s.cwd, &wt.path),
        None => STARTED.with(|s| s.borrow().get(id) == Some(&wt.path)),
    };
    if is_there {
        return Ok(wt);
    }
    Err(PluginError::user(format!(
        "このセッションは、Pull request #{} の worktree にはもうありません。",
        t.pr.number
    )))
}

/// What came of starting a session.
#[derive(Serialize)]
#[serde(untagged)]
pub enum Start {
    /// The person is asked first: it is a fork's code, and Claude Code would read these of it.
    Fork { fork: Fork },
    /// The person is asked first: Claude Code does not trust the folder yet.
    Trust { trust: Trust },
    #[serde(rename_all = "camelCase")]
    Started {
        session_id: String,
        path: String,
        /// The person's yes was needed to trust the folder.
        trusted: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        warning: Option<String>,
    },
}

#[derive(Serialize)]
pub struct Fork {
    path: String,
    files: Vec<&'static str>,
    title: String,
    author: Option<String>,
}

#[derive(Serialize)]
pub struct Trust {
    path: String,
    warnings: Vec<String>,
}

/// A list of texts the person agreed to; none when they were not asked.
fn agreed(v: &Value) -> Option<Vec<&str>> {
    v.as_array()?.iter().map(Value::as_str).collect()
}

/// Starts a session in the worktree of a pull request. `p`: what the person agreed to, `fork` (the files listed to them)
/// and `trust` (the warnings listed to them): only that goes, so what came since is asked again. `ask`: what the session
/// is started to be asked ([`ask`]), so that none starts when that is not to be sent any more.
///
/// A worktree of a fork holds the fork's code: Claude Code trusts the worktree as it trusts the primary checkout, so it
/// asks nothing, and reads the fork's `.claude/` (hooks run commands) and CLAUDE.md. So the person is asked here.
pub async fn start(t: &Target, p: &Value) -> Result<Start, PluginError> {
    if let Some(asked) = p.get("ask") {
        called_for(&t.pr, asked)?;
    }
    let path = worktree(t)?.path;
    if t.pr.fork {
        let files = worktrees::project_files(&path).await?;
        if agreed(&p["fork"]).is_none_or(|seen| seen != files) {
            let (title, author) = (t.pr.title.clone(), t.pr.author.clone());
            let fork = Fork {
                path,
                files,
                title,
                author,
            };
            return Ok(Start::Fork { fork });
        }
    }
    let launch = |trust| {
        sessions::start(LaunchOptions {
            trust,
            tables: true,
            ..LaunchOptions::new(&path)
        })
    };
    let failed = |why| Err(PluginError::User(why));
    let (started, trusted) = match launch(false).await {
        Ok(s) => (s, false),
        Err(LaunchError::Failed(why)) => return failed(why),
        Err(LaunchError::NeedsTrust(warnings)) => {
            if agreed(&p["trust"]).is_none_or(|seen| seen != warnings) {
                let trust = Trust { path, warnings };
                return Ok(Start::Trust { trust });
            }
            match launch(true).await {
                Ok(s) => (s, true),
                Err(LaunchError::Failed(why)) => return failed(why),
                Err(LaunchError::NeedsTrust(_)) => {
                    return failed(format!(
                        "Claude Code が {path} を信頼しないので、セッションを起動できませんでした。"
                    ));
                }
            }
        }
    };
    STARTED.with(|s| s.borrow_mut().insert(started.id.clone(), path.clone()));
    Ok(Start::Started {
        session_id: started.id,
        path,
        trusted,
        warning: started.warning,
    })
}

/// How a message went.
#[derive(Serialize)]
pub struct Sent {
    /// It waits for the session to end what it does.
    queued: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    warning: Option<String>,
    /// Why its worktree is not removed once what was asked is done, though the person wanted that.
    #[serde(skip_serializing_if = "Option::is_none")]
    unfollowed: Option<String>,
}

impl From<InputResult> for Sent {
    fn from(r: InputResult) -> Self {
        Self {
            queued: r.queued,
            warning: r.warning,
            unfollowed: None,
        }
    }
}

async fn send(id: &str, text: &str, effort: Option<&str>) -> Result<Sent, PluginError> {
    let options = InputOptions {
        effort: effort.map(Into::into),
        ..InputOptions::default()
    };
    sessions::send_input(id, text, options).await.map(Into::into)
}

/// Sends the session `id` the review of a pull request, by `template`. It is kept first, so that neither its end nor its
/// result can come before: the end is notified with the result, and the session is removed once it posted the review.
/// When that cannot be kept, the review goes on: the session stays, with Gasho's own notification.
pub async fn review(t: &Target, id: &str, template: &Value) -> Result<Sent, PluginError> {
    let template = template
        .as_str()
        .filter(|b| !js::trim(b).is_empty() && js_len(b) <= MAX_TEMPLATE)
        .ok_or_else(|| PluginError::user(format!("送る指示が正しくありません（{MAX_TEMPLATE} 文字まで）。")))?;
    worktree_with(t, id)?;
    let log = |what: &str, out: Result<(), PluginError>| {
        if let Err(e) = out {
            kept::log(what, e.message());
        }
    };
    let pr = &t.pr;
    let before = pr.mark.as_ref().map(|m| m.url.clone());
    log(
        "could not keep the session of a review",
        session_removals::track(id, &pr.repo, pr.number, before),
    );
    log(
        "could not keep the review to notify",
        review_sessions::track(id, &pr.repo, pr.number),
    );
    let sent = send(id, &instructions::review(template, pr), Some(REVIEW_EFFORT)).await;
    match &sent {
        Ok(_) => tidy::watch(),
        Err(_) => {
            log("could not forget the session of a review", session_removals::forget(id));
            log("could not forget the review to notify", review_sessions::forget(id));
        }
    }
    sent
}

/// What a button asks (`p.kind`) of the verdict the person saw (`p.sha`, the head it is of): only while it is still what
/// GitHub's comments call for.
fn called_for<'a>(pr: &'a Pr, p: &Value) -> Result<(Ask, &'a Mark), PluginError> {
    let kind = Ask::deserialize(&p["kind"]).map_err(|_| PluginError::user("頼んだことの指定が正しくありません。"))?;
    let called = Ask::of(pr).filter(|(ask, mark)| *ask == kind && p["sha"] == mark.sha.as_str());
    called.ok_or_else(|| {
        PluginError::user(format!(
            "Pull request #{} の状態かレビューの結果が、画面に出ているものから変わったので、何も送っていません。ページを更新して、確かめてください。",
            pr.number
        ))
    })
}

/// Sends the session `id` what a button asks ([`called_for`]). With `p.cleanup`, the worktree is removed once it is done;
/// without, what an earlier ask said of that is forgotten.
pub async fn ask(t: &Target, id: &str, p: &Value) -> Result<Sent, PluginError> {
    let pr = &t.pr;
    let (kind, mark) = called_for(pr, p)?;
    let wt = worktree_with(t, id)?;
    // It has more to do than the review: it is not removed when the review is posted.
    session_removals::forget(id)?;
    let mut sent = send(id, &instructions::ask(kind, pr, mark), kind.effort()).await?;
    let follow = match kind {
        Ask::Merge => Some(cleanups::Kind::Merge),
        Ask::SendBack => Some(cleanups::Kind::SendBack),
        Ask::Fix => None,
    };
    if let Some(follow) = follow {
        let wanted = p["cleanup"] == true && follow.may_remove(&wt, &t.clone.path);
        let kept = if wanted {
            cleanups::follow(&pr.repo, pr.number, follow, &mark.sha)
        } else {
            cleanups::forget(&pr.repo, pr.number)
        };
        match kept {
            Ok(()) if wanted => tidy::watch(),
            Ok(()) => {}
            Err(e) => {
                kept::log("could not keep what to clean up", e.message());
                sent.unfollowed = wanted.then(|| "覚えておくファイルに書けませんでした。".into());
            }
        }
    }
    Ok(sent)
}

/// Whether a session has ended its turn, with nothing waiting to be typed into it and no work running in the background.
pub fn at_rest(s: &sessions::Session) -> bool {
    s.status == "idle" && s.pending_inputs == 0 && s.background == 0
}

/// What the person is asked with "マージしてもらう".
pub fn merge_options() -> Value {
    json!(instructions::MergeOptions::now())
}
