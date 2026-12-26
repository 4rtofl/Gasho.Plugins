// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The page of the kanban: the cards of all working servers in one board, in the columns their board plugins gave, and
//! above it what the person should know of it. On a narrow screen one column shows at a time, as a tab.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::rc::Rc;

use gasho_plugin::PluginError;
use gasho_plugin::daemons::{self, CallOptions, WorkingServer};
use gasho_plugin::js::trim;
use gasho_plugin::reads::{Latest, WatchAll};
use gasho_plugin::time::now;
use gasho_plugin::tree::{
    BoardColumn, ButtonStyle, EventValue, FieldValue, Icon, NodeRef, Submit, SubmitOn, Tab, Target, TimeFormat, Tone,
    Tree, UiEvent,
};
use gasho_plugin::view::{Context, Screen, View, ViewContext};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::card::{Cards, Column, Desk, Problem, RepoHeadings};
use crate::hub::card::{self, BlockTarget, Id, Look, Row, Server, Where};
use crate::hub::order::{self, Sort};
use crate::hub::work::{self, Job, What};
use crate::hub::{boards, chat, order::by_default, repos, talk};

/// The page's id in gasho-plugin.json.
pub const ID: &str = "board";

/// The daemon part reads every minute while the board shows; an older reading means it stopped.
const STALE_MS: u64 = 5 * 60_000;
/// The longest note of a Blocked card (the daemon part's too).
const NOTE_MAX: u32 = 200;
/// An app takes a tree of 10,000 nodes and 4 MiB: the cards stop before, with room for what is around them.
const NODES: usize = 9_600;
const BYTES: usize = 3_400_000;
/// From so many cards on, each takes fewer nodes (Look::many).
const MANY: usize = 600;

/// What the person does on the page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
pub enum Action {
    /// Reads the repositories again.
    Refresh,
    Tab,
    CloseMoved,
    Sort {
        column: Column,
        sort: Option<Sort>,
    },
    Compact {
        column: Column,
        compact: bool,
    },
    /// Opens a card's menu.
    Open {
        card: Id,
    },
    Send {
        card: Id,
        path: String,
        label: String,
        n: usize,
        hash: String,
        name: String,
    },
    Start {
        server: String,
        path: String,
        label: String,
    },
    OpenSession {
        server: String,
        session: String,
    },
    AskBlock {
        card: Id,
    },
    Block {
        card: Id,
    },
    CancelBlock,
    Unblock {
        server: String,
        label: String,
        target: BlockTarget,
    },
    Trust {
        n: u64,
        yes: bool,
    },
    /// 「Claude に直してもらう」.
    Fix {
        server: String,
        plugin: String,
    },
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&json!(self).to_string())
    }
}

/// The card a note is being written for, to put it in "Blocked", as it was when that was asked for.
#[derive(Clone)]
struct Blocking {
    card: Id,
    label: String,
    repo_path: String,
    target: BlockTarget,
}

/// A connected working server, and its board as last read.
struct Source {
    server: Server,
    /// The version of the kanban there; none where it is not enabled.
    version: Option<String>,
    latest: Latest<Cards>,
}

impl Source {
    fn all() -> Vec<Self> {
        let of = |s: WorkingServer| Self {
            latest: boards::boards().latest(&s.machine.id),
            version: s.plugin_version,
            server: Server {
                can_launch: s.agents.iter().any(|a| a.id == "claude" && a.can_launch),
                id: s.machine.id,
                name: s.machine.name,
            },
        };
        boards::online().into_iter().map(of).collect()
    }

    fn cards(&self) -> Option<&Rc<Cards>> {
        self.latest.value.as_ref().filter(|_| self.version.is_some())
    }

    /// Its daemon part is older than this one, which it cannot answer.
    fn is_old(&self) -> bool {
        self.latest.error.is_some() && self.version.as_ref().is_some_and(|v| boards::is_old(v))
    }
}

pub struct Page {
    instance: String,
    context: Context,
    boards: WatchAll<String, Cards>,
    desks: WatchAll<String, Desk>,
    tab: Cell<Column>,
    opened: RefCell<Option<Id>>,
    blocking: RefCell<Option<Blocking>>,
    /// The notices of moved cards the person closed, by their numbers.
    closed: RefCell<BTreeMap<String, u64>>,
}

