// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A card of the board and what opens from it: why it is in its column, the instructions of its board plugin, its
//! sessions, its pull request, and "Blocked". What opens is put in only once it is opened: a board has many cards.

use gasho_plugin::js;
use gasho_plugin::time::now;
use gasho_plugin::tree::{Icon, NodeRef, Target, TimeFormat, Tone, Tree};
use gasho_plugin::view::Session;
use serde::{Deserialize, Serialize};

use crate::card::{Blocked, Card, Column, StateCard};
use crate::hub::boards;
use crate::hub::page::Action;
use crate::hub::work;

/// A working server with a board.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Server {
    pub id: String,
    pub name: String,
    /// Gasho can start sessions there.
    pub can_launch: bool,
}

/// A card, by its working server and its id there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Id {
    pub server: String,
    pub card: String,
}

impl Id {
    pub fn key(&self) -> String {
        format!("{}/{}", self.server, self.card)
    }
}

/// A card with the working server it is from.
#[derive(Clone, Copy)]
pub struct Row<'a> {
    pub server: &'a Server,
    pub card: &'a Card,
    /// The column it was in before the last reading, when that moved it.
    pub from: Option<Column>,
}

/// Where the cards come from, on each card only when it is not obvious.
#[derive(Clone, Copy, Default)]
pub struct Where {
    pub servers: bool,
    pub repos: bool,
}

/// What the cards are drawn with.
pub struct Look<'a> {
    pub place: Where,
    /// Of all working servers.
    pub sessions: &'a [Session],
    /// The card whose menu was opened.
    pub opened: Option<&'a Id>,
    /// So many cards that each is drawn with as few nodes as it can.
    pub many: bool,
}

impl Row<'_> {
    pub fn id(&self) -> Id {
        Id {
            server: self.server.id.clone(),
            card: self.card.state.id.clone(),
        }
    }

    fn state(&self) -> &StateCard {
        &self.card.state
    }

    /// The sessions Gasho started in its worktree, the one used last first. Only these open in Gasho.
    pub fn gasho_sessions<'s>(&self, all: &'s [Session]) -> Vec<&'s Session> {
        let mine = |s: &&Session| {
            s.machine == self.server.id && self.state().sessions.iter().any(|c| c.managed && c.session_id == s.id)
        };
        let mut sessions: Vec<&Session> = all.iter().filter(mine).collect();
        sessions.sort_by_key(|s| std::cmp::Reverse(boards::last_used(s)));
        sessions
    }
}

/// What "Blocked にする" names a card by (the daemon part's `block`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlockTarget {
    pub primary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr: Option<u64>,
}

/// Its worktree, or else its open pull request; none once its pull request is done.
pub fn block_target(card: &Card) -> Option<BlockTarget> {
    let pr = card.state.pr.as_ref();
    if pr.is_some_and(|p| p.state != "open") {
        return None;
    }
    let path = card.state.path.clone();
    let number = if path.is_some() { None } else { Some(pr?.number) };
    Some(BlockTarget {
        primary: card.repo_path.clone(),
        path,
        pr: number,
    })
}

fn target_of(card: &Card, blocked: &Blocked) -> BlockTarget {
    BlockTarget {
        primary: card.repo_path.clone(),
        path: blocked.path.clone(),
        pr: blocked.pr,
    }
}

/// The state of the pull request, in GitHub's colors: none yet, open, draft, merged or closed.
fn pr_icon(card: &StateCard) -> Icon {
    let (name, tone, label) = match &card.pr {
        None => ("git-branch", Tone::Neutral, "PR なし"),
        Some(p) if p.state == "merged" => ("git-merge", Tone::Merged, "マージ済み"),
        Some(p) if p.state == "closed" => ("git-pull-request-closed", Tone::Danger, "クローズ済み"),
        Some(p) if p.draft => ("git-pull-request-draft", Tone::Neutral, "Draft"),
        Some(_) => ("git-pull-request", Tone::Success, "開いている PR"),
    };
    Icon::new(name).tone(tone).label(label)
}

