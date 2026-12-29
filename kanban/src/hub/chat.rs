// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! 「プラグインを作る」, the panel beside the board (on a narrow screen, in its place): a conversation with Claude Code
//! about a board plugin, in a session of the working server's board plugins' folder. A new plugin gets its folder (a copy
//! of the sample, if asked) and the repositories chosen once the first message goes. Which plugin it shows is in its
//! params, and so in a link to it.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use gasho_plugin::PluginError;
use gasho_plugin::daemons;
use gasho_plugin::js::trim;
use gasho_plugin::reads::WatchAll;
use gasho_plugin::text::from_json;
use gasho_plugin::tree::{
    Align, ButtonStyle, EventValue, FieldValue, Icon, NodeRef, SelectOption, Submit, SubmitOn, Target, Tone, Tree,
    UiEvent,
};
use gasho_plugin::view::{Context, Screen, View, ViewContext};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::card::{Cards, Chat, ChatState, Desk, new_plugin_problem};
use crate::hub::boards::{self, Ready};
use crate::hub::talk::{self, Place, Request, Talk};
use crate::hub::words;
use crate::hub::work::trust_dialog;

/// The panel's id in gasho-plugin.json.
pub const ID: &str = "plugin";

const PLACEHOLDER: &str = "どのカードを、どの列に置くかを書く";
/// The sample among the board plugins of each working server.
const EXAMPLE: &str = "example";
const UNLISTED: &str = "このセッションは Gasho の一覧に出ていないので、会話を出せません。Beta 機能「カンバン用のプラグインを Claude と話しながら作る」を On にすると出ます（gasho-daemon 1.57.0 から）。";

/// What the person does in the panel.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
enum Action {
    /// Picks the plugin to show: a [`Shown`] as JSON is its value.
    Pick,
    /// 「新しく作る」.
    New {
        server: String,
    },
    /// 「新しい会話」.
    Forget {
        server: String,
        plugin: String,
    },
    OpenAgain {
        server: String,
        plugin: String,
        session: String,
    },
    Send {
        server: String,
        plugin: String,
    },
    /// A message went from Gasho's own chat box.
    Sent {
        server: String,
        plugin: String,
    },
    Trust {
        server: String,
        plugin: String,
        yes: bool,
    },
    ShowBoard,
    // Of a new plugin.
    Server,
    Name {
        server: String,
    },
    Use {
        server: String,
        path: String,
    },
    Sample {
        server: String,
    },
    Idea {
        server: String,
        n: usize,
    },
    Make {
        server: String,
    },
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&json!(self).to_string())
    }
}

/// What the panel shows, as its params say it: a board plugin of a working server, or a new one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shown {
    server: String,
    plugin: Option<String>,
}

impl Shown {
    pub fn plugin(server: &str, plugin: &str) -> Self {
        Self {
            server: server.into(),
            plugin: Some(plugin.into()),
        }
    }

    pub fn params(&self) -> Vec<(String, String)> {
        let server = ("server".into(), self.server.clone());
        match &self.plugin {
            Some(plugin) => vec![server, ("plugin".into(), plugin.clone())],
            None => vec![server, ("new".into(), "1".into())],
        }
    }

    fn of(context: &ViewContext) -> Option<Self> {
        let plugin = context.param("plugin");
        let server = context.param("server")?;
        (plugin.is_some() || context.param("new").is_some()).then_some(Self { server, plugin })
    }

    /// Before one was picked: the plugin the first watched repository uses, or one there is, or a new one.
    fn first(server: &str, desk: Option<&Desk>) -> Self {
        let plugin = desk.and_then(|d| {
            let used = d.watched.iter().filter_map(|w| w.plugin.as_ref());
            let used = used.into_iter().find(|p| d.names.contains(p));
            used.or_else(|| d.names.iter().find(|n| *n != EXAMPLE)).cloned()
        });
        Self {
            server: server.into(),
            plugin,
        }
    }
}