impl Drop for Page {
    fn drop(&mut self) {
        boards::remove_view(&self.instance);
    }
}

impl View for Page {
    fn new(instance: String, context: Context) -> Self {
        boards::add_view(&instance);
        let ids = boards::online_ids();
        Self {
            boards: boards::boards().watch_all(&instance, &context, ids.clone()),
            desks: boards::desks().watch_all(&instance, &context, ids),
            instance,
            context,
            tab: Cell::new(Column::Mine),
            opened: RefCell::default(),
            blocking: RefCell::default(),
            closed: RefCell::default(),
        }
    }

    fn update(&self, _before: &ViewContext) {
        self.look();
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        // The working servers may be others now.
        self.look();
        self.draw(t)
    }

    async fn handle(&self, event: UiEvent, screen: Screen) -> Result<(), PluginError> {
        let action = serde_json::from_str::<Action>(&event.action);
        let action = action.map_err(|e| PluginError::internal(format!("{}: {e}", event.action)))?;
        match action {
            Action::Refresh => self.boards.reload(),
            Action::Tab => {
                if let EventValue::Text(id) = &event.value {
                    self.tab.set(Column::of(id).unwrap_or(Column::Mine));
                }
            }
            Action::CloseMoved => {
                let all = Source::all()
                    .into_iter()
                    .map(|s| (s.server.id.clone(), boards::moved(&s.server.id).n));
                *self.closed.borrow_mut() = all.collect();
            }
            Action::Sort { column, sort } => {
                let (name, value) = order::kept_sort(column, sort);
                screen.keep(&name, value.as_deref());
            }
            Action::Compact { column, compact } => {
                let (name, value) = order::kept_compact(column, compact);
                screen.keep(&name, Some(&value));
            }
            Action::Open { card } => *self.opened.borrow_mut() = Some(card),
            Action::Send {
                card,
                path,
                label,
                n,
                hash,
                name,
            } => {
                let starts = !self.has_session(&card);
                let what = What::Send {
                    card: card.card,
                    n,
                    hash,
                    name,
                    starts,
                };
                self.work((card.server, path), label, what);
            }
            Action::Start { server, path, label } => self.work((server, path), label, What::Start),
            Action::OpenSession { server, session } => screen.open_session(&server, &session),
            Action::AskBlock { card } => *self.blocking.borrow_mut() = self.blocking_of(card),
            Action::Block { card } => return self.block(card, &event.value, &screen).await,
            Action::CancelBlock => *self.blocking.borrow_mut() = None,
            Action::Unblock { server, label, target } => {
                call_block(&server, "unblock", json!(target), format!("{label} の Blocked を外す")).await?;
                screen.toast(&format!("{label} の Blocked を外しました。"));
            }
            Action::Trust { n, yes } => work::answer(n, yes),
            Action::Fix { server, plugin } => {
                let board = self.boards.latest(&server).value;
                let problems = board.map(|b| b.problems.clone()).unwrap_or_default();
                let of: Vec<Problem> = problems
                    .into_iter()
                    .filter(|p| p.plugin.as_ref() == Some(&plugin))
                    .collect();
                screen.open_panel(chat::ID, &chat::Shown::plugin(&server, &plugin).params());
                talk::fix((server, plugin), &of);
            }
        }
        gasho_plugin::invalidate(&self.instance);
        Ok(())
    }
}

/// Puts a card in "Blocked" or takes it out, and reads the board again.
async fn call_block(server: &str, method: &str, params: serde_json::Value, summary: String) -> Result<(), PluginError> {
    let options = CallOptions {
        summary: Some(summary),
        timeout: None,
    };
    daemons::call_with(server, method, &params.to_string(), options).await?;
    boards::boards().outdate(|s| s == server);
    Ok(())
}

fn hour_and_minute(at: u64, utc_offset: i32) -> String {
    let minutes = i64::try_from(at / 60_000).unwrap_or(0) + i64::from(utc_offset);
    let of_day = minutes.rem_euclid(24 * 60);
    format!("{:02}:{:02}", of_day / 60, of_day % 60)
}