/// How the worktree's HEAD is detached, in a few words, and why.
fn detached(card: &StateCard) -> Option<(&'static str, String)> {
    if !card.detached {
        return None;
    }
    Some(if card.rebasing {
        let branch = card.branch.as_deref().unwrap_or("ブランチ");
        (
            "rebase 中",
            format!("{branch} の rebase が止まっている（HEAD が detached）"),
        )
    } else {
        ("detached", "HEAD が detached（ブランチに乗っていない）".into())
    })
}

fn status_look(status: &str) -> (&'static str, Tone, &'static str) {
    match status {
        "busy" => ("zap", Tone::Success, "作業中"),
        "waiting" => ("hand", Tone::Warning, "答え待ち"),
        _ => ("moon", Tone::Neutral, "指示待ち"),
    }
}

/// What a Blocked card waits for, as the person wrote it.
fn note(b: &Blocked) -> &str {
    if b.note.is_empty() { "一言なし" } else { &b.note }
}

fn from_text(from: Column) -> String {
    format!("{}から", from.label())
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn ms(at: f64) -> u64 {
    at.max(0.0) as u64
}

fn updated(card: &StateCard) -> Option<u64> {
    js::time(card.updated_at.as_deref()?)?.try_into().ok()
}

/// How long ago `at` was, in words, where no time that goes on can be put.
fn ago(at: u64) -> String {
    let minutes = now().saturating_sub(at) / 60_000;
    match minutes {
        0..60 => format!("{minutes} 分前"),
        60..1440 => format!("{} 時間前", minutes / 60),
        _ => format!("{} 日前", minutes / 1440),
    }
}

fn repo_name(repo: &str) -> &str {
    repo.rsplit('/').next().unwrap_or(repo)
}

/// The card, as one line (`compact`) or in full.
pub fn draw<'t>(t: &'t Tree, row: &Row, look: &Look, compact: bool) -> NodeRef<'t> {
    let id = row.id();
    let opened = look.opened == Some(&id);
    let menu = if opened {
        opened_menu(t, row, look)
    } else {
        vec![t.spinner()]
    };
    let menu = t
        .popover("", menu)
        .tooltip(format!("{} のメニュー", row.state().label))
        .on_open(Action::Open { card: id.clone() }.to_string())
        .key(format!("menu/{}", id.key()));
    let item = if compact {
        line(t, row, look)
    } else {
        full(t, row, look)
    };
    let item = item.icon(pr_icon(row.state())).menu(menu);
    match row.from {
        // A frame of its own, in the accent colour.
        Some(_) => t.card([item]).tone(Tone::Accent).key(id.key()),
        None => item.key(id.key()),
    }
}

/// What goes on in its worktree, for as long as it does.
fn doing<'t>(t: &'t Tree, row: &Row) -> Option<NodeRef<'t>> {
    let path = row.state().path.clone()?;
    work::doing(&(row.server.id.clone(), path)).map(|text| t.progress(text))
}

fn line<'t>(t: &'t Tree, row: &Row, look: &Look) -> NodeRef<'t> {
    let card = row.state();
    let blocked = row.card.blocked.as_ref();
    let mut tip: Vec<String> = Vec::new();
    if look.place.servers {
        tip.push(row.server.name.clone());
    }
    if look.place.repos {
        tip.push(card.repo.clone());
    }
    tip.push(card.title.clone());
    tip.extend(blocked.map(|b| format!("Blocked：{}", note(b))));
    tip.extend(row.card.reason.as_ref().map(|r| r.text.clone()));
    tip.extend(row.from.map(from_text));
    tip.extend(detached(card).map(|(_, why)| why));
    tip.extend(
        row.card
            .marks
            .iter()
            .map(|m| m.detail.clone().unwrap_or_else(|| m.text.clone())),
    );

    let mut end: Vec<NodeRef> = Vec::new();
    end.extend(row.from.map(|f| t.text(from_text(f)).small().tone(Tone::Accent)));
    let active = row.card.marks.iter().filter(|m| m.active);
    end.extend(active.map(|m| t.badge(&m.text).tone(Tone::Warning)));
    let is = |status: &str| card.sessions.iter().any(|s| s.status == status);
    if let Some(status) = ["waiting", "busy"].into_iter().find(|s| is(s)) {
        let (icon, tone, label) = status_look(status);
        end.push(t.icon(Icon::new(icon).tone(tone).label(label)));
    }
    if blocked.is_some() {
        end.push(t.icon(Icon::new("hourglass").tone(Tone::Danger).label("Blocked")));
    }
    let (what, at) = match blocked {
        Some(b) => ("Blocked に置いた時刻", Some(ms(b.at))),
        None => ("最終更新", updated(card)),
    };
    // Beside where a moved card was, the time would leave its name no room.
    match row.from {
        Some(_) => tip.extend(at.map(|at| format!("{what}：{}", ago(at)))),
        None => end.extend(at.map(|at| t.time(at, TimeFormat::Relative))),
    }
    t.item(&card.label)
        .tooltip(tip.join("\n"))
        .trailing(end)
        .children(doing(t, row))
}

