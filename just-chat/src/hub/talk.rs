// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A chat that is open: its name, which can be changed, and its conversation with a chat box. One whose session Gasho no
//! longer lists is opened again, once by itself.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::hub::host::{self, LogLevel};
use gasho_plugin::time::{now, sleep};
use gasho_plugin::tree::{
    Confirmation, EventValue, FieldValue, NodeRef, Submit, SubmitOn, Target, Tone, Tree, UiEvent,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::PAGE;
use super::agents::{mark, name_of};
use super::chats::{Chat, ChatRef, Item, LISTS, put, take_away};

/// How long a session just started or opened again is waited for: Gasho may list it a little later.
const FRESH: Duration = Duration::from_secs(30);
/// The longest name, in characters.
const MAX_TITLE: usize = 200;

/// What the methods `start` and `reopen` answer.
#[derive(Clone, Deserialize)]
pub struct Opened {
    pub chat: Chat,
    /// What did not work on the way.
    #[serde(default)]
    pub warning: Option<String>,
}

gasho_plugin::part_static! {
    /// The sessions just started or opened again, by working server and id, with until when they are waited for.
    static AWAITED: RefCell<BTreeMap<(String, String), u64>> = RefCell::default();
    /// What did not work when a chat was started, until the chat opens.
    static WARNINGS: RefCell<BTreeMap<ChatRef, String>> = RefCell::default();
}

/// Waits for the session of a chat to be listed, and draws the view again when it was not.
pub fn wait_for(machine: &str, chat: &Chat, instance: &str) {
    let Some(session) = &chat.session_id else { return };
    let until = now() + FRESH.as_millis() as u64;
    AWAITED.with(|a| {
        let mut awaited = a.borrow_mut();
        awaited.retain(|_, until| *until > now());
        awaited.insert((machine.into(), session.clone()), until);
    });
    let instance = instance.to_owned();
    gasho_plugin::spawn(async move {
        sleep(FRESH).await;
        gasho_plugin::invalidate(&instance);
    });
}

fn is_awaited(machine: &str, session: &str) -> bool {
    let key = (machine.to_owned(), session.to_owned());
    AWAITED.with(|a| a.borrow().get(&key).is_some_and(|until| *until > now()))
}

pub fn warn(at: &ChatRef, warning: String) {
    WARNINGS.with(|w| w.borrow_mut().insert(at.clone(), warning));
}

/// An error in words for the person.
pub fn words(e: &PluginError) -> String {
    match e {
        PluginError::User(why) => why.clone(),
        PluginError::Internal(what) => {
            host::log(LogLevel::Error, what);
            "処理に失敗しました。".into()
        }
    }
}

/// The chat that the name of an action has after what it does.
pub fn named_in(action: &str) -> Option<(&str, ChatRef)> {
    let (what, of) = action.split_once(' ')?;
    let (machine, id) = of.rsplit_once('/')?;
    let (machine, id) = (machine.into(), id.into());
    Some((what, ChatRef { machine, id }))
}

pub struct Talk {
    pub at: ChatRef,
    instance: String,
    /// Its session is being started or opened again.
    is_opening: Cell<bool>,
    /// It was opened again since its session was last listed: not by itself once more.
    was_opened: Cell<bool>,
    open_error: RefCell<Option<String>>,
    /// Why it could not be removed.
    error: RefCell<Option<String>>,
    warning: RefCell<Option<String>>,
    /// The id of its session that the list was last told of.
    kept: RefCell<Option<String>>,
    is_renaming: Cell<bool>,
    /// "rename" or "remove", while it is asked for.
    doing: Cell<Option<&'static str>>,
    /// It was removed here.
    pub is_removed: Cell<bool>,
    /// The page shows it.
    pub is_shown: Cell<bool>,
}

impl Talk {
    pub fn new(instance: &str, at: ChatRef, is_shown: bool) -> Self {
        let warning = WARNINGS.with(|w| is_shown.then(|| w.borrow_mut().remove(&at)).flatten());
        Self {
            at,
            instance: instance.into(),
            is_opening: Cell::new(false),
            was_opened: Cell::new(false),
            open_error: RefCell::default(),
            error: RefCell::default(),
            warning: RefCell::new(warning),
            kept: RefCell::default(),
            is_renaming: Cell::new(false),
            doing: Cell::new(None),
            is_removed: Cell::new(false),
            is_shown: Cell::new(is_shown),
        }
    }

    /// Named after the chat: a press on what was shown of one does nothing to another, though the page shows that by then.
    fn action(&self, what: &str) -> String {
        format!("{what} {}/{}", self.at.machine, self.at.id)
    }

    fn redraw(&self) {
        gasho_plugin::invalidate(&self.instance);
    }

    /// Opens it again when Gasho does not list its session any more.
    pub fn look(self: &Rc<Self>, item: &Item) {
        let Some(id) = &item.chat.session_id else { return };
        let Some(session) = &item.session else {
            let waits = self.is_opening.get() || item.chat.removing || is_awaited(&self.at.machine, id);
            if !waits && !self.was_opened.get() && self.doing.get() != Some("remove") {
                self.open();
            }
            return;
        };
        // Listed again: when it goes once more, that is another time.
        self.was_opened.set(false);
        self.open_error.replace(None);
        AWAITED.with(|a| a.borrow_mut().remove(&(self.at.machine.clone(), id.clone())));
        // The session went on under another id (/clear and the like): the list keeps the one it has now.
        let now_runs = &session.id;
        if now_runs == id || self.kept.borrow().as_ref() == Some(now_runs) {
            return;
        }
        self.kept.replace(Some(now_runs.clone()));
        let (at, params) = (self.at.clone(), json!({ "sessionId": now_runs }));
        gasho_plugin::spawn(async move {
            // One that fails is told again when the chat is opened once more.
            let kept = at.change("attach", params, "チャットのセッションを覚え直す").await;
            if let Ok(chat) = kept {
                put(&at.machine, chat);
            }
        });
    }

    /// Has a session run it again, which takes longer than an event may.
    fn open(self: &Rc<Self>) {
        if self.is_opening.replace(true) {
            return;
        }
        self.was_opened.set(true);
        self.open_error.replace(None);
        self.redraw();
        let this = self.clone();
        gasho_plugin::spawn(async move {
            let summary = "チャットの会話を続きから開く";
            match this.at.change::<Opened>("reopen", json!({}), summary).await {
                Ok(opened) => {
                    wait_for(&this.at.machine, &opened.chat, &this.instance);
                    if opened.warning.is_some() {
                        this.warning.replace(opened.warning);
                    }
                    put(&this.at.machine, opened.chat);
                }
                Err(e) => this.could_not_open(&e).await,
            }
            this.is_opening.set(false);
            this.redraw();
        });
    }

    async fn could_not_open(&self, error: &PluginError) {
        let list = LISTS.with(|l| l.clone()).read_again(&self.at.machine).await;
        let is_there = |chat: &Chat| chat.id == self.at.id && !chat.removing;
        if list.is_ok_and(|l| !l.chats.iter().any(is_there)) {
            // Another screen removes it. It is opened again if that is given up.
            self.was_opened.set(false);
        } else {
            self.open_error.replace(Some(words(error)));
        }
    }

    // ---- what it shows ----

    pub fn header(&self, t: &Tree, item: &Item, server: &str, back: Option<Target>) {
        let is_off = self.doing.get().is_some();
        let icon_button = |action: &str, icon: &str, label: &str| {
            let button = t
                .button("", self.action(action))
                .icon(icon)
                .ghost()
                .tooltip(label)
                .key(action);
            button.when(is_off, NodeRef::disabled)
        };
        let remove = icon_button("remove", "trash-2", "削除")
            .confirm(Confirmation::new("セッションも終了します。").button("削除する"))
            .when(self.doing.get() == Some("remove"), NodeRef::busy);
        let head = t
            .header(&*item.title)
            .subtitle(format!("{server} · {}", name_of(&item.chat.agent)))
            .icon(mark(&item.chat.agent))
            .actions([icon_button("rename", "pencil", "名前を変える"), remove]);
        if let Some(back) = back {
            head.back(back);
        }
    }

    pub fn render<'t>(&self, t: &'t Tree, item: &Item) -> NodeRef<'t> {
        let mut shown = Vec::new();
        if let Some(error) = &*self.error.borrow() {
            shown.push(t.text(&**error).small().tone(Tone::Danger).key("error"));
        }
        if let Some(warning) = &*self.warning.borrow() {
            shown.push(t.text(&**warning).small().muted().key("warning"));
        }
        shown.extend(self.conversation(t, item));
        if self.is_renaming.get() {
            shown.push(self.name_form(t, item));
        }
        t.column(shown)
    }

    fn conversation<'t>(&self, t: &'t Tree, item: &Item) -> Vec<NodeRef<'t>> {
        let machine = &*self.at.machine;
        if let Some(session) = &item.session {
            let key = |what: &str| format!("{what} {machine}/{}", session.id);
            return vec![
                t.transcript(machine, &*session.id).key(key("said")),
                t.message_input(machine, &*session.id).pickers().key(key("say")),
            ];
        }
        let says = |text: &str| t.text(text).muted();
        let is_opening = self.is_opening.get();
        let open = |label: &str| {
            let label = if is_opening { "起動しています…" } else { label };
            let button = t.button(label, self.action("open")).primary().key("open");
            button.when(is_opening, NodeRef::busy)
        };
        let error = self.open_error.borrow();
        let why = error.as_ref().map(|e| t.text(&**e).tone(Tone::Danger).key("why"));
        let Some(id) = &item.chat.session_id else {
            let none = says("このチャットのセッションは、まだ起動していません。");
            return [none].into_iter().chain(why).chain([open("起動する")]).collect();
        };
        if item.chat.removing || self.doing.get() == Some("remove") {
            return vec![says("このチャットは、削除の途中です。")];
        }
        if is_opening {
            return vec![says("会話を続きから開いています…")];
        }
        if is_awaited(machine, id) {
            return vec![says("セッションを待っています…")];
        }
        if !self.was_opened.get() {
            return vec![says("会話を続きから開いています…")];
        }
        let new = t.button("新しいチャットを始める", Target::page(PAGE).param("new", "1"));
        let buttons = t.row([open("もう一度開く"), new.key("new")]).key("again");
        let failed = says("このチャットの会話を、続きから開けませんでした。");
        [failed].into_iter().chain(why).chain([buttons]).collect()
    }

    /// Esc closes it, as 「やめる」 does.
    fn name_form<'t>(&self, t: &'t Tree, item: &Item) -> NodeRef<'t> {
        let is_saving = self.doing.get() == Some("rename");
        let name = t
            .field("title", "チャットの名前")
            .value(item.chat.title.clone().unwrap_or_default())
            .placeholder(&*item.title)
            .max_length(MAX_TITLE as u32)
            .autofocus()
            .key("title");
        let label = if is_saving {
            "保存しています…"
        } else {
            "保存"
        };
        let form = t
            .form([name], [Submit::new(label, self.action("save-name"))])
            .trailing([t.button("やめる", self.action("keep-name")).key("keep-name")])
            .submit_on(SubmitOn::Enter)
            .key("name")
            .when(is_saving, |f| f.busy().disabled());
        t.dialog("名前を変える", [form])
            .on_close(self.action("keep-name"))
            .key("rename-it")
    }

    // ---- what the person does ----

    /// `what` the event's action says to do.
    pub async fn handle(self: &Rc<Self>, what: &str, event: UiEvent) -> Result<(), PluginError> {
        match (what, &event.value) {
            ("open", _) => self.open(),
            ("rename", _) => self.is_renaming.set(true),
            ("keep-name", _) => self.is_renaming.set(false),
            ("save-name", EventValue::Form(fields)) => {
                let title = fields.iter().find_map(|(name, value)| match value {
                    FieldValue::Text(text) if name == "title" => Some(&**text),
                    _ => None,
                });
                return self.rename(title.unwrap_or_default()).await;
            }
            ("remove", _) => self.remove(),
            _ => return Ok(()),
        }
        self.redraw();
        Ok(())
    }

    async fn rename(&self, title: &str) -> Result<(), PluginError> {
        if title.chars().count() > MAX_TITLE {
            return Err(PluginError::user(format!("名前は {MAX_TITLE} 字までです。")));
        }
        match self.doing.get() {
            None => {}
            // Sent twice.
            Some("rename") => return Ok(()),
            Some(_) => return Err(PluginError::user("このチャットは、削除の途中です。")),
        }
        self.doing.set(Some("rename"));
        self.redraw();
        let named = self.at.rename(title).await;
        self.doing.set(None);
        self.is_renaming.set(named.is_err());
        self.redraw();
        named
    }

    /// Ends its session and removes it, which may take longer than an event may.
    fn remove(self: &Rc<Self>) {
        if self.doing.get().is_some() {
            return;
        }
        self.doing.set(Some("remove"));
        self.error.replace(None);
        let this = self.clone();
        gasho_plugin::spawn(async move {
            let ended = this.at.change::<Value>("end", json!({}), "チャットを削除する").await;
            match ended {
                Ok(_) => {
                    this.is_removed.set(true);
                    take_away(&this.at);
                    let screen = gasho_plugin::screen_of(&this.instance).filter(|_| this.is_shown.get());
                    if let Some(screen) = screen {
                        screen.open_page(PAGE, &[]);
                    }
                }
                Err(e) => {
                    this.error.replace(Some(words(&e)));
                    LISTS.with(|l| l.reload(&this.at.machine));
                }
            }
            this.doing.set(None);
            this.redraw();
        });
    }
}