impl Page {
    fn look(&self) {
        let ids = boards::online_ids();
        self.boards.update(&self.context, ids.clone());
        self.desks.update(&self.context, ids);
    }

    fn work(&self, place: work::Place, label: String, what: What) {
        work::add(Job {
            place,
            label,
            what,
            instance: self.instance.clone(),
        });
    }

    fn has_session(&self, card: &Id) -> bool {
        let board = self.boards.latest(&card.server).value;
        board.is_some_and(|b| {
            let found = b.cards.iter().find(|c| c.state.id == card.card);
            found.is_some_and(|c| c.state.sessions.iter().any(|s| s.managed))
        })
    }

    fn blocking_of(&self, id: Id) -> Option<Blocking> {
        let board = self.boards.latest(&id.server).value?;
        let card = board.cards.iter().find(|c| c.state.id == id.card)?;
        Some(Blocking {
            label: card.state.label.clone(),
            repo_path: card.repo_path.clone(),
            target: card::block_target(card)?,
            card: id,
        })
    }

    /// Puts `card` in Blocked: the one the dialog was of, though another one's may show by now.
    async fn block(&self, card: Id, value: &EventValue, screen: &Screen) -> Result<(), PluginError> {
        let shown = self.blocking.borrow().clone().filter(|b| b.card == card);
        let Some(blocking) = shown.or_else(|| self.blocking_of(card)) else {
            return Err(PluginError::user("このカードは、もうボードにありません。"));
        };
        let note = match value {
            EventValue::Form(fields) => fields.iter().find_map(|(name, v)| match v {
                FieldValue::Text(text) if name == "note" => Some(trim(text).to_owned()),
                _ => None,
            }),
            _ => None,
        };
        let mut params = json!(blocking.target);
        params["note"] = note.unwrap_or_default().into();
        let label = &blocking.label;
        call_block(
            &blocking.card.server,
            "block",
            params,
            format!("{label} を Blocked にする"),
        )
        .await?;
        self.blocking.borrow_mut().take_if(|b| b.card == blocking.card);
        screen.toast(&format!("{label} を Blocked にしました。"));
        gasho_plugin::invalidate(&self.instance);
        Ok(())
    }

    /// The dialog closes when its card is there no more. The board says nothing of it while it cannot be read, or while
    /// its repository was not read yet.
    fn drop_gone_card(&self, sources: &[Source]) {
        let gone = self.blocking.borrow().as_ref().is_some_and(|b| {
            let source = sources.iter().find(|s| s.server.id == b.card.server);
            source.and_then(Source::cards).is_some_and(|board| {
                if board.read.contains(&b.repo_path) {
                    !board.cards.iter().any(|c| c.state.id == b.card.card)
                } else {
                    !board.watched.contains(&b.repo_path)
                }
            })
        });
        if gone {
            *self.blocking.borrow_mut() = None;
        }
    }

    fn draw<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let app = &self.context.get().app;
        let sources = Source::all();
        self.drop_gone_card(&sources);
        let ready: Vec<&Source> = sources.iter().filter(|s| s.version.is_some()).collect();
        let read: Vec<(&Server, &Rc<Cards>)> = ready.iter().filter_map(|s| Some((&s.server, s.cards()?))).collect();

        let moved: BTreeMap<&str, boards::Moved> = read
            .iter()
            .map(|(s, _)| (s.id.as_str(), boards::moved(&s.id)))
            .collect();
        let mut rows: Vec<Row> = Vec::new();
        for (server, board) in &read {
            let from = &moved[server.id.as_str()].from;
            rows.extend(board.cards.iter().map(|card| Row {
                server,
                card,
                // One that went back since is no longer one that moved.
                from: from.get(&card.state.id).copied().filter(|from| *from != card.column),
            }));
        }
        let closed = |server: &str| self.closed.borrow().get(server).copied() == Some(moved[server].n);
        for row in &mut rows {
            if closed(&row.server.id) {
                row.from = None;
            }
        }
        rows.sort_by(|a, b| (a.card.column.cmp(&b.card.column)).then_with(|| by_default(a.card, b.card)));