fn full<'t>(t: &'t Tree, row: &Row, look: &Look) -> NodeRef<'t> {
    let card = row.state();
    let mut under: Vec<NodeRef> = Vec::new();
    if let Some(b) = &row.card.blocked {
        let note = t.text(note(b)).small().tone(Tone::Danger).max_lines(2);
        let icon = t.icon(Icon::new("hourglass").tone(Tone::Danger).label("Blocked"));
        under.push(t.row([icon, note, t.time(ms(b.at), TimeFormat::Relative)]));
    }
    if let Some(r) = &row.card.reason {
        under.push(reason(t, &r.text, r.error.is_some()).max_lines(1));
    }
    under.extend(row.from.map(|f| t.text(from_text(f)).small().tone(Tone::Accent)));
    under.extend(doing(t, row));
    // Last, as what a card says matters more; without a node of their own when there is nothing they go under.
    let mut chips = chips(t, row, look);
    if !look.many && !under.is_empty() && !chips.is_empty() {
        under.push(t.row(std::mem::take(&mut chips)));
    }
    let folder = card.path.as_ref().or(card.branch.as_ref());
    t.item(&card.label)
        .subtitle(&card.title)
        .when_some(folder, |item, f| item.tooltip(f))
        .trailing(updated(card).map(|at| t.time(at, TimeFormat::Relative)))
        .meta(chips)
        .children(under)
}

/// In the muted color of a card's details; one the board plugin failed to give in amber.
fn reason<'t>(t: &'t Tree, text: &str, failed: bool) -> NodeRef<'t> {
    let text = t.text(text).small();
    if failed { text.tone(Tone::Warning) } else { text.muted() }
}

fn chips<'t>(t: &'t Tree, row: &Row, look: &Look) -> Vec<NodeRef<'t>> {
    let card = row.state();
    let mut chips = Vec::new();
    if look.place.servers {
        chips.push(t.badge(&row.server.name).icon("server"));
    }
    if look.place.repos {
        chips.push(t.badge(repo_name(&card.repo)).icon("folder-git-2"));
    }
    let pr = card.pr.as_ref().map(|p| format!("PR #{}", p.number));
    chips.extend(pr.filter(|pr| *pr != card.label).map(|pr| t.badge(pr)));
    chips.extend(card.issue.map(|n| t.badge(format!("Issue #{n}"))));
    if card.path.is_none() {
        chips.push(t.badge("worktree なし"));
    }
    chips.extend(detached(card).map(|(text, why)| t.badge(text).tooltip(why)));
    chips.extend(row.card.marks.iter().map(|m| {
        let tone = if m.active { Tone::Warning } else { Tone::Accent };
        t.badge(&m.text)
            .tone(tone)
            .when_some(m.detail.as_ref(), |b, d| b.tooltip(d))
    }));
    // Sessions Gasho did not start, once per state.
    let mut others: Vec<&str> = Vec::new();
    for s in card.sessions.iter().filter(|s| !s.managed) {
        if !others.contains(&s.status.as_str()) {
            others.push(&s.status);
        }
    }
    chips.extend(others.into_iter().map(|status| {
        let (icon, tone, text) = status_look(status);
        t.badge(format!("Claude Code {text}")).icon(icon).tone(tone)
    }));
    for s in card.sessions.iter().filter(|s| s.managed) {
        let known = look
            .sessions
            .iter()
            .find(|x| x.id == s.session_id && x.machine == row.server.id);
        let Some(known) = known else { continue };
        let (icon, tone, _) = status_look(&s.status);
        let open = Target::session(&row.server.id, &s.session_id);
        let chip = t.badge(boards::label(known)).icon(icon).tone(tone);
        chips.push(chip.tooltip("このセッションを開く").press(open));
    }
    chips
}

