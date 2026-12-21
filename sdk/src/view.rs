// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A plugin's views (WIT ui.view), and what the host tells and lets them do (WIT ui-types).

use std::cell::RefCell;
use std::rc::Rc;

use crate::bindings::{types, ui_types};
use crate::error::PluginError;
use crate::tree::{NodeRef, Tree, UiEvent, WitTree};

pub use crate::bindings::types::{GithubRepo, MachineInfo, SessionRepo};
pub use crate::bindings::ui_types::Attachment;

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
    pub branch: Option<String>,
    pub repos: Vec<SessionRepo>,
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
    /// The newest revision of the parts it draws (1: `parts`).
    pub revision: u32,
    /// A narrow screen (a phone).
    pub narrow: bool,
    /// The values of the settings with scope "app", as a JSON object.
    pub settings: serde_json::Value,
}

impl Default for AppInfo {
    fn default() -> Self {
        Self {
            kind: "web".into(),
            revision: 1,
            narrow: false,
            settings: serde_json::Value::Object(Default::default()),
        }
    }
}

impl From<&ui_types::AppInfo> for AppInfo {
    fn from(a: &ui_types::AppInfo) -> Self {
        Self {
            kind: a.kind(),
            revision: a.revision(),
            narrow: a.narrow(),
            settings: serde_json::from_str(&a.settings())
                .unwrap_or_else(|_| serde_json::Value::Object(Default::default())),
        }
    }
}

/// Where a view shows, and for what (WIT ui-types.view-context), as it stood when the view was made.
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
    pub app: AppInfo,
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
            app: AppInfo::from(&c.app()),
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
}

/// The screen an event came from, and what a handler may do there (WIT ui-types.screen).
pub struct Screen(ScreenInner);

enum ScreenInner {
    Host(ui_types::Screen),
    Fake(Rc<RefCell<Vec<ScreenAction>>>),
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

    fn act(&self, action: ScreenAction) {
        match &self.0 {
            ScreenInner::Fake(actions) => actions.borrow_mut().push(action),
            ScreenInner::Host(s) => match action {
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
            },
        }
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
}

/// A view on a screen (WIT ui.view): the host makes one for each place an app shows it, and drops it when the app no
/// longer does.
///
/// `render` waits for nothing: what it shows comes in `handle`, or in tasks the plugin starts ([`crate::spawn`]), which
/// then ask for render again ([`crate::invalidate`] with the view's instance). The host may call `render` while a
/// `handle` waits, so a view keeps its state in a [`RefCell`] and borrows it only between awaits.
pub trait View: Sized + 'static {
    /// `instance`: its id, for [`crate::invalidate`].
    fn new(instance: String, context: ViewContext) -> Self;

    /// What it shows now: the node returned is the root.
    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t>;

    /// Something the person did in it.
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

/// The view of a plugin that has none (its gasho-plugin.json `contributes` names no view of this part).
pub struct NoViews;

impl View for NoViews {
    fn new(_instance: String, _context: ViewContext) -> Self {
        Self
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        t.empty("このプラグインは、ここに出すものがありません")
    }
}