        let watched: usize = read.iter().map(|(_, b)| b.watched.len()).sum();
        let updated_at = read.iter().filter_map(|(_, b)| b.updated_at).max();
        let pending = ready
            .iter()
            .any(|s| s.latest.value.is_none() && s.latest.error.is_none());
        let first = pending && read.is_empty();
        let failed = read.iter().any(|(_, b)| !b.errors.is_empty());
        let loading = pending || (updated_at.is_none() && !failed && watched > 0);
        let offline = offline();
        let has_board = watched > 0 || pending || !offline.is_empty();

        let subtitle = match first {
            true => "読み込み中…".into(),
            false => format!("{watched} 個の repo・{} 枚のカード", rows.len()),
        };
        let mut actions = Vec::new();
        let choose = t
            .button("表示するリポジトリ", Target::panel(repos::ID))
            .icon("settings-2");
        let make = t.button("プラグインを作る", Target::panel(chat::ID)).icon("sparkles");
        let panels = [choose.key("repos"), make.key("plugin")].map(|b| b.when(ready.is_empty(), NodeRef::disabled));
        if watched > 0 {
            let checking = read.iter().any(|(_, b)| b.checking) || ready.iter().any(|s| s.latest.reading);
            actions.push(self.updated_badge(t, updated_at));
            actions.extend(panels);
            let label = if checking {
                "見直し中…"
            } else {
                "今すぐ見直す"
            };
            let refresh = t.button(label, Action::Refresh.to_string()).icon("refresh-cw");
            actions.push(refresh.when(checking, NodeRef::busy).key("refresh"));
        } else {
            actions.extend(panels);
        }
        t.header("カンバン").subtitle(subtitle).actions(actions);

        let mut page: Vec<NodeRef> = Vec::new();
        page.extend(moved_notice(t, &rows, &moved, closed));
        page.extend(working(t, &read));
        page.extend(headings(t, &read));
        let several = ready.len() > 1;
        page.extend(problems(t, &read, several));
        page.extend(errors(t, &read, several));
        page.extend(paused(t, &read, several, app.utc_offset));
        page.extend(unanswered(t, &sources));
        if !offline.is_empty() {
            let text = format!("{} の repo のカードは、つながるまで出しません。", offline.join("、"));
            page.push(callout(
                t,
                Tone::Neutral,
                "オフラインの working server があります",
                [],
                &text,
            ));
        }