/// What is chosen for a new plugin of a working server, kept in the app: it is there again when the panel is opened
/// again. What is written in the fields is the app's own (keep_draft).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Draft {
    /// Another one for each plugin made here: its fields start with nothing.
    n: u32,
    name: String,
    /// The repositories to use it for, by path.
    repos: BTreeSet<String>,
    sample: bool,
    /// The request taken from IDEAS, and how often one was: the same one is put in the box again.
    idea: Option<usize>,
    ideas: u32,
}

impl Draft {
    fn new(n: u32) -> Self {
        Self {
            n,
            name: String::new(),
            repos: BTreeSet::new(),
            sample: true,
            idea: None,
            ideas: 0,
        }
    }
}

pub struct Panel {
    instance: String,
    context: Context,
    desks: WatchAll<String, Desk>,
    /// Of the working server shown: which cards the work moved.
    boards: WatchAll<String, Cards>,
    /// By working server: those changed since the panel opened.
    drafts: RefCell<BTreeMap<String, Draft>>,
    making: Cell<bool>,
}

impl Drop for Panel {
    fn drop(&mut self) {
        boards::remove_panel(&self.instance);
    }
}

impl View for Panel {
    fn new(instance: String, context: Context) -> Self {
        boards::add_panel(&instance);
        let ids = boards::online_ids();
        Self {
            desks: boards::desks().watch_all(&instance, &context, ids.clone()),
            boards: boards::boards().watch_all(&instance, &context, ids),
            instance,
            context,
            drafts: RefCell::default(),
            making: Cell::new(false),
        }
    }

    fn update(&self, _before: &ViewContext) {
        self.look();
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        self.look();
        self.draw(t)
    }

    async fn handle(&self, event: UiEvent, screen: Screen) -> Result<(), PluginError> {
        let action = serde_json::from_str::<Action>(&event.action);
        let action = action.map_err(|e| PluginError::internal(format!("{}: {e}", event.action)))?;
        let text = match &event.value {
            EventValue::Text(text) => text.as_str(),
            _ => "",
        };
        let on = matches!(event.value, EventValue::Flag(true));
        match action {
            Action::Pick => {
                let shown: Shown = serde_json::from_str(text).map_err(|e| PluginError::internal(e.to_string()))?;
                screen.replace_panel(ID, &shown.params());
            }
            Action::New { server } => screen.replace_panel(ID, &Shown { server, plugin: None }.params()),
            Action::Server => {
                let server = text.to_owned();
                screen.replace_panel(ID, &Shown { server, plugin: None }.params());
            }
            Action::Forget { server, plugin } => return talk::forget(&(server, plugin)).await,
            Action::OpenAgain {
                server,
                plugin,
                session,
            } => talk::open(&(server, plugin), &session, true),
            Action::Send { server, plugin } => return talk::send(&(server, plugin), written(&event.value)?).await,
            Action::Sent { server, plugin } => talk::hold(&(server, plugin), true),
            Action::Trust { server, plugin, yes } => talk::trust(&(server, plugin), yes),
            Action::ShowBoard => screen.close_panel(),
            Action::Name { server } => self.change(&server, &screen, |d| d.name = trim(text).into()),
            Action::Use { server, path } => self.change(&server, &screen, |d| {
                if on {
                    d.repos.insert(path)
                } else {
                    d.repos.remove(&path)
                };
            }),
            Action::Sample { server } => self.change(&server, &screen, |d| d.sample = on),
            Action::Idea { server, n } => self.change(&server, &screen, |d| {
                d.ideas += u32::from(d.idea == Some(n));
                d.idea = Some(n);
            }),
            Action::Make { server } => return self.make(&server, &event.value, &screen).await,
        }
        gasho_plugin::invalidate(&self.instance);
        Ok(())
    }
}

/// The request in a form: one with nothing written is not sent.
fn written(value: &EventValue) -> Result<String, PluginError> {
    let text = texts(value, "text").unwrap_or_default();
    match trim(&text).is_empty() {
        true => Err(PluginError::user("頼むことを書いてください。")),
        false => Ok(text),
    }
}

