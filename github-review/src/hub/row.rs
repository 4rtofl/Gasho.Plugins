// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A pull request's row: what GitHub's list of pull requests shows of it (its state, title, labels, checks, number,
//! author, when it was opened, its review decision and its comments), where the Agent's review of it is (progress.rs), and
//! the worktrees it has on the working servers. Pressing it opens its panel beside the page.

use gasho_plugin::gh;
use gasho_plugin::gh::parts::{self, Look};
use gasho_plugin::tree::{Gap, Icon, NodeRef, Target, Tone, Tree};
use gasho_plugin::view::Session;

use crate::hub::listing::{Checks, CleanupKind, Decision, Item, Pr, Spot, State};
use crate::hub::progress::{Progress, ask_of, progress_of};
use crate::hub::servers::Servers;
use crate::hub::when;

/// What the rows are drawn with, beside the pull request.
pub struct Around<'a> {
    pub servers: &'a Servers,
    /// Those of every working server.
    pub sessions: &'a [Session],
    /// In milliseconds since 1970.
    pub now: i64,
    /// How many minutes the person's clock is ahead of UTC.
    pub utc_offset: i32,
}

impl<'a> Around<'a> {
    pub fn name_of(&self, machine: &'a str) -> &'a str {
        let ready = &self.servers.ready;
        ready.iter().find(|s| s.id == machine).map_or(machine, |s| &s.name)
    }
}

/// A pull request's state as GitHub shows it.
pub fn state_look(pr: &Pr) -> Look {
    let state = match pr.state {
        State::Open => gh::State::Open,
        State::Closed => gh::State::Closed,
        State::Merged => gh::State::Merged,
    };
    parts::pull(state, pr.draft)
}

fn checks_icon(checks: Checks) -> Icon {
    let (state, label) = match checks {
        Checks::Success => (gh::CheckState::Success, "チェックはすべて成功"),
        Checks::Failure => (gh::CheckState::Failure, "失敗したチェックがある"),
        Checks::Pending => (gh::CheckState::Pending, "チェックを実行中"),
    };
    parts::check(state).icon().label(label)
}

fn decision(decision: Decision) -> Look {
    parts::decision(match decision {
        Decision::Approved => gh::Decision::Approved,
        Decision::ChangesRequested => gh::Decision::ChangesRequested,
        Decision::ReviewRequired => gh::Decision::ReviewRequired,
    })
}

/// Where the Agent's review is, as the row and the panel say it: its name, and what it means.
fn progress_look(progress: Progress) -> (&'static str, Tone, &'static str) {
    match progress {
        Progress::Reviewing => (
            "レビュー中",
            Tone::Neutral,
            "worktree のセッションが作業していて、今の head についてのレビュー結果のコメントがまだありません",
        ),
        Progress::Mergeable => (
            "マージ可能",
            Tone::Success,
            "今の head をレビューして、マージしてよいと判定しました",
        ),
        Progress::Changes => (
            "要修正",
            Tone::Danger,
            "今の head をレビューして、マージの前に直すところがあると判定しました",
        ),
        Progress::Stale => ("再レビューが要る", Tone::Warning, "レビューのあとに push がありました"),
    }
}

pub fn progress_hint(progress: Progress) -> &'static str {
    progress_look(progress).2
}

pub fn progress_badge(t: &Tree, progress: Progress) -> NodeRef<'_> {
    let (label, tone, hint) = progress_look(progress);
    t.badge(label).tone(tone).tooltip(hint)
}

pub fn labels<'t>(t: &'t Tree, pr: &Pr) -> Vec<NodeRef<'t>> {
    let badge = |l: &crate::hub::listing::Label| {
        t.badge(&l.name)
            .when_some(l.color.as_ref(), |b, c| b.color(format!("#{c}")))
    };
    pr.labels.iter().map(badge).collect()
}

fn folder_name(path: &str) -> &str {
    path.split('/').rfind(|s| !s.is_empty()).unwrap_or(path)
}

/// The panel of a pull request, beside the page.
pub fn panel_of(pr: &Pr) -> Target {
    Target::panel("pr")
        .param("repo", &pr.repo)
        .param("number", pr.number.to_string())
}