        if first {
            page.push(t.progress("working server からカンバンを読み込んでいます…"));
        } else if has_board {
            if loading {
                page.push(t.progress("読み込み中…"));
            }
            page.push(self.cards(t, rows));
        } else {
            page.push(empty(t, ready.is_empty()));
        }
        page.extend(self.dialog(t));
        t.column(page)
    }

    fn updated_badge<'t>(&self, t: &'t Tree, updated_at: Option<u64>) -> NodeRef<'t> {
        let offset = self.context.get().app.utc_offset;
        let badge = match updated_at {
            None => t.badge("まだ読んでいない"),
            Some(at) => {
                let time = hour_and_minute(at, offset);
                match now().saturating_sub(at) > STALE_MS {
                    true => t.badge(format!("{time} から更新されていない")).tone(Tone::Danger),
                    false => t.badge(format!("{time} 更新")),
                }
            }
        };
        badge.tooltip("working server が最後に repo を読んだ時刻")
    }

    /// The board, or its tabs on a narrow screen. `rows`: in the default order.
    fn cards<'t>(&self, t: &'t Tree, rows: Vec<Row>) -> NodeRef<'t> {
        let app = &self.context.get().app;
        let distinct = |of: fn(&Row) -> String| rows.iter().map(of).collect::<BTreeSet<_>>().len() > 1;
        let sessions = daemons::sessions();
        let opened = self.opened.borrow();
        let look = Look {
            place: Where {
                servers: distinct(|r| r.server.id.clone()),
                repos: distinct(|r| r.card.state.repo.clone()),
            },
            sessions: &sessions,
            opened: opened.as_ref(),
            many: rows.len() > MANY,
        };
        let mut columns: BTreeMap<Column, Vec<Row>> = Column::ALL.map(|c| (c, Vec::new())).into();
        for row in rows {
            columns.entry(row.card.column).or_default().push(row);
        }
        for (column, rows) in &mut columns {
            if let Some(sort) = order::sort_of(app, *column) {
                rows.sort_by(|a, b| order::by(sort, a.card, b.card));
            }
        }
        let shown = if app.narrow { Some(self.tab.get()) } else { None };
        let mut drawn = draw_cards(t, &columns, &look, |c| order::is_compact(app, c), shown);
        let trailing = |column: Column, drawn: usize| {
            let all = columns[&column].len();
            let mut end = vec![
                order::menu(t, column, order::sort_of(app, column)),
                order::compact_button(t, column, order::is_compact(app, column)),
            ];
            if drawn < all {
                let why = "カードが多いので、残りは出していません。";
                end.insert(0, t.badge(format!("ほか {} 枚", all - drawn)).tooltip(why));
            }
            end
        };
        if let Some(tab) = shown {
            let cards = drawn.remove(&tab).unwrap_or_default();
            let end = t.row(trailing(tab, cards.len()));
            let list = if cards.is_empty() {
                t.text("なし").small().muted()
            } else {
                // Each in a frame, as on the board; one that moved has its own.
                let framed = cards.into_iter().zip(&columns[&tab]);
                t.column(framed.map(|(card, row)| match row.from {
                    Some(_) => card,
                    None => t.card([card]),
                }))
            };
            let list = t.column([end, list]);
            let tabs = Column::ALL.map(|c| {
                let of = Tab::new(c.id(), c.label())
                    .icon(dot(c))
                    .badge(columns[&c].len().to_string());
                if c == tab { of.child(list) } else { of }
            });
            return t.tabs(tab.id(), tabs).on_change(Action::Tab.to_string()).key("columns");
        }
        t.fill();
        let columns = Column::ALL.map(|c| {
            let cards = drawn.remove(&c).unwrap_or_default();
            let end = trailing(c, cards.len());
            let all = u32::try_from(columns[&c].len()).unwrap_or(u32::MAX);
            let column = BoardColumn::new(c.id(), c.label(), cards).icon(dot(c)).count(all);
            column.width(width(c)).trailing(end)
        });
        t.board(columns).key("board")
    }

    fn dialog<'t>(&self, t: &'t Tree) -> Option<NodeRef<'t>> {
        if let Some(q) = work::question(&self.instance) {
            let answer = |yes| Action::Trust { n: q.n, yes }.to_string();
            let dialog = work::trust_dialog(t, &q.job.place.1, &q.warnings, answer);
            return Some(dialog.key(format!("trust-{}", q.n)));
        }
        let blocking = self.blocking.borrow();
        let b = blocking.as_ref()?;
        let text = format!(
            "{} を「Blocked」の列に置きます。誰の何を待っているかを、一言で書いてください（空でもかまいません）。",
            b.label
        );
        let note = t.field("note", "待っていること");
        let note = note
            .placeholder("例：レビューした人の返事")
            .max_length(NOTE_MAX)
            .autofocus()
            .key("note");
        let submit = Submit::new("Blocked にする", Action::Block { card: b.card.clone() }.to_string());
        let submit = submit.style(ButtonStyle::Primary).icon("hourglass");
        let cancel = Action::CancelBlock.to_string();
        let form = t
            .form([note], [submit])
            .trailing([t.button("やめる", cancel.clone())])
            .submit_on(SubmitOn::Enter)
            .key("block");
        let dialog = t.dialog("Blocked にする", [t.text(text), form]);
        Some(dialog.on_close(cancel).key(format!("block/{}", b.card.key())))
    }
}

/// The cards of the columns (of `only` one), as many as an app takes: a card of each column in turn, so that a long
/// column takes no room from the others.
fn draw_cards<'t>(
    t: &'t Tree,
    columns: &BTreeMap<Column, Vec<Row>>,
    look: &Look,
    compact: impl Fn(Column) -> bool,
    only: Option<Column>,
) -> BTreeMap<Column, Vec<NodeRef<'t>>> {
    let mut drawn: BTreeMap<Column, Vec<NodeRef>> = BTreeMap::new();
    let mut bytes = 0;
    let longest = columns.values().map(Vec::len).max().unwrap_or(0);
    for n in 0..longest {
        for (column, rows) in columns {
            let Some(row) = rows.get(n).filter(|_| only.is_none_or(|c| c == *column)) else {
                continue;
            };
            bytes += size(row);
            if bytes > BYTES || t.len() > NODES {
                return drawn;
            }
            let card = card::draw(t, row, look, compact(*column));
            drawn.entry(*column).or_default().push(card);
        }
    }
    drawn
}