fn texts(value: &EventValue, field: &str) -> Option<String> {
    let EventValue::Form(fields) = value else { return None };
    fields.iter().find_map(|(name, v)| match v {
        FieldValue::Text(text) if name == field => Some(text.clone()),
        _ => None,
    })
}

fn flag(value: &EventValue, field: &str) -> bool {
    let EventValue::Form(fields) = value else { return false };
    fields
        .iter()
        .any(|(name, v)| name == field && matches!(v, FieldValue::Flag(true)))
}

/// The session that runs the conversation `id` of a working server now, also under another id (/clear).
fn session_of(server: &str, id: &str) -> Option<String> {
    let mut all = daemons::sessions();
    all.retain(|s| s.machine == server);
    let same = all.iter().find(|s| s.id == id);
    let next = || all.iter().find(|s| s.previous_ids.iter().any(|p| p == id));
    Some(same.or_else(next)?.id.clone())
}

/// The name a [`Draft`] is kept by in the app.
fn kept_draft(server: &str) -> String {
    format!("new-plugin {server}")
}

fn note<'t>(t: &'t Tree, text: impl Into<String>) -> NodeRef<'t> {
    t.text(text).muted()
}

impl Panel {
    fn look(&self) {
        let ids = boards::online_ids();
        self.desks.update(&self.context, ids.clone());
        let shown = Shown::of(&self.context.get()).map(|s| s.server);
        let shown = shown.filter(|s| ids.contains(s)).or_else(|| ids.first().cloned());
        self.boards.update(&self.context, shown);
    }

    /// What is chosen for a new plugin of `server`.
    fn draft(&self, server: &str) -> Draft {
        let here = self.drafts.borrow().get(server).cloned();
        let kept = || from_json(&self.context.get().app.kept(&kept_draft(server))?).ok();
        here.or_else(kept).unwrap_or_else(|| Draft::new(0))
    }

    fn change(&self, server: &str, screen: &Screen, f: impl FnOnce(&mut Draft)) {
        let mut draft = self.draft(server);
        f(&mut draft);
        screen.keep(&kept_draft(server), Some(&json!(draft).to_string()));
        self.drafts.borrow_mut().insert(server.into(), draft);
    }

    async fn make(&self, server: &str, value: &EventValue, screen: &Screen) -> Result<(), PluginError> {
        let text = written(value)?;
        let desk = self.desks.latest(&server.to_owned()).value.unwrap_or_default();
        let repos = desk.watched.iter().map(|w| w.path.clone());
        let request = Request {
            name: trim(&texts(value, "name").unwrap_or_default()).into(),
            repos: repos.filter(|p| flag(value, &format!("use {p}"))).collect(),
            sample: flag(value, "sample"),
            text,
        };
        self.making.set(true);
        gasho_plugin::invalidate(&self.instance);
        let made = talk::make(server, request).await;
        self.making.set(false);
        gasho_plugin::invalidate(&self.instance);
        let (server, plugin) = made?;
        self.change(&server, screen, |d| *d = Draft::new(d.n + 1));
        screen.replace_panel(ID, &Shown::plugin(&server, &plugin).params());
        Ok(())
    }

