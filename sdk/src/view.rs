// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A plugin's views (WIT ui-2.view), and what the host tells and lets them do (WIT ui-types).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt;
use std::rc::Rc;

use crate::bindings::{types, ui_types};
use crate::error::PluginError;
use crate::testing::current;
use crate::tree::{NodeRef, Tree, UiEvent, WitTree};

use crate::bindings::types::Timestamp;
pub use crate::bindings::types::{GithubRepo, MachineInfo, SessionRepo};
pub use crate::bindings::ui_types::{Attachment, NoticeTone};

/// A session, as it stood when it was read (WIT types.session).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    pub id: String,
    /// The id of the working server it runs on.
    pub machine: String,
    /// "claude", "codex", "antigravity", …
    pub agent: String,
    /// Its folder: an absolute path on its working server.
    pub cwd: String,
    pub name: Option<String>,
    /// Started from Gasho.
    pub managed: bool,
    /// "chat": a conversation that belongs to no folder (Just Chat).
    pub profile: Option<String>,
    /// "idle", "busy", "waiting" or "unknown".
    pub status: String,
    pub github: Option<GithubRepo>,
    /// The branch its conversation was recorded on. Its folder may be on another by now: that one is the branch of the
    /// worktree that has the session (`worktrees::all`).
    pub branch: Option<String>,
    pub repos: Vec<SessionRepo>,
    /// What its conversation is about, as its agent or Gasho titled it.
    pub title: Option<String>,
    pub started_at: Option<Timestamp>,
    /// When the person or the agent last did something in it.
    pub last_activity_at: Option<Timestamp>,
    /// How many messages sent to it wait for it to become idle.
    pub pending_inputs: u32,
    /// How many shells, monitors, subagents and workflows its agent runs in the background.
    pub background: u32,
    /// What it said it waits for before it goes on by itself (`gasho-daemon session wait`).
    pub awaiting: Option<String>,
    /// The ids its conversation had before this one, the oldest first: /clear, say, gives it a new one.
    pub previous_ids: Vec<String>,
    /// The model it runs with, as its agent names it.
    pub model: Option<String>,
}

impl From<&types::Session> for Session {
    fn from(s: &types::Session) -> Self {
        Self {
            id: s.id(),
            machine: s.machine(),
            agent: s.agent(),
            cwd: s.cwd(),
            name: s.name(),
            managed: s.managed(),
            profile: s.profile(),
            status: s.status(),
            github: s.github(),
            branch: s.branch(),
            repos: s.repos(),
            title: s.title(),
            started_at: s.started_at(),
            last_activity_at: s.last_activity_at(),
            pending_inputs: s.pending_inputs(),
            background: s.background(),
            awaiting: s.awaiting(),
            previous_ids: s.previous_ids(),
            model: s.model(),
        }
    }
}

/// A worktree, as it stood when it was read (WIT types.worktree).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Worktree {
    /// The id of the working server it is on.
    pub machine: String,
    /// Its top folder: an absolute path.
    pub path: String,
    pub branch: Option<String>,
    /// The folder of its repository.
    pub repo: Option<String>,
    pub github: Option<GithubRepo>,
    /// The ids of Gasho's sessions in it, in the order of their tabs.
    pub sessions: Vec<String>,
}

impl From<&types::Worktree> for Worktree {
    fn from(w: &types::Worktree) -> Self {
        Self {
            machine: w.machine(),
            path: w.path(),
            branch: w.branch(),
            repo: w.repo(),
            github: w.github(),
            sessions: w.sessions(),
        }
    }
}

/// The app a view shows in (WIT ui-types.app-info).
#[derive(Clone, Debug, PartialEq)]
pub struct AppInfo {
    /// "web", "gpui", …
    pub kind: String,
    /// The newest revision of the parts it draws (2: those of this SDK).
    pub revision: u32,
    /// The app's window is narrow (a phone). Whether a split has room for both of its parts is told by the width of its
    /// own place, not by this.
    pub narrow: bool,
    /// The values of the settings with scope "app", as a JSON object.
    pub settings: serde_json::Value,
    /// How many minutes the person's clock is ahead of UTC now: 540 in Japan.
    pub utc_offset: i32,
    /// Whether the person can see the app now. A view that reads something again and again stops while it is false
    /// ([`View::update`] tells).
    pub visible: bool,
    /// What [`Screen::keep`] kept in this app: read it with [`AppInfo::kept`].
    pub kept: Kept,
}

