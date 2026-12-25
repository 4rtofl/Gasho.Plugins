// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The view of every place: the screen of the kind that its params name, and the events that came to it.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::time::{now, sleep};
use gasho_plugin::tree::{
    CardMove, EventValue, FieldValue, NodeRef, SelectOption, SplitNarrow, Tab, Target, TaskChange, Tree, UiEvent,
};
use gasho_plugin::view::{Context, Notice, NoticeTone, Screen, Session, View, ViewContext, Worktree};

use crate::contributions;
use crate::events::Events;
use crate::kinds::{self, KINDS, Kind};
use crate::known::Known;
use crate::places::{FULL_PAGE, PAGE, STAT_TILE};

const SECOND: Duration = Duration::from_secs(1);
/// How long a view that was asked to shows nothing: its own button to come back is not there either.
const NOTHING_FOR: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Default, PartialEq)]
enum Shown {
    #[default]
    All,
    /// The head of the page or the panel, and nothing below it.
    Head,
    Nothing,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Open {
    Dialog,
    WideDialog,
}

/// What the person did in a view: it goes with the view.
pub struct State {
    pub events: Events,
    shown: Shown,
    /// When the view was made: the times shown are around it.
    pub since: u64,
    /// The session that the person picked ("machine id"), in a view that is of none.
    pub session: Option<String>,
    pub dialog: Option<Open>,
    /// The work that goes on after `handle` returned.
    pub working: bool,
    pub pressed: bool,
    /// The items of the task list.
    pub tasks: Vec<bool>,
    pub label: String,
    pub labels: Vec<String>,
    /// Those the person made.
    pub new_labels: Vec<String>,
    pub search: String,
    pub tab: String,
    pub title_error: bool,
    pub badges: Vec<String>,
    /// The columns of the board, by their id, with the keys of their cards.
    pub board: Vec<(&'static str, Vec<String>)>,
    /// The params before the last update, and how many there were.
    pub updated: Option<(u32, Vec<(String, String)>)>,
}

impl State {
    fn new() -> Self {
        let cards = |keys: &[&str]| keys.iter().map(|k| (*k).to_owned()).collect();
        Self {
            events: Events::default(),
            shown: Shown::default(),
            since: now(),
            session: None,
            dialog: None,
            working: false,
            pressed: false,
            tasks: vec![true, false, false],
            label: "docs".into(),
            labels: vec!["bug".into()],
            new_labels: Vec::new(),
            search: String::new(),
            tab: "first".into(),
            title_error: false,
            badges: cards(&["bug", "docs"]),
            board: vec![
                ("todo", cards(&["card-1", "card-2", "card-3"])),
                ("doing", cards(&["card-4"])),
                ("done", cards(&["card-5"])),
                ("none", Vec::new()),
            ],
            updated: None,
        }
    }

    /// The card goes to its new place: none that is not on the board does.
    fn move_card(&mut self, m: &CardMove) {
        let mut card = None;
        for (_, cards) in &mut self.board {
            if let Some(at) = cards.iter().position(|c| *c == m.card) {
                card = Some(cards.remove(at));
            }
        }
        let to = self.board.iter_mut().find(|(id, _)| *id == m.to_column);
        if let (Some(card), Some((_, cards))) = (card, to) {
            cards.insert((m.index as usize).min(cards.len()), card);
        }
    }

    /// What the event changes of what the view shows. The rest only shows the event.
    fn take(&mut self, event: &UiEvent) {
        match (event.action.as_str(), &event.value) {
            ("head-only", _) => self.shown = Shown::Head,
            ("all", _) => self.shown = Shown::All,
            ("nothing", _) => self.shown = Shown::Nothing,
            ("dialog", _) => self.dialog = Some(Open::Dialog),
            ("dialog-wide", _) => self.dialog = Some(Open::WideDialog),
            ("dialog-close", _) => self.dialog = None,
            ("work", _) => self.working = true,
            ("pressed", _) => self.pressed = !self.pressed,
            ("task", EventValue::Task(TaskChange { index, checked })) => {
                if let Some(task) = self.tasks.get_mut(*index as usize) {
                    *task = *checked;
                }
            }
            ("picked", EventValue::Text(v)) => self.label = v.clone(),
            ("labels", EventValue::Texts(v)) => self.labels = v.clone(),
            ("search", EventValue::Text(v)) => self.search = v.clone(),
            ("create", EventValue::Text(v)) => {
                self.new_labels.push(v.clone());
                self.labels.push(v.clone());
            }
            ("tab", EventValue::Text(v)) => self.tab = v.clone(),
            ("session", EventValue::Text(v)) => self.session = Some(v.clone()),
            ("remove-badge", _) => self.badges.retain(|b| Some(b) != event.key.as_ref()),
            ("badges", _) => self.badges = vec!["bug".into(), "docs".into()],
            ("send", EventValue::Form(fields)) => {
                self.title_error = fields.iter().any(|(name, value)| {
                    name == "title" && matches!(value, FieldValue::Text(v) if v.trim().is_empty())
                });
            }
            ("move", EventValue::Move(m)) => self.move_card(m),
            _ => {}
        }
    }
}

/// What a screen is drawn from.
pub struct Scene<'a> {
    pub state: &'a State,
    pub context: &'a ViewContext,
    pub known: &'a Known,
}

impl Scene<'_> {
    /// The session that the view is of, or the one picked in it, or the first there is.
    pub fn session(&self) -> Option<&Session> {
        let picked = self.state.session.as_deref();
        let known = &self.known.sessions;
        let of_view = self.context.session.as_ref();
        of_view
            .or_else(|| known.iter().find(|s| picked == Some(session_key(s).as_str())))
            .or_else(|| known.first())
    }