    fn draw<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let ready = boards::ready();
        let picked = Shown::of(&self.context.get());
        let header = t.header("プラグインを作る");
        if let Some(name) = picked.as_ref().and_then(|p| offline(&p.server)) {
            return note(
                t,
                format!("{name} はオフラインです。つながると、続きから会話できます。"),
            );
        }
        let found = picked.as_ref().and_then(|p| ready.iter().find(|r| r.id == p.server));
        let Some(server) = found.or(ready.first()) else {
            return note(
                t,
                "カンバンの daemon の部分が動く working server がつながると、プラグインを作れます。",
            );
        };
        let latest = self.desks.latest(&server.id);
        let Some(desk) = latest.value else {
            return match latest.error {
                Some(e) => t.callout(Tone::Danger, server.why(&e), [] as [NodeRef; 0]),
                None => t.progress("読み込み中…"),
            };
        };
        let shown = picked.filter(|p| p.server == server.id);
        let shown = shown.unwrap_or_else(|| Shown::first(&server.id, Some(&desk)));
        let place = shown.plugin.clone().map(|plugin| (server.id.clone(), plugin));
        if let Some(place) = place.as_ref().filter(|p| desk.chats.contains_key(&p.1)) {
            let forget = Action::Forget {
                server: place.0.clone(),
                plugin: place.1.clone(),
            };
            let busy = talk::of(place).doing.is_some();
            header.actions([t.button("新しい会話", forget.to_string()).when(busy, NodeRef::disabled)]);
        }
        let mut page = vec![self.picker(t, &ready, server, &shown).key("picker")];
        match place {
            Some(place) => self.conversation(t, &mut page, &place, &desk),
            None => page.extend(self.new_plugin(t, &ready, server, &desk)),
        }
        t.column(page).align(Align::Stretch)
    }

    /// The board plugins of all working servers, and 「新しく作る」.
    fn picker<'t>(&self, t: &'t Tree, ready: &[Ready], server: &Ready, shown: &Shown) -> NodeRef<'t> {
        let several = ready.len() > 1;
        let mut options = Vec::new();
        for r in ready {
            let Some(desk) = self.desks.latest(&r.id).value else {
                continue;
            };
            let mut names: BTreeSet<&String> = desk.names.iter().chain(desk.chats.keys()).collect();
            names.extend(shown.plugin.iter().filter(|_| r.id == server.id));
            options.extend(names.into_iter().map(|name| {
                let label = if several {
                    format!("{} · {name}", r.name)
                } else {
                    name.clone()
                };
                SelectOption::new(json!(Shown::plugin(&r.id, name)).to_string(), label)
            }));
        }
        let new = Shown {
            server: server.id.clone(),
            plugin: None,
        };
        options.push(SelectOption::new(json!(new).to_string(), "新しく作る"));
        let select = t.select("plugin", "プラグイン", json!(shown).to_string(), options);
        let new = Action::New {
            server: server.id.clone(),
        };
        t.row([
            select.on_change(Action::Pick.to_string()),
            t.button("新しく作る", new.to_string()).icon("plus"),
        ])
        .align(Align::End)
    }

    fn conversation<'t>(&self, t: &'t Tree, page: &mut Vec<NodeRef<'t>>, place: &Place, desk: &Desk) {
        let (server, plugin) = place;
        let using = desk.watched.iter().filter(|w| w.plugin.as_ref() == Some(plugin));
        let using: Vec<&str> = using.filter_map(|w| w.repo.as_deref()).collect();
        let using = if using.is_empty() {
            "なし".into()
        } else {
            using.join("・")
        };
        page.push(t.text(format!("使っている repo：{using}")).small().muted());
        let talk = talk::of(place);
        if let Some(e) = &talk.error {
            page.push(t.callout(Tone::Danger, e, [] as [NodeRef; 0]).key("error"));
        }
        if let Some(w) = &talk.warning {
            page.push(t.text(w).small().muted());
        }
        let chat = desk.chats.get(plugin);
        let session = chat.and_then(|c| session_of(server, &c.session_id));
        let key = format!("say {server} {plugin}");
        let has_draft = self.context.get().drafts.contains(&key);
        let mut own_box = talk.unsent.is_some() || talk.waits || has_draft;
        match (&session, chat) {
            (Some(id), _) => {
                t.fill();
                page.push(t.transcript(server, id).key(format!("transcript {server} {id}")));
                if let Some(doing) = talk.doing.as_ref().filter(|_| !talk.waits) {
                    page.push(t.progress(doing));
                }
            }
            (None, chat) => match self.without_session(t, place, &talk, chat) {
                Some(why) => page.push(why),
                None => {
                    own_box = true;
                    page.push(note(
                        t,
                        format!(
                            "{plugin} の列の決め方や、カードに出すものを頼めます。Claude Code は置き場の {plugin}/ を書き換え、作業が終わるとボードを描き直します。"
                        ),
                    ));
                }
            },
        }
        if desk.working.as_ref() == Some(plugin) {
            let dot = t.icon(Icon::new("dot").tone(Tone::Accent));
            let text = t.text("作業が終わったら、ボードを描き直します").small();
            page.push(t.row([dot, text]).key("working"));
        }
        page.extend(self.moved(t, place));
        if own_box {
            let send = Action::Send {
                server: server.clone(),
                plugin: plugin.clone(),
            };
            let field = request(t).value(talk.unsent.as_deref().unwrap_or_default()).key(key);
            page.push(composer([field], t, send).key(format!("form {server} {plugin}")));
        } else if let Some(id) = &session {
            let sent = Action::Sent {
                server: server.clone(),
                plugin: plugin.clone(),
            };
            let input = t.message_input(server, id).placeholder(PLACEHOLDER);
            page.push(input.on_sent(sent.to_string()).key(format!("input {server} {id}")));
        }
        page.extend(question(t, place, &talk, &desk.dir));
    }

    /// What stands in place of a conversation that has no session to show; none when it has not begun.
    fn without_session<'t>(&self, t: &'t Tree, place: &Place, talk: &Talk, chat: Option<&Chat>) -> Option<NodeRef<'t>> {
        if let Some(doing) = &talk.doing {
            return Some(t.progress(doing));
        }
        let chat = chat?;
        if chat.state == ChatState::Unlisted {
            return Some(note(t, UNLISTED));
        }
        if chat.state == ChatState::Starting {
            return Some(t.progress("セッションを待っています…"));
        }
        let ended = chat.state == ChatState::Gone && talk.was_opened(&chat.session_id);
        if ended || talk.not_opened.is_some() {
            let (server, plugin) = place.clone();
            let again = Action::OpenAgain {
                server: server.clone(),
                plugin: plugin.clone(),
                session: chat.session_id.clone(),
            };
            let actions = [
                t.button("もう一度開く", again.to_string()).primary(),
                t.button("新しい会話", Action::Forget { server, plugin }.to_string()),
            ];
            let (tone, title, why) = match &talk.not_opened {
                Some(why) => (Tone::Danger, "前の会話を、続きから開けませんでした。", why.as_str()),
                None => (Tone::Neutral, "会話のセッションが終わりました。", ""),
            };
            return Some(t.callout(tone, why, actions).title(title).key("not-opened"));
        }
        // One that is still told as Gasho's is told again soon.
        if chat.state == ChatState::Gone && self.context.get().app.visible {
            talk::open(place, &chat.session_id, false);
        }
        Some(t.progress("会話を続きから開いています…"))
    }

    /// On a narrow screen, where the board does not show beside it: the cards that Claude's work moved.
    fn moved<'t>(&self, t: &'t Tree, (server, plugin): &Place) -> Option<NodeRef<'t>> {
        let moved = boards::moved(server);
        if !self.context.get().app.narrow || moved.plugin.as_ref() != Some(plugin) {
            return None;
        }
        let board = self.boards.latest(server).value?;
        let went = |id: &str, to| moved.from.get(id).is_some_and(|from| *from != to);
        let cards = board.cards.iter().filter(|c| went(&c.state.id, c.column));
        let lines: Vec<String> = cards
            .map(|c| format!("{} → {}", c.state.label, c.column.label()))
            .collect();
        let show = t.button("ボードで見る", Action::ShowBoard.to_string());
        let card = t.callout(Tone::Accent, lines.join("\n"), [show]);
        Some(
            card.title(format!("列が変わったカード {} 枚", lines.len()))
                .key("moved"),
        )
    }

    fn new_plugin<'t>(&self, t: &'t Tree, ready: &[Ready], server: &Ready, desk: &Desk) -> Vec<NodeRef<'t>> {
        let draft = self.draft(&server.id);
        let id = || server.id.clone();
        let of = |what: &str| format!("{what} {} {}", server.id, draft.n);
        let mut form = Vec::new();
        if ready.len() > 1 {
            let options = ready.iter().map(|r| SelectOption::new(&r.id, &r.name));
            let select = t.select("server", "working server", &server.id, options);
            form.push(select.on_change(Action::Server.to_string()).key("server"));
        }
        let name = t.field("name", "名前").keep_draft().max_length(64);
        form.push(
            name.on_change(Action::Name { server: id() }.to_string())
                .key(of("name")),
        );
        form.push(t.text("使う repo").small().muted());
        if desk.watched.is_empty() {
            let none = "表示しているリポジトリがありません。「表示するリポジトリ」で選ぶと、ここで選べます。";
            form.push(t.text(none).small().muted());
        }
        for w in &desk.watched {
            let label = w.repo.as_deref().unwrap_or(&w.path);
            let now = w.plugin.as_ref().map(|p| format!("今は {p}"));
            let path = w.path.clone();
            let checked = draft.repos.contains(&path);
            let check = t.checkbox(format!("use {path}"), label, checked);
            let check = check.hint(now.unwrap_or_else(|| "プラグインなし".into()));
            form.push(
                check
                    .on_change(
                        Action::Use {
                            server: id(),
                            path: path.clone(),
                        }
                        .to_string(),
                    )
                    .key(of(&path)),
            );
        }
        let sample = t.checkbox("sample", "見本（example）を写して始める", draft.sample);
        form.push(
            sample
                .on_change(Action::Sample { server: id() }.to_string())
                .key(of("sample")),
        );
        form.push(t.text("はじめに頼むこと").small().muted());
        let ideas = words::IDEAS.iter().enumerate();
        form.push(t.rows(ideas.map(|(n, idea)| {
            let take = Action::Idea { server: id(), n };
            t.item(*idea).wrap().action(take.to_string())
        })));
        let problem = new_plugin_problem(&draft.name, desk.names.iter().chain(desk.chats.keys()));
        let mut text = request(t).key(of(&format!("text {}", draft.ideas)));
        if let Some(idea) = draft.idea {
            text = text.value(words::IDEAS[idea]);
        }
        if problem.is_none() {
            let using = desk.watched.iter().filter(|w| draft.repos.contains(&w.path));
            let using: Vec<&str> = using
                .map(|w| {
                    w.repo
                        .as_deref()
                        .unwrap_or(&w.path)
                        .rsplit('/')
                        .next()
                        .unwrap_or_default()
                })
                .collect();
            let using = match using.is_empty() {
                true => "ます".into(),
                false => format!("、{} で使います", using.join("・")),
            };
            text = text.hint(format!("送ると {} を作り{using}", draft.name));
        }
        form.push(text);
        let make = Action::Make { server: id() };
        // Enter in the name's field does not send it.
        let form = composer(form, t, make).submit_on(SubmitOn::ModEnter);
        let mut page = vec![form.key(of("new"))];
        if self.making.get() {
            page.push(t.progress(format!("{} を作っています…", draft.name)));
        }
        page
    }
}