/// About how much of a tree a card takes, at most: its texts show twice when its menu is open.
fn size(row: &Row) -> usize {
    let c = row.card;
    let marks = c
        .marks
        .iter()
        .map(|m| m.text.len() + m.detail.as_ref().map_or(0, String::len));
    let reason = c.reason.as_ref().map_or(0, |r| r.text.len());
    let note = c.blocked.as_ref().map_or(0, |b| b.note.len());
    1_500 + 4 * c.state.id.len() + c.state.title.len() + marks.sum::<usize>() + reason + note
}

/// Each column's dot, in the colors Gasho gives the same states elsewhere (amber: needs me; green: working).
fn dot(column: Column) -> Icon {
    let tone = match column {
        Column::Mine => Tone::Warning,
        Column::Agent => Tone::Success,
        Column::Github => Tone::Accent,
        Column::Review => Tone::Merged,
        Column::Blocked => Tone::Danger,
        Column::Done => Tone::Neutral,
    };
    Icon::new("dot").tone(tone)
}

/// The person's own cards are the widest, and those that are done the narrowest.
fn width(column: Column) -> u32 {
    match column {
        Column::Mine => 300,
        Column::Agent | Column::Github | Column::Review | Column::Blocked => 240,
        Column::Done => 200,
    }
}

/// The names of the working servers that are not connected now and had repositories on the board.
fn offline() -> Vec<String> {
    let mut all = daemons::all();
    let watches = |id: &String| boards::boards().latest(id).value.is_some_and(|b| !b.watched.is_empty());
    all.retain(|s| !s.online && watches(&s.machine.id));
    all.into_iter().map(|s| s.machine.name).collect()
}

fn callout<'t>(
    t: &'t Tree,
    tone: Tone,
    title: &str,
    lines: impl IntoIterator<Item = String>,
    after: &str,
) -> NodeRef<'t> {
    let mut body: Vec<String> = lines.into_iter().collect();
    if !after.is_empty() {
        body.push(after.into());
    }
    t.callout(tone, body.join("\n"), [] as [NodeRef; 0]).title(title)
}

/// What a reading moved, or what the board plugins read again after Claude's work did, also when that is nothing.
fn moved_notice<'t>(
    t: &'t Tree,
    rows: &[Row],
    moved: &BTreeMap<&str, boards::Moved>,
    closed: impl Fn(&str) -> bool,
) -> Option<NodeRef<'t>> {
    let count = |of: &dyn Fn(&str) -> bool| rows.iter().filter(|r| r.from.is_some() && of(&r.server.id)).count();
    let worked = moved.iter().filter(|(server, _)| !closed(server));
    let worked = worked.filter_map(|(server, m)| Some((*server, m.plugin.as_ref()?)));
    let worked: Vec<(&str, &String)> = worked.collect();
    let mut lines: Vec<String> = worked
        .iter()
        .map(|(server, plugin)| match count(&|s| s == *server) {
            0 => format!("{plugin} を読み込み直しました。列が変わったカードはありません。"),
            n => format!("{plugin} を読み込み直しました。{n} 枚のカードの列が変わりました。"),
        })
        .collect();
    let others = count(&|s| !worked.iter().any(|(server, _)| *server == s));
    if others > 0 {
        lines.push(format!("{others} 枚のカードの列が変わりました。"));
    }
    let close = t.button("", Action::CloseMoved.to_string()).icon("x").ghost();
    let close = close.tooltip("閉じる");
    if lines.is_empty() {
        return None;
    }
    let mut close = Some(close);
    let lines = lines.into_iter().map(|line| t.item(line).wrap().trailing(close.take()));
    let notice = t.callout(Tone::Accent, "", [] as [NodeRef; 0]);
    Some(notice.children(lines).key("moved"))
}