impl AppInfo {
    /// What [`Screen::keep`] kept in this app under this name.
    pub fn kept(&self, name: &str) -> Option<String> {
        match &self.kept.0 {
            KeptIn::Host(app) => app.kept(name),
            KeptIn::Test(all) => all.get(name).cloned(),
        }
    }
}

/// What the plugin kept in an app, by name ([`AppInfo::kept`]). A test gives it: `[("sort", "new")].into()`.
#[derive(Clone)]
pub struct Kept(KeptIn);

#[derive(Clone)]
enum KeptIn {
    /// The host tells one name at a time, not all there are.
    Host(Rc<ui_types::AppInfo>),
    Test(BTreeMap<String, String>),
}

impl Kept {
    pub(crate) fn of_test(all: BTreeMap<String, String>) -> Self {
        Self(KeptIn::Test(all))
    }

    pub(crate) fn in_test(&self) -> BTreeMap<String, String> {
        match &self.0 {
            KeptIn::Host(_) => BTreeMap::new(),
            KeptIn::Test(all) => all.clone(),
        }
    }
}

impl Default for Kept {
    fn default() -> Self {
        Self::of_test(BTreeMap::new())
    }
}

impl<const N: usize> From<[(&str, &str); N]> for Kept {
    fn from(all: [(&str, &str); N]) -> Self {
        Self::of_test(all.map(|(k, v)| (k.to_owned(), v.to_owned())).into())
    }
}

/// Of the host's: the same only when they are of the same moment.
impl PartialEq for Kept {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (KeptIn::Host(a), KeptIn::Host(b)) => Rc::ptr_eq(a, b),
            (KeptIn::Test(a), KeptIn::Test(b)) => a == b,
            _ => false,
        }
    }
}

impl fmt::Debug for Kept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            KeptIn::Host(_) => f.write_str("Kept(in the app)"),
            KeptIn::Test(all) => f.debug_tuple("Kept").field(all).finish(),
        }
    }
}

impl Default for AppInfo {
    fn default() -> Self {
        Self {
            kind: "web".into(),
            revision: 2,
            narrow: false,
            settings: serde_json::Value::Object(Default::default()),
            utc_offset: 540,
            visible: true,
            kept: Kept::default(),
        }
    }
}

impl From<ui_types::AppInfo> for AppInfo {
    fn from(a: ui_types::AppInfo) -> Self {
        Self {
            kind: a.kind(),
            revision: a.revision(),
            narrow: a.narrow(),
            settings: serde_json::from_str(&a.settings())
                .unwrap_or_else(|_| serde_json::Value::Object(Default::default())),
            utc_offset: a.utc_offset(),
            visible: a.visible(),
            kept: Kept(KeptIn::Host(Rc::new(a))),
        }
    }
}

/// Where a view shows, and for what (WIT ui-types.view-context), as it stood when it was read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewContext {
    /// The kind of place: "answer-selection", "session-panel", "page", …
    pub slot: String,
    /// The id of the view, as gasho-plugin.json `contributes` names it.
    pub id: String,
    /// The arguments it was opened with.
    pub params: Vec<(String, String)>,
    pub session: Option<Session>,
    pub worktree: Option<Worktree>,
    /// The text the person selected in a reply (answer-selection).
    pub selected_text: Option<String>,
    /// The reply it was selected in (answer-selection), or the reply a part follows (reply-card-end).
    pub reply_text: Option<String>,
    /// The reply's text before the selected text, and after it (answer-selection).
    pub text_before: Option<String>,
    pub text_after: Option<String>,
    /// The file a file viewer shows: an absolute path on the working server.
    pub file_path: Option<String>,
    pub attachment: Option<Attachment>,
    /// The keys of the fields with [`NodeRef::keep_draft`] in this view that this device has a draft of, the newest first:
    /// what was written there and not sent.
    pub drafts: Vec<String>,
    pub app: AppInfo,
}

