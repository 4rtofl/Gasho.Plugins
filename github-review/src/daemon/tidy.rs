// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What goes by itself, whether a screen is open or not: the worktree of a pull request once the merge or the send-back
//! asked with "終わったら片付ける" is done, with the sessions in it and its local branch; and the session a review was sent
//! to, once it has posted the result. gasho-daemon writes each in the operations log, with the folder and the branch.
//!
//! GitHub is read when a session ends its turn, and once a minute, only while there is something to wait for; once that
//! was asked for long ago, every ten minutes. A session, and a worktree with its sessions, stays for ten minutes after
//! what was done last in it: the person comes from the notification to read what the Agent said.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Duration;

use gasho_plugin::daemon::sessions;
use gasho_plugin::daemon::worktrees::{self, Changes, RemoveOptions, RemoveUnusedError};
use gasho_plugin::git::basename;
use gasho_plugin::{PluginError, part_static, time};
use serde_json::json;

use crate::daemon::cleanups::{self, Cleanup, Kind};
use crate::daemon::gh::Pr;
use crate::daemon::{agent, kept, reviewer, session_removals};
use crate::waiting::Turns;

const EVERY: Duration = Duration::from_secs(60);
/// How long nothing was done in what goes.
const UNUSED_FOR: Duration = Duration::from_secs(10 * 60);
/// What was asked for longer ago than this, in milliseconds, is looked at only every [`SELDOM_MS`].
const LONG_MS: u64 = 60 * 60_000;
const SELDOM_MS: u64 = 10 * 60_000;

part_static! {
    static WATCHES: Cell<bool> = Cell::default();
    /// A round is to come, which sees all there is now.
    static COMES: Cell<bool> = Cell::default();
    static ROUNDS: Turns = Turns::default();
    /// When the last round began.
    static LOOKED: Cell<u64> = Cell::default();
    /// What still uses the worktrees whose work is done, by their pull requests.
    static USED: RefCell<HashMap<String, String>> = RefCell::default();
}

fn key(repo: &str, number: u32) -> String {
    format!("{}#{number}", repo.to_lowercase())
}

/// Why the worktree of a pull request is not removed yet, though what was asked is done.
pub fn why_not_yet(of: &Cleanup) -> Option<String> {
    USED.with(|u| u.borrow().get(&key(&of.repo, of.number)).cloned())
}

fn has_any() -> bool {
    cleanups::all().iter().any(Cleanup::waits) || session_removals::any()
}

/// Whether the minute that passed calls for a round.
fn is_due() -> bool {
    let now = time::now();
    let asked = cleanups::all().into_iter().filter(Cleanup::waits).map(|c| c.at);
    let mut asked = asked.chain(session_removals::all().into_iter().map(|s| s.at));
    now.saturating_sub(LOOKED.with(Cell::get)) >= SELDOM_MS || asked.any(|at| now.saturating_sub(at) < LONG_MS)
}

/// Looks once a minute from now on, for as long as there is something to wait for.
pub fn watch() {
    if !has_any() || WATCHES.with(|w| w.replace(true)) {
        return;
    }
    gasho_plugin::spawn(async {
        let stop = reviewer::stopping();
        while has_any() {
            let minute = async {
                time::sleep(EVERY).await;
                if is_due() {
                    round().await;
                }
            };
            if stop.unless_stopped(minute).await.is_none() {
                break;
            }
        }
        WATCHES.with(|w| w.set(false));
    });
}

/// Looks now, as a session ended its turn.
pub fn soon() {
    if !has_any() || COMES.with(|c| c.replace(true)) {
        return;
    }
    gasho_plugin::spawn(async {
        let stop = reviewer::stopping();
        stop.unless_stopped(round()).await;
    });
}

/// One at a time.
async fn round() {
    let turn = ROUNDS.with(Turns::enter);
    turn.come().await;
    COMES.with(|c| c.set(false));
    LOOKED.with(|l| l.set(time::now()));
    let sent = session_removals::all();
    if sent.is_empty() && !has_any() {
        return;
    }
    let prs = match reviewer::followed(&sent).await {
        Ok(prs) => prs,
        Err(e) => return kept::log("could not read what to tidy up after", e.message()),
    };
    for pr in &prs {
        finished_sessions(pr).await;
        worktree(pr).await;
    }
}

/// Whether nothing goes on in a session, nor did for a while. Not when it is not known.
fn is_left(s: &sessions::Session) -> bool {
    let last = s.last_activity_at.or(s.started_at);
    let unused = last.map(|at| Duration::from_millis(time::now().saturating_sub(at)));
    agent::at_rest(s) && unused.is_some_and(|d| d >= UNUSED_FOR)
}