/// Why the cards do not move while Claude works on a board plugin, and its conversation.
fn working<'t>(t: &'t Tree, read: &[(&Server, &Rc<Cards>)]) -> Vec<NodeRef<'t>> {
    let line = |(server, board): &(&Server, &Rc<Cards>)| {
        let plugin = board.working.as_ref()?;
        let text = format!("{plugin} を Claude が書き換えているので、カードの列は、作業が終わると描き直します。");
        let open = t.button("会話を開く", chat::target(&server.id, plugin)).ghost();
        let dot = t.icon(Icon::new("dot").tone(Tone::Accent));
        Some(
            t.row([dot, t.text(text).small(), open])
                .key(format!("working {}", server.id)),
        )
    };
    read.iter().filter_map(line).collect()
}

/// The headings the repositories' board plugins give above the board (the worktree that deployed to each Stack last),
/// named by their working server and repository when there are several.
fn headings<'t>(t: &'t Tree, read: &[(&Server, &Rc<Cards>)]) -> Option<NodeRef<'t>> {
    let all: Vec<(&Server, &RepoHeadings)> = read
        .iter()
        .flat_map(|(s, b)| b.headings.iter().map(move |h| (*s, h)))
        .collect();
    let servers = all.iter().map(|(s, _)| &s.id).collect::<BTreeSet<_>>().len() > 1;
    let repos = all.iter().map(|(_, h)| &h.repo).collect::<BTreeSet<_>>().len() > 1;
    let mut out = Vec::new();
    for (server, of) in all {
        let repo = of.repo.rsplit('/').next().unwrap_or_default();
        let from: Vec<&str> = [servers.then_some(server.name.as_str()), repos.then_some(repo)]
            .into_iter()
            .flatten()
            .collect();
        let from = from.join(" · ");
        let source = || (!from.is_empty()).then(|| t.text(&from).small().muted());
        if let Some(error) = &of.error {
            let badge = t.badge(format!("見出しを出せませんでした（{}）", of.plugin));
            out.push(t.row(source().into_iter().chain([badge.tone(Tone::Warning).tooltip(error)])));
            continue;
        }
        for h in &of.headings {
            let text = h.text.as_ref().map(|t| format!("{} {t}", h.label));
            let badge = t.badge(text.as_ref().unwrap_or(&h.label));
            let badge = badge.when(h.active, |b| b.tone(Tone::Warning));
            let badge = badge.when_some(h.detail.as_ref(), |b, d| b.tooltip(d));
            let at =
                h.at.filter(|_| !h.active)
                    .map(|at| t.time(card::ms(at), TimeFormat::Relative));
            out.push(t.row(source().into_iter().chain([badge]).chain(at)));
        }
    }
    (!out.is_empty()).then(|| t.row(out))
}

/// "mac · " before a line when there are several working servers.
fn named(server: &Server, several: bool) -> String {
    if several {
        format!("{} · ", server.name)
    } else {
        String::new()
    }
}

/// The board plugins that cannot be loaded, and the way to have Claude mend each: at the end when it is one, at the first
/// problem of each when there are several.
fn problems<'t>(t: &'t Tree, read: &[(&Server, &Rc<Cards>)], several: bool) -> Option<NodeRef<'t>> {
    let all: Vec<(&Server, &Problem)> = read
        .iter()
        .flat_map(|(s, b)| b.problems.iter().map(move |p| (*s, p)))
        .collect();
    if all.is_empty() {
        return None;
    }
    let line = |(server, p): &(&Server, &Problem)| {
        let line = p.line.map(|l| format!(":{l}")).unwrap_or_default();
        let file = p.file.as_ref().map(|f| format!("{f}{line}：")).unwrap_or_default();
        format!("{}{file}{}", named(server, several), p.error)
    };
    let mut broken: Vec<(&str, &str)> = Vec::new();
    let mut lines = Vec::new();
    for one in &all {
        let of = one.1.plugin.as_deref().map(|p| (one.0.id.as_str(), p));
        let first = of.filter(|of| !broken.contains(of));
        broken.extend(first);
        lines.push((line(one), first));
    }
    let fix = |(server, plugin): (&str, &str)| {
        let fix = Action::Fix {
            server: server.into(),
            plugin: plugin.into(),
        };
        t.button("Claude に直してもらう", fix.to_string()).icon("sparkles")
    };
    let title = "読み込めないカンバン用のプラグインがあります";
    let after = "ファイルを直して保存すると、読み込み直します。それまで、そのプラグインを選んだ repo のカードは「自分の番」に置きます。";
    if let [one] = broken[..] {
        let mut lines: Vec<String> = lines.into_iter().map(|(line, _)| line).collect();
        lines.push(after.into());
        return Some(t.callout(Tone::Danger, lines.join("\n"), [fix(one)]).title(title));
    }
    let lines = lines.into_iter().map(|(line, first)| {
        let text = t.text(line).small();
        match first {
            Some(of) => t.row([text, fix(of)]).spread().key(format!("{} {}", of.0, of.1)),
            None => text,
        }
    });
    Some(callout(t, Tone::Danger, title, [], after).children(lines))
}