impl ViewContext {
    /// One of the arguments it was opened with.
    pub fn param(&self, name: &str) -> Option<String> {
        self.params.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone())
    }
}

/// What a view shows for, now: the SDK puts the new one in it before [`View::update`]. Clones are of the same view.
#[derive(Clone, Debug)]
pub struct Context(Rc<RefCell<Rc<ViewContext>>>);

impl Context {
    pub fn get(&self) -> Rc<ViewContext> {
        self.0.borrow().clone()
    }

    /// Puts `context` in place of the one there is, which it gives.
    fn set(&self, context: ViewContext) -> Rc<ViewContext> {
        self.0.replace(Rc::new(context))
    }
}

/// For a test that makes a view by itself, without [`crate::testing::FakeHost::view`].
impl From<ViewContext> for Context {
    fn from(context: ViewContext) -> Self {
        Self(Rc::new(RefCell::new(Rc::new(context))))
    }
}

impl From<&ui_types::ViewContext> for ViewContext {
    fn from(c: &ui_types::ViewContext) -> Self {
        Self {
            slot: c.slot(),
            id: c.id(),
            params: c.params(),
            session: c.session().as_ref().map(Session::from),
            worktree: c.worktree().as_ref().map(Worktree::from),
            selected_text: c.selected_text(),
            reply_text: c.reply_text(),
            text_before: c.text_before(),
            text_after: c.text_after(),
            file_path: c.file_path(),
            attachment: c.attachment(),
            drafts: c.drafts(),
            app: AppInfo::from(c.app()),
        }
    }
}

/// What a handler asked of the screen an event came from (a fake [`Screen`] keeps them).
#[derive(Clone, Debug, PartialEq)]
pub enum ScreenAction {
    OpenPage {
        page: String,
        params: Vec<(String, String)>,
    },
    OpenPanel {
        panel: String,
        params: Vec<(String, String)>,
    },
    ReplacePanel {
        panel: String,
        params: Vec<(String, String)>,
    },
    ClosePanel,
    OpenSession {
        machine: String,
        session_id: String,
    },
    OpenWorktreeView {
        machine: String,
        path: String,
        view: String,
        params: Vec<(String, String)>,
    },
    OpenUrl(String),
    Toast(String),
    CopyText(String),
    OpenSessionPanel {
        machine: String,
        session_id: String,
        panel: String,
        params: Vec<(String, String)>,
    },
    ReplacePage {
        page: String,
        params: Vec<(String, String)>,
    },
    ReplaceWorktreeView {
        machine: String,
        path: String,
        view: String,
        params: Vec<(String, String)>,
    },
    OpenGasho(String),
    Keep {
        name: String,
        value: Option<String>,
    },
    Notify {
        message: String,
        notice: Notice,
    },
    EndTerminal {
        machine: String,
        session_id: String,
    },
    SendInput {
        machine: String,
        session_id: String,
        text: String,
    },
}

/// What a message at the bottom of the screen has besides its text ([`Screen::notify`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub tone: NoticeTone,
    pub detail: Option<String>,
    /// The label of its button, and the action.
    pub action: Option<(String, String)>,
}

impl Default for Notice {
    fn default() -> Self {
        Self {
            tone: NoticeTone::Info,
            detail: None,
            action: None,
        }
    }
}

impl Notice {
    /// [`NoticeTone::Info`] until then. An error stays until the person closes it.
    pub fn tone(self, tone: NoticeTone) -> Self {
        Self { tone, ..self }
    }

    /// A second line.
    pub fn detail(self, detail: impl Into<String>) -> Self {
        Self {
            detail: Some(detail.into()),
            ..self
        }
    }