fn request(t: &Tree) -> NodeRef<'_> {
    t.field("text", "").multiline().placeholder(PLACEHOLDER).keep_draft()
}

fn composer<'t>(fields: impl IntoIterator<Item = NodeRef<'t>>, t: &'t Tree, action: Action) -> NodeRef<'t> {
    let send = Submit::new("送る", action.to_string()).style(ButtonStyle::Primary);
    t.form(fields, [send.icon("arrow-up")])
        .submit_on(SubmitOn::Enter)
        .reset()
}

fn question<'t>(t: &'t Tree, (server, plugin): &Place, talk: &Talk, dir: &str) -> Option<NodeRef<'t>> {
    let q = talk.question.as_ref()?;
    let answer = |yes| {
        Action::Trust {
            server: server.clone(),
            plugin: plugin.clone(),
            yes,
        }
        .to_string()
    };
    Some(trust_dialog(t, dir, &q.warnings, answer).key("trust"))
}

/// The name of a working server that is not connected.
fn offline(id: &str) -> Option<String> {
    let found = daemons::all().into_iter().find(|s| s.machine.id == id && !s.online);
    Some(found?.machine.name)
}

/// The press that opens the panel at a board plugin.
pub fn target(server: &str, plugin: &str) -> Target {
    let params = Shown::plugin(server, plugin).params();
    params
        .into_iter()
        .fold(Target::panel(ID), |t, (name, value)| t.param(name, value))
}