    /// The worktree that the view is of, or the first there is.
    pub fn worktree(&self) -> Option<&Worktree> {
        self.context.worktree.as_ref().or_else(|| self.known.worktrees.first())
    }
}

/// A session, as the value of a picker's option.
pub fn session_key(session: &Session) -> String {
    format!("{} {}", session.machine, session.id)
}

pub struct Gallery {
    instance: String,
    context: Context,
    state: Rc<RefCell<State>>,
}

impl View for Gallery {
    fn new(instance: String, context: Context) -> Self {
        contributions::shown(&instance);
        Self {
            instance,
            context,
            state: Rc::new(RefCell::new(State::new())),
        }
    }

    fn update(&self, before: &ViewContext) {
        let updated = &mut self.state.borrow_mut().updated;
        let count = updated.as_ref().map_or(0, |(count, _)| *count);
        *updated = Some((count + 1, before.params.clone()));
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let (state, context, known) = (self.state.borrow(), self.context.get(), Known::now());
        let scene = Scene {
            state: &state,
            context: &context,
            known: &known,
        };
        if state.shown == Shown::Nothing {
            return t.nothing();
        }
        if context.slot == "home-tile" {
            return tile(t, &scene);
        }
        let kind = kinds::kind(context.param("kind").as_deref());
        let head = t.header("部品の見本").icon("box");
        if state.shown == Shown::Head {
            head.actions([t.button("全部を出す", "all")]);
            return t.nothing();
        }
        let head = head.actions([
            t.button("見出しだけ", "head-only").ghost(),
            t.button("5 秒だけ消す", "nothing").icon("eye-off").ghost(),
        ]);
        if context.id == FULL_PAGE {
            head.subtitle("画面いっぱい").back(Target::page(PAGE));
            return full(t, &scene);
        }
        head.subtitle(kind.title);
        // The terminal and the conversation are as high as the place.
        if kind.id == "gasho" {
            t.fill();
        }
        let shown = t
            .column([(kind.draw)(t, &scene), events(t, &state)])
            .align(gasho_plugin::tree::Align::Stretch)
            .key(kind.id);
        if context.slot == "page" {
            return t
                .split(shown, contents(t, kind))
                .side_first()
                .side_width(200)
                .narrow(SplitNarrow::SideAbove);
        }
        // A narrow place: the kinds are in a select.
        let options = KINDS.iter().map(|k| SelectOption::new(k.id, k.title));
        let select = t.select("kind", "見るもの", kind.id, options).on_change("kind");
        t.column([select.key("kind"), shown])
            .align(gasho_plugin::tree::Align::Stretch)
    }

    async fn handle(&self, event: UiEvent, screen: Screen) -> Result<(), PluginError> {
        {
            let mut state = self.state.borrow_mut();
            state.events.add(&event);
            state.take(&event);
        }
        let done = self.act(event, screen).await;
        gasho_plugin::invalidate(&self.instance);
        done
    }
}