    /// A button in it ("元に戻す"), which sends `action` to the view's [`View::handle`] for as long as an app shows it.
    pub fn action(self, label: impl Into<String>, action: impl Into<String>) -> Self {
        Self {
            action: Some((label.into(), action.into())),
            ..self
        }
    }
}

impl From<Notice> for ui_types::NoticeOptions {
    fn from(n: Notice) -> Self {
        let out = Self::new();
        out.set_tone(n.tone);
        if let Some(detail) = n.detail {
            out.set_detail(&detail);
        }
        if let Some((label, action)) = n.action {
            out.set_action(&label, &action);
        }
        out
    }
}

/// The screen an event came from, or that of a view ([`crate::screen_of`]), and what a plugin may do there (WIT
/// ui-types.screen). Once the person went elsewhere since the event, the app goes nowhere for it, but does the rest.
pub struct Screen(ScreenInner);

enum ScreenInner {
    Host(ui_types::Screen),
    Fake(Rc<RefCell<Vec<ScreenAction>>>),
    /// Of a handle that a test runs: the fake host takes what is in it once the handle ended well.
    FakeUntilItEnds(Rc<RefCell<Vec<ScreenAction>>>),
}

impl From<ui_types::Screen> for Screen {
    fn from(s: ui_types::Screen) -> Self {
        Self(ScreenInner::Host(s))
    }
}

impl Screen {
    /// A screen that keeps what it is asked in `actions`, for tests.
    pub fn fake(actions: Rc<RefCell<Vec<ScreenAction>>>) -> Self {
        Self(ScreenInner::Fake(actions))
    }

    /// The screen of a handle that a test runs: `actions` are not asked of the app yet.
    pub(crate) fn fake_until_it_ends(actions: Rc<RefCell<Vec<ScreenAction>>>) -> Self {
        Self(ScreenInner::FakeUntilItEnds(actions))
    }

    fn act(&self, action: ScreenAction) {
        // What can fail says so by itself (try_act).
        let _ = self.try_act(action);
    }

    fn try_act(&self, action: ScreenAction) -> Result<(), PluginError> {
        let s = match &self.0 {
            ScreenInner::Host(s) => s,
            ScreenInner::Fake(actions) => {
                if let Some(host) = current() {
                    host.may_ask(&action).map_err(PluginError::User)?;
                    host.asked_of_screen(&action);
                }
                actions.borrow_mut().push(action);
                return Ok(());
            }
            ScreenInner::FakeUntilItEnds(actions) => {
                if let Some(host) = current() {
                    host.may_ask(&action).map_err(PluginError::User)?;
                }
                actions.borrow_mut().push(action);
                return Ok(());
            }
        };
        match action {
            ScreenAction::OpenPage { page, params } => s.open_page(&page, &params),
            ScreenAction::OpenPanel { panel, params } => s.open_panel(&panel, &params),
            ScreenAction::ReplacePanel { panel, params } => s.replace_panel(&panel, &params),
            ScreenAction::ClosePanel => s.close_panel(),
            ScreenAction::OpenSession { machine, session_id } => s.open_session(&machine, &session_id),
            ScreenAction::OpenWorktreeView {
                machine,
                path,
                view,
                params,
            } => s.open_worktree_view(&machine, &path, &view, &params),
            ScreenAction::OpenUrl(url) => s.open_url(&url),
            ScreenAction::Toast(message) => s.toast(&message),
            ScreenAction::CopyText(text) => s.copy_text(&text),
            ScreenAction::OpenSessionPanel {
                machine,
                session_id,
                panel,
                params,
            } => s.open_session_panel(&machine, &session_id, &panel, &params),
            ScreenAction::ReplacePage { page, params } => s.replace_page(&page, &params),
            ScreenAction::ReplaceWorktreeView {
                machine,
                path,
                view,
                params,
            } => s.replace_worktree_view(&machine, &path, &view, &params),
            ScreenAction::OpenGasho(name) => s.open_gasho(&name),
            ScreenAction::Keep { name, value } => s.keep(&name, value.as_deref()),
            ScreenAction::Notify { message, notice } => s.notify(&message, notice.into()),
            ScreenAction::EndTerminal { machine, session_id } => return s.end_terminal(&machine, &session_id),
            ScreenAction::SendInput {
                machine,
                session_id,
                text,
            } => return s.send_input(&machine, &session_id, &text),
        }
        Ok(())
    }