fn errors<'t>(t: &'t Tree, read: &[(&Server, &Rc<Cards>)], several: bool) -> Option<NodeRef<'t>> {
    let of = |(server, board): &(&Server, &Rc<Cards>)| {
        let line = |e: &crate::card::RepoError| format!("{}{}：{}", named(server, several), e.repo, e.error);
        board.errors.iter().map(line).collect::<Vec<_>>()
    };
    let lines: Vec<String> = read.iter().flat_map(of).collect();
    let after = "前に読めたカードは、そのまま出しています。";
    (!lines.is_empty()).then(|| callout(t, Tone::Danger, "読めなかった repo があります", lines, after))
}

fn paused<'t>(t: &'t Tree, read: &[(&Server, &Rc<Cards>)], several: bool, utc_offset: i32) -> Option<NodeRef<'t>> {
    let of = |(server, board): &(&Server, &Rc<Cards>)| {
        let time = hour_and_minute(board.fetch_paused_until?, utc_offset);
        Some(if several {
            format!("{}：{time}", server.name)
        } else {
            time
        })
    };
    let until: Vec<String> = read.iter().filter_map(of).collect();
    let title = "GitHub の API の残りが少ないので、カンバン用のプラグインの fetch を止めています";
    let after = format!(
        "{} に再開します。それまでは、前に fetch で読んだ情報でカードの列を決めます。",
        until.join("、")
    );
    (!until.is_empty()).then(|| callout(t, Tone::Warning, title, [], &after))
}

/// The working servers that gave no board: those where the kanban does not run, or is too old, and those that failed.
fn unanswered<'t>(t: &'t Tree, sources: &[Source]) -> Vec<NodeRef<'t>> {
    let mut failed = Vec::new();
    let mut unavailable = Vec::new();
    for s in sources {
        let Some(error) = &s.latest.error else { continue };
        let name = &s.server.name;
        if s.is_old() {
            let version = s.version.as_deref().unwrap_or_default();
            unavailable.push(format!("{name}：{}", boards::why(version, error)));
        } else if s.version.is_none() {
            unavailable.push(format!("{name}：{error}"));
        } else {
            failed.push(format!("{name}：{error}"));
        }
    }
    let mut out = Vec::new();
    if !failed.is_empty() {
        out.push(callout(
            t,
            Tone::Danger,
            "カンバンを読み込めなかった working server があります",
            failed,
            "",
        ));
    }
    if !unavailable.is_empty() {
        let see = t.row([
            t.link_to("プラグインの画面", Target::gasho("plugins")),
            t.text("で、カンバンの状態を見られます。").small().muted(),
        ]);
        let title = "カンバンを使えない working server があります";
        out.push(callout(t, Tone::Warning, title, unavailable, "").children([see]));
    }
    out
}

fn empty(t: &Tree, no_server: bool) -> NodeRef<'_> {
    let body = "選んだ repo の worktree と自分の Pull request を、次に動く人ごとの列に並べます。選べるのは、working server で Claude Code が信頼しているフォルダーにある repo です。";
    let empty = t.empty("表示するリポジトリを選んでください").icon("square-kanban");
    if no_server {
        let none =
            "選べる working server がありません。カンバンの daemon の部分が動く working server がつながると選べます。";
        return empty.body(format!("{body}\n{none}"));
    }
    let choose = t.button("リポジトリを選ぶ", Target::panel(repos::ID)).primary();
    empty.body(body).actions([choose])
}