/// The menu of a card: the instructions its board plugin gave (on a Blocked card too), its Gasho sessions to open, or one
/// to start there and open; its pull request on GitHub; and "Blocked にする", or "Blocked を外す" on a Blocked card.
fn opened_menu<'t>(t: &'t Tree, row: &Row, look: &Look) -> Vec<NodeRef<'t>> {
    let card = row.state();
    let sessions = row.gasho_sessions(look.sessions);
    let can_start = card.path.is_some() && row.server.can_launch;
    let mut menu = vec![t.text(&card.label).small().muted()];
    if let Some(r) = &row.card.reason {
        menu.push(reason(t, &r.text, r.error.is_some()));
        menu.extend(r.error.as_ref().map(|e| t.text(e).mono().muted().selectable()));
    }
    if let Some(b) = &row.card.blocked {
        menu.push(t.text(format!("Blocked：{}", note(b))).small().tone(Tone::Danger));
        let at = t.time(ms(b.at), TimeFormat::DateTime);
        menu.push(t.row([at, t.text("に Blocked にした").small().muted()]));
    }
    menu.extend(detached(card).map(|(_, why)| t.text(why).small().muted()));
    menu.extend(row.card.marks.iter().map(|m| {
        let text = t.text(m.detail.as_ref().unwrap_or(&m.text)).small();
        if m.active {
            text.tone(Tone::Warning)
        } else {
            text.muted()
        }
    }));

    let button =
        |label: String, press: gasho_plugin::tree::Press, icon: &str| t.button(label, press).ghost().icon(icon);
    for (n, a) in row.card.actions.iter().enumerate() {
        // Without a worktree there is nothing to press for: it is disabled.
        let send = Action::Send {
            card: row.id(),
            path: card.path.clone().unwrap_or_default(),
            label: card.label.clone(),
            n,
            hash: a.hash.clone(),
            name: a.label.clone(),
        };
        menu.push(
            button(a.label.clone(), send.to_string().into(), "send")
                .tooltip(&a.start)
                .when(sessions.is_empty() && !can_start, NodeRef::disabled),
        );
    }
    if !row.card.actions.is_empty() && (!sessions.is_empty() || card.path.is_some() || card.pr.is_some()) {
        menu.push(t.divider());
    }
    for s in &sessions {
        let label = format!("{} を開く", boards::label(s));
        menu.push(button(
            label,
            Target::session(&s.machine, &s.id).into(),
            status_look(&s.status).0,
        ));
    }
    if let (true, Some(path)) = (sessions.is_empty(), &card.path) {
        let start = Action::Start {
            server: row.server.id.clone(),
            path: path.clone(),
            label: card.label.clone(),
        };
        let start = button("セッションを起動して開く".into(), start.to_string().into(), "plus");
        menu.push(start.when(!can_start, NodeRef::disabled));
    }
    if let Some(pr) = &card.pr {
        let label = format!("PR #{} を GitHub で開く", pr.number);
        menu.push(button(label, Target::url(&pr.url).into(), "external-link"));
    }
    let target = block_target(row.card);
    if row.card.blocked.is_some() || target.is_some() {
        menu.push(t.divider());
    }
    if let Some(b) = &row.card.blocked {
        let action = Action::Unblock {
            server: row.server.id.clone(),
            label: card.label.clone(),
            target: target_of(row.card, b),
        };
        menu.push(button("Blocked を外す".into(), action.to_string().into(), "undo-2"));
    } else if target.is_some() {
        let action = Action::AskBlock { card: row.id() };
        menu.push(button("Blocked にする".into(), action.to_string().into(), "hourglass"));
    }
    if card.path.is_none() {
        menu.push(
            t.text("worktree が無いので、セッションを起動できません。")
                .small()
                .muted(),
        );
    } else if sessions.is_empty() && !can_start {
        let why = "この working server では、Gasho からセッションを起動できません。";
        menu.push(t.text(why).small().muted());
    }
    menu
}