    pub fn open_page(&self, page: &str, params: &[(String, String)]) {
        self.act(ScreenAction::OpenPage {
            page: page.into(),
            params: params.to_vec(),
        });
    }

    pub fn open_panel(&self, panel: &str, params: &[(String, String)]) {
        self.act(ScreenAction::OpenPanel {
            panel: panel.into(),
            params: params.to_vec(),
        });
    }

    /// In place of the open panel, with no new history entry: tabs.
    pub fn replace_panel(&self, panel: &str, params: &[(String, String)]) {
        self.act(ScreenAction::ReplacePanel {
            panel: panel.into(),
            params: params.to_vec(),
        });
    }

    pub fn close_panel(&self) {
        self.act(ScreenAction::ClosePanel);
    }

    pub fn open_session(&self, machine: &str, session_id: &str) {
        self.act(ScreenAction::OpenSession {
            machine: machine.into(),
            session_id: session_id.into(),
        });
    }

    pub fn open_worktree_view(&self, machine: &str, path: &str, view: &str, params: &[(String, String)]) {
        self.act(ScreenAction::OpenWorktreeView {
            machine: machine.into(),
            path: path.into(),
            view: view.into(),
            params: params.to_vec(),
        });
    }

    /// An https link, in the browser.
    pub fn open_url(&self, url: &str) {
        self.act(ScreenAction::OpenUrl(url.into()));
    }

    /// A short message at the bottom of the screen.
    pub fn toast(&self, message: &str) {
        self.act(ScreenAction::Toast(message.into()));
    }

    pub fn copy_text(&self, text: &str) {
        self.act(ScreenAction::CopyText(text.into()));
    }

    /// A session panel of the plugin beside another session: from a home tile, say.
    pub fn open_session_panel(&self, machine: &str, session_id: &str, panel: &str, params: &[(String, String)]) {
        self.act(ScreenAction::OpenSessionPanel {
            machine: machine.into(),
            session_id: session_id.into(),
            panel: panel.into(),
            params: params.to_vec(),
        });
    }

    /// In place of the open page, with no new history entry: what is picked in it, so that it is there again after a
    /// reload.
    pub fn replace_page(&self, page: &str, params: &[(String, String)]) {
        self.act(ScreenAction::ReplacePage {
            page: page.into(),
            params: params.to_vec(),
        });
    }

    /// In place of the open worktree view, as [`Screen::replace_page`].
    pub fn replace_worktree_view(&self, machine: &str, path: &str, view: &str, params: &[(String, String)]) {
        self.act(ScreenAction::ReplaceWorktreeView {
            machine: machine.into(),
            path: path.into(),
            view: view.into(),
            params: params.to_vec(),
        });
    }

    /// A screen of Gasho's own: "home", "settings" (this plugin's settings), "plugins".
    pub fn open_gasho(&self, name: &str) {
        self.act(ScreenAction::OpenGasho(name.into()));
    }

    /// Keeps a text in the app, under a name of the plugin's own, for all its views there ([`AppInfo::kept`];
    /// [`View::update`] tells them): in what order this person wants a list on this device, say. None forgets it. All of
    /// a plugin's take 16 KiB at most: one that goes past that is not kept.
    pub fn keep(&self, name: &str, value: Option<&str>) {
        self.act(ScreenAction::Keep {
            name: name.into(),
            value: value.map(Into::into),
        });
    }

    /// A message at the bottom of the screen, with more to it than [`Screen::toast`].
    pub fn notify(&self, message: &str, notice: Notice) {
        self.act(ScreenAction::Notify {
            message: message.into(),
            notice,
        });
    }