/// `show_repo`: its repository is said too (the upper part of the page holds those of many).
pub fn row<'t>(t: &'t Tree, item: &Item, show_repo: bool, around: &Around) -> NodeRef<'t> {
    let pr = &item.pr;
    let progress = progress_of(item, around.sessions);
    let mut meta = Vec::new();
    if show_repo {
        meta.push(t.text(&pr.repo).muted());
    }
    meta.extend(labels(t, pr));
    meta.extend(pr.checks.map(|c| t.icon(checks_icon(c))));
    meta.extend(progress.map(|p| progress_badge(t, p)));

    let mut children = vec![about(t, pr, around)];
    let placed: Vec<&Spot> = item.spots.iter().filter(|s| s.place.worktree.is_some()).collect();
    children.extend(placed.iter().map(|s| worktree(t, pr, s, around)));
    for s in &placed {
        let Some(problem) = s.place.cleanup.as_ref().and_then(|c| c.problem.as_ref()) else {
            continue;
        };
        let text = if around.servers.several() {
            format!("{}：{problem}", around.name_of(&s.machine))
        } else {
            problem.clone()
        };
        children.push(t.text(text).small().tone(Tone::Warning));
    }
    if let Some(why) = ask_of(pr, progress)
        .and_then(|a| a.blocked)
        .filter(|_| !placed.is_empty())
    {
        children.push(t.text(why).small().tone(Tone::Warning));
    }
    let comments = (pr.comments > 0).then(|| {
        t.badge(pr.comments.to_string())
            .icon("message-square")
            .tooltip(format!("コメント {} 件", pr.comments))
    });
    t.item(&pr.title)
        .wrap()
        .icon(state_look(pr).icon())
        .meta(meta)
        .children(children)
        .trailing(comments)
        .press(panel_of(pr))
        .key(&pr.url)
}

/// "#7 · octocat が 3 日前に開いた · Draft · 承認済み · fork から".
fn about<'t>(t: &'t Tree, pr: &Pr, around: &Around) -> NodeRef<'t> {
    let opened = when::opened(
        pr.author.as_deref(),
        pr.created_at.as_deref(),
        around.now,
        around.utc_offset,
    );
    let draft = if pr.draft { " · Draft" } else { "" };
    let small = |text: String| t.text(text).small();
    let mut line = vec![small(format!("#{} · {opened}{draft}", pr.number))];
    if let Some(look) = pr.review.map(decision) {
        line.push(small("·".into()));
        line.push(look.text(t));
    }
    if pr.fork {
        line.push(small("· fork から".into()));
    }
    t.row(line)
}

/// "review-app-7（mac） pr-7", and whether it is to be removed.
fn worktree<'t>(t: &'t Tree, pr: &Pr, spot: &Spot, around: &Around) -> NodeRef<'t> {
    let Spot { machine, place } = spot;
    let wt = place.worktree.clone().unwrap_or_default();
    let mut line = vec![t.badge(folder_name(&wt.path)).icon("folder-git-2").tooltip(&wt.path)];
    if around.servers.several() {
        line.push(t.text(format!("（{}）", around.name_of(machine))).small());
    }
    line.push(t.text(wt.branch.as_deref().unwrap_or("detached HEAD")).mono());
    if wt.missing {
        line.push(t.text("フォルダーがありません").small().tone(Tone::Warning));
    }
    let cleanup = place.cleanup.as_ref().filter(|c| c.problem.is_none());
    if let Some(cleanup) = cleanup {
        let label = if cleanup.done {
            "終わったので片付けます"
        } else {
            "終わったら片付けます"
        };
        let hint = match cleanup.kind {
            CleanupKind::Merge => {
                "マージされて、セッションの作業が終わったら、worktree とその中のセッションを片付けます"
            }
            CleanupKind::SendBack => {
                "request changes のレビューが付いて、セッションの作業が終わったら、worktree とその中のセッションを片付けます"
            }
        };
        line.push(t.badge(label).tooltip(hint));
    } else if wt.review && pr.state != State::Open {
        let label = match pr.state {
            State::Merged => "マージされたので片付けてよい",
            _ => "閉じられたので片付けてよい",
        };
        line.push(t.badge(label).tone(Tone::Success));
    }
    t.row(line).gap(Gap::Small)
}