impl Gallery {
    /// What the event does besides changing the state.
    async fn act(&self, event: UiEvent, screen: Screen) -> Result<(), PluginError> {
        match (event.action.as_str(), event.value) {
            ("nothing", _) => self.after(NOTHING_FOR, |state, _| state.shown = Shown::All),
            ("work", _) => self.after(3 * SECOND, |state, screen| {
                state.working = false;
                if let Some(screen) = screen {
                    let notice = Notice::default().tone(NoticeTone::Success);
                    screen.notify("終わりました", notice.detail("handle が答えたあとの、3 秒の仕事です"));
                }
            }),
            ("slow", _) => sleep(3 * SECOND).await,
            ("fail", _) => return Err(PluginError::user("わざと失敗させました。")),
            ("kind", EventValue::Text(kind)) => self.go(&screen, &kind),
            (name, _) => {
                let Some(name) = name.strip_prefix("ask-") else {
                    return Ok(());
                };
                if name == "later" {
                    self.after(3 * SECOND, |_, screen| {
                        if let Some(screen) = screen {
                            screen.toast("3 秒前に頼まれた知らせです");
                        }
                    });
                    return Ok(());
                }
                let (state, context, known) = (self.state.borrow(), self.context.get(), Known::now());
                let scene = Scene {
                    state: &state,
                    context: &context,
                    known: &known,
                };
                return kinds::ask(name, &scene, &screen);
            }
        }
        Ok(())
    }

    /// Shows another kind in the same place, with no step to go back.
    fn go(&self, screen: &Screen, kind: &str) {
        let context = self.context.get();
        let params = [("kind".to_owned(), kind.to_owned())];
        match (&*context.slot, &context.worktree) {
            ("worktree-view", Some(w)) => screen.replace_worktree_view(&w.machine, &w.path, &context.id, &params),
            _ => screen.replace_panel(&context.id, &params),
        }
    }

    /// Does `then` after a while, and draws the view again. The screen is none once no app shows it.
    fn after(&self, time: Duration, then: impl FnOnce(&mut State, Option<Screen>) + 'static) {
        let (state, instance) = (self.state.clone(), self.instance.clone());
        gasho_plugin::spawn(async move {
            sleep(time).await;
            then(&mut state.borrow_mut(), gasho_plugin::screen_of(&instance));
            gasho_plugin::invalidate(&instance);
        });
    }
}

impl Drop for Gallery {
    fn drop(&mut self) {
        contributions::hidden(&self.instance);
    }
}

fn events<'t>(t: &'t Tree, state: &State) -> NodeRef<'t> {
    state
        .events
        .draw(t, "届いた操作", "押す・選ぶ・打つと、届いた中身がここに出ます。")
}

/// The kinds, for the page: each opens the page with its own param.
fn contents<'t>(t: &'t Tree, shown: &Kind) -> NodeRef<'t> {
    let mut items: Vec<_> = KINDS
        .iter()
        .map(|k| {
            t.item(k.title)
                .icon(k.icon)
                .press(Target::page(PAGE).param("kind", k.id))
                .when(k.id == shown.id, NodeRef::selected)
                .key(k.id)
        })
        .collect();
    items.push(
        t.item("画面いっぱい")
            .icon("square-kanban")
            .press(Target::page(FULL_PAGE))
            .key("full"),
    );
    t.rows(items).key("contents")
}

/// The page that is as high as the screen: each tab has a part that takes the height left.
fn full<'t>(t: &'t Tree, scene: &Scene) -> NodeRef<'t> {
    t.fill();
    let log = (1..=200).map(|n| format!("{n} 行目")).collect::<Vec<_>>().join("\n");
    let long = |title: &str| {
        let lines = (1..=60).map(|n| t.text(format!("{title} {n}")));
        t.scroll(t.column(lines), None).key(title)
    };
    let split = t.split(long("本文"), long("一覧")).side_first().side_width(240);
    let board = t.split(
        kinds::board(t, scene),
        t.scroll(events(t, scene.state), None).key("events"),
    );
    t.tabs(
        "board",
        [
            Tab::new("board", "ボード").icon("square-kanban").child(board),
            Tab::new("split", "2 つ並べる").icon("table-2").child(split),
            Tab::new("log", "終わりから見せる")
                .icon("arrow-down")
                .child(t.scroll(t.code(log), None).follow_end().key("log")),
        ],
    )
    .key("full")
}

fn tile<'t>(t: &'t Tree, scene: &Scene) -> NodeRef<'t> {
    let count = scene.state.events.count;
    let nothing = t.button("5 秒だけ消す", "nothing").icon("eye-off").ghost();
    if scene.context.id == STAT_TILE {
        let press = t.button("", "press").icon("plus").tooltip("数を増やす");
        return t.column([t.text(count.to_string()).heading(), t.row([press, nothing])]);
    }
    let open = t.button("見本を開く", Target::page(PAGE)).icon("box").primary();
    let press = t.button("押す", "press").icon("hand");
    let fail = t.button("失敗させる", "fail").danger();
    t.column([t.row([open, press, fail, nothing]), events(t, scene.state)])
}