    /// Ends the shell of a session's terminal, in every app that shows it (needs the permission "terminal"). It fails
    /// only without the permission: what goes wrong after that, the app tells the person.
    pub fn end_terminal(&self, machine: &str, session_id: &str) -> Result<(), PluginError> {
        self.try_act(ScreenAction::EndTerminal {
            machine: machine.into(),
            session_id: session_id.into(),
        })
    }

    /// Sends a message to a session as the person's own, the way the chat box does (needs the permission
    /// "session.input"). It fails only without the permission: what goes wrong after that, the app tells the person.
    pub fn send_input(&self, machine: &str, session_id: &str, text: &str) -> Result<(), PluginError> {
        self.try_act(ScreenAction::SendInput {
            machine: machine.into(),
            session_id: session_id.into(),
            text: text.into(),
        })
    }
}

/// The permission a screen action needs.
pub(crate) fn permission_of(action: &ScreenAction) -> Option<&'static str> {
    match action {
        ScreenAction::EndTerminal { .. } => Some("terminal"),
        ScreenAction::SendInput { .. } => Some("session.input"),
        _ => None,
    }
}

/// A view on a screen (WIT ui-2.view): the host makes one for each place an app shows it, and drops it when the app no
/// longer does.
///
/// `render` waits for nothing: what it shows comes in `handle`, or in tasks the plugin starts ([`crate::spawn`]), which
/// then ask for render again ([`crate::invalidate`] with the view's instance). The host may call `render` while a
/// `handle` waits, so a view keeps its state in a [`RefCell`] and borrows it only between awaits.
///
/// `new`, `update` and `render` are not async: the host stops the whole part when one of them reads or writes a file
/// (`std::fs`, [`crate::files`]). Read in `handle`, in `run` or `call` of the part, or in a task ([`crate::spawn`]), and
/// draw what is kept of it.
pub trait View: Sized + 'static {
    /// `instance`: its id, for [`crate::invalidate`] and [`crate::screen_of`]. `context`: what it shows for, which
    /// [`Context::get`] tells as it is at the moment.
    fn new(instance: String, context: Context) -> Self;

    /// What it shows for changed while it shows, and `context` has the new values: its params (it was gone to with
    /// others), its session or worktree, a setting of the app, what was kept in it, or the screen, which became narrow or
    /// is no longer seen. `before`: the values until then. `render` is asked for after it. A view that reads `context`
    /// when it renders, and has nothing to read again, needs none.
    fn update(&self, before: &ViewContext) {
        let _ = before;
    }

    /// What it shows now: the node returned is the root ([`Tree::nothing`] when there is nothing to show).
    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t>;

    /// Something the person did in it. It takes 60 seconds at most: longer work goes to [`crate::spawn`], and what comes
    /// of it to [`crate::screen_of`].
    ///
    /// What it changes, it takes from the event (`action` "remove 12", or the `key`), not from the [`Context`]: the event
    /// may be of a tree from before the last [`View::update`], when the context was of something else.
    ///
    /// What failed is an error, which the app shows beside the part that was used: with `Ok` the app takes the event for
    /// done, and drops the draft of the form. What was asked of `screen` reaches the app at the end, and not at all with an
    /// error.
    #[allow(async_fn_in_trait)]
    async fn handle(&self, event: UiEvent, screen: Screen) -> Result<(), PluginError> {
        let _ = (event, screen);
        Ok(())
    }
}

/// A view's tree, as the host gets it from render.
pub fn render<V: View>(view: &V) -> WitTree {
    let t = Tree::new();
    let root = view.render(&t).id();
    t.finish(root)
}

/// Tells a view what it shows for from now on, as the host does (ui-2.view.update).
pub(crate) fn update<V: View>(view: &V, context: &Context, new: ViewContext) {
    let before = context.set(new);
    view.update(&before);
}

/// The view of a plugin that has none (its gasho-plugin.json `contributes` names no view of this part).
pub struct NoViews;

impl View for NoViews {
    fn new(_instance: String, _context: Context) -> Self {
        Self
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        t.empty("このプラグインは、ここに出すものがありません")
    }
}