/// The sessions that posted the review they were sent, once they are left. One that cannot be removed stays.
async fn finished_sessions(pr: &Pr) {
    let sent = session_removals::all().into_iter();
    for of in sent.filter(|x| x.is_for(pr) && x.is_posted(pr.mark.as_ref())) {
        let id = &of.session_id;
        let there = sessions::get(id);
        if there.as_ref().is_some_and(|s| !is_left(s)) {
            continue;
        }
        let removed = match there {
            Some(_) => Some(sessions::remove(id).await),
            None => None,
        };
        if let Err(e) = session_removals::forget(id) {
            kept::log("could not forget the session of a review", e.message());
        }
        let number = pr.number;
        match removed {
            Some(Ok(())) => {
                let text = format!("#{number} のレビューの結果を投稿したので、セッションを削除しました。");
                tell(text, true).await;
            }
            Some(Err(e)) => {
                let text = format!(
                    "#{number} のレビューのセッションを削除できませんでした：{}",
                    e.message()
                );
                tell(text, false).await;
            }
            None => {}
        }
    }
}

/// Why a worktree was not removed, from what would be lost with it.
fn changes_problem(c: &Changes) -> String {
    let uncommitted = (c.uncommitted > 0).then(|| format!("未コミットの変更（{} 件）", c.uncommitted));
    let unpushed = (c.unpushed > 0).then(|| format!("push していない commit（{} 個）", c.unpushed));
    let parts: Vec<String> = uncommitted.into_iter().chain(unpushed).collect();
    let what = if parts.is_empty() {
        "消すと失われるもの".into()
    } else {
        parts.join("と ")
    };
    format!("{what}があるので、自動では片付けませんでした。")
}

/// The worktree whose merge or send-back is done, as Gasho's sidebar removes one. The pull request's head counts as pushed
/// (its branch may be gone from GitHub once merged). Uncommitted changes or other commits keep it, with the reason on its
/// row: it is not tried again. While a session uses it, it waits.
async fn worktree(pr: &Pr) {
    let asked = cleanups::all().into_iter().find(|c| c.is_of_pr(&pr.repo, pr.number));
    let Some(asked) = asked.filter(|c| c.waits() && c.is_done(pr)) else {
        return;
    };
    // It is there only where the ask may remove it.
    let there = pr.place.as_ref().filter(|p| p.cleanup.is_some());
    let Some(wt) = there.and_then(|p| p.worktree.as_ref()) else {
        return;
    };
    let options = RemoveOptions {
        branch: wt.branch.clone(),
        force: false,
        pushed: pr.head.iter().cloned().collect(),
    };
    let removed = worktrees::remove_unused(&wt.path, options, UNUSED_FOR).await;
    let (key, name) = (key(&asked.repo, asked.number), basename(&wt.path));
    if let Err(RemoveUnusedError::InUse(why)) = removed {
        USED.with(|u| u.borrow_mut().insert(key, why));
        return;
    }
    USED.with(|u| u.borrow_mut().remove(&key));
    let number = pr.number;
    let problem = match removed {
        Ok(removed) => {
            let done = match asked.kind {
                Kind::Merge => "マージ",
                Kind::SendBack => "差し戻し",
            };
            let branch = wt.branch.as_ref().map_or("", |_| "とローカルのブランチ");
            let warning = removed.warning.map(|w| format!("（{w}）")).unwrap_or_default();
            forgotten(cleanups::forget(&asked.repo, number));
            let text = format!("#{number} の{done}が終わったので、{name}{branch}を片付けました。{warning}");
            return tell(text, true).await;
        }
        Err(RemoveUnusedError::HasChanges(c)) => changes_problem(&c),
        Err(RemoveUnusedError::Failed(why)) => format!("自動では片付けられませんでした：{why}"),
        Err(RemoveUnusedError::InUse(_)) => return,
    };
    forgotten(cleanups::fail(&asked.repo, number, &problem));
    tell(format!("#{number} の {name}：{problem}"), false).await;
}

fn forgotten(out: Result<(), PluginError>) {
    if let Err(e) = out {
        kept::log("could not keep what became of a worktree", e.message());
    }
}

/// Tells the screens that are open. None may be: what matters is on the row, and in the operations log.
async fn tell(text: String, ok: bool) {
    let params = json!({ "text": text, "ok": ok }).to_string();
    if let Err(e) = gasho_plugin::daemon::hub::call("tidied", &params).await {
        kept::log("could not tell the screens", e.message());
    }
}
