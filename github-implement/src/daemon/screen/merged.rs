// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A merged pull request in the worktree of its head branch: removing that worktree and the sessions in it, as "削除…" of
//! its row in the sidebar does. It asks first, naming the folder, the branch and the sessions that end. The head commit
//! goes as pushed, so a squash merge whose branch GitHub deleted is no reason to ask more; uncommitted changes or other
//! commits are, and only a second press removes the worktree with them. Why it was not removed without asking
//! ([`crate::removal`]) shows here too.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::host;
use gasho_plugin::daemon::worktrees::{self, Changes, RemoveError, RemoveOptions, Removed};
use gasho_plugin::gh::State;
use gasho_plugin::tasks::Stop;
use gasho_plugin::time::with_timeout;
use gasho_plugin::tree::{NodeRef, Tone, Tree};
use gasho_plugin::view::{Context, Notice, NoticeTone, Screen, Session, Worktree};

use super::change::{self, Of};
use super::look::Scope;
use super::model::Item;
use super::place::is_same_repo;
use crate::gh::Kind;
use crate::head::trim_slash;
use crate::removal::{self, changes_text, sessions_in};

/// Asks whether to remove it.
pub const ASK: &str = "remove-worktree";
pub const NOT: &str = "remove-worktree-not";
/// Whether its local branch goes too.
pub const BRANCH: &str = "remove-worktree-branch";
pub const NOW: &str = "remove-worktree-now";
/// With the changes in it.
pub const FORCED: &str = "remove-worktree-forced";

const CHANGED: &str = "確かめる中身が変わったので、何も消していません。もう一度確かめてください。";
const BY_ANOTHER: &str = "ほかの画面が、この worktree を削除しています。";

/// The sessions that end scroll past this height, in pixels.
const SESSIONS_HEIGHT: u32 = 160;
/// How long a handler waits for a removal: less than Gasho gives it.
const WAITED: Duration = Duration::from_secs(50);

/// The removal of a worktree that goes on.
struct Removing {
    /// The view that asked for it.
    view: String,
    forced: bool,
}

/// What came of the last removal that a dialog asked for: the worktree is still there.
#[derive(Clone)]
enum Came {
    HasChanges(Changes),
    Failed(String),
}

/// A dialog that is open.
struct Open {
    path: String,
    came: Option<Came>,
}

gasho_plugin::part_static! {
    /// By their folders, for all screens: it goes on after the handler of the press, as it may take longer than one is
    /// given.
    static REMOVING: RefCell<BTreeMap<String, Removing>> = RefCell::default();
    /// By their views: a screen that asks does not take from another one what that was told.
    static OPEN: RefCell<BTreeMap<String, Open>> = RefCell::default();
}

/// None while nothing removes it, else whether its changes go with it.
fn removing(path: &str) -> Option<bool> {
    REMOVING.with(|all| all.borrow().get(path).map(|r| r.forced))
}

/// What the dialog of `view` was told of the worktree.
fn came(view: &str, path: &str) -> Option<Came> {
    OPEN.with(|all| {
        let all = all.borrow();
        all.get(view).filter(|open| open.path == path)?.came.clone()
    })
}

/// The dialog of a view, for as long as it is open.
pub struct Asking {
    view: String,
    pub deletes_branch: bool,
}

impl Asking {
    /// What came of an earlier removal is not of this one.
    pub fn open(this: &mut Option<Self>, view: &str, path: &str) {
        // The one before goes first: it takes what is kept of the view with it.
        *this = None;
        let open = Open {
            path: path.into(),
            came: None,
        };
        OPEN.with(|all| all.borrow_mut().insert(view.into(), open));
        *this = Some(Self {
            view: view.into(),
            deletes_branch: true,
        });
    }

    /// None while the worktree is being removed: the dialog stays until that is done.
    pub fn close(this: &mut Option<Self>, path: &str) {
        if removing(path).is_none() {
            *this = None;
        }
    }
}

impl Drop for Asking {
    fn drop(&mut self) {
        OPEN.with(|all| all.borrow_mut().remove(&self.view));
    }
}

/// The dialogs name the sessions of now.
pub fn sessions_changed() {
    OPEN.with(|all| all.borrow().keys().for_each(|view| gasho_plugin::invalidate(view)));
}

/// Whether the pull request may be the one of the worktree's branch: merged, of the worktree's repository (the screen
/// shows other repositories' too), with the branch that is checked out there, which is not the main worktree (that one
/// cannot be removed).
pub fn may_be_of(item: &Item, repo: &str, w: &Worktree) -> bool {
    let is_merged = item.kind == Kind::Pulls && item.state == State::Merged;
    let is_own = w
        .github
        .as_ref()
        .is_some_and(|own| is_same_repo(&format!("{}/{}", own.owner, own.name), repo));
    let folder = w.repo.as_deref().filter(|f| !f.is_empty());
    let is_main = folder.is_none_or(|f| trim_slash(f) == trim_slash(&w.path));
    is_merged && is_own && item.head.is_some() && item.head == w.branch && !is_main
}

/// The worktree the screen is in, when it is the one of the merged pull request it shows. Its tabs count one merged
/// before from a branch of the same name, or from a fork's, not among its own.
fn worktree<'a>(s: &Scope<'a>, item: &Item) -> Option<&'a Worktree> {
    let w = s.worktree.filter(|w| may_be_of(item, s.repo(), w))?;
    let own = s.page.own.value.as_ref()?;
    own.pulls.iter().any(|p| p.number == item.number).then_some(w)
}

pub fn section<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> Option<NodeRef<'t>> {
    let w = worktree(s, item)?;
    let head = item.head.as_deref()?;
    let words = format!(
        "この Pull request はマージされました。{head} の worktree が要らなければ、中のセッションと一緒に削除できます。"
    );
    let remove = t
        .button("worktree とセッションを削除…", of_worktree(s, ASK, w))
        .icon("trash-2")
        .danger();
    let mut parts = vec![
        t.row([t.icon("folder-x"), t.text("マージ済み").strong()]),
        t.text(words).small(),
        t.row([remove.when(s.waits(), NodeRef::disabled)]),
    ];
    if let Some(why) = removal::problem(&w.path, head) {
        let words = format!("自動では削除しませんでした：{why}");
        parts.push(t.callout(Tone::Warning, words, [] as [NodeRef<'_>; 0]));
    }
    if let Some(asking) = &s.looks.removing {
        parts.push(dialog(t, s, w, head, asking));
    }
    Some(t.card(parts).key("merged"))
}

/// The action, which says of which worktree it is besides the item.
fn of_worktree(s: &Scope<'_>, action: &str, w: &Worktree) -> String {
    s.to(format!("{action}:{}", w.path))
}

fn dialog<'t>(t: &'t Tree, s: &Scope<'_>, w: &Worktree, branch: &str, asking: &Asking) -> NodeRef<'t> {
    let under_way = removing(&w.path);
    let removing = under_way.is_some();
    let came = came(&asking.view, &w.path).filter(|_| !removing);
    let machine = host::machine().name;
    let facts = [
        ("フォルダー", &*w.path),
        ("ブランチ", branch),
        ("working server", &*machine),
    ];
    let fact = |(name, value): (&str, &str)| t.row([t.text(name).muted(), t.text(value).selectable()]);
    let mut parts: Vec<_> = facts.map(fact).into();
    let sessions = sessions_in(&w.path);
    if sessions.is_empty() {
        parts.push(t.text("この worktree にセッションはありません。").muted());
    } else {
        parts.push(t.text(format!("一緒に終わるセッション（{}）", sessions.len())));
        let names = sessions.iter().map(|s| t.item(name(s)).key(&s.id));
        parts.push(t.scroll(t.rows(names), Some(SESSIONS_HEIGHT)));
    }
    let label = format!("ローカルのブランチ {branch} も消す");
    let has_changes = matches!(came, Some(Came::HasChanges(_)));
    parts.push(
        t.checkbox("branch", label, asking.deletes_branch)
            .on_change(s.to(BRANCH))
            .when(removing || has_changes, NodeRef::disabled),
    );
    match &came {
        Some(Came::HasChanges(changes)) => {
            let words = "削除すると、これらは失われます。それでも消すなら「変更を捨てて削除」を押してください。";
            let lost = t.callout(Tone::Warning, words, [] as [NodeRef<'_>; 0]);
            parts.push(lost.title(changes_text(changes)));
        }
        Some(Came::Failed(why)) => parts.push(t.callout(Tone::Danger, why, [] as [NodeRef<'_>; 0])),
        _ => {}
    }
    let forced = has_changes || under_way == Some(true);
    let (label, action) = match forced {
        true => ("変更を捨てて削除", FORCED),
        false => ("削除する", NOW),
    };
    let label = if removing { "削除しています…" } else { label };
    let remove = t
        .button(label, of_worktree(s, action, w))
        .danger()
        .when(removing, NodeRef::busy);
    let remove = remove.when(!forced, |b| b.icon("trash-2"));
    let not = t.button("やめる", s.to(NOT)).when(removing, NodeRef::disabled);
    t.dialog("worktree とセッションを削除", parts)
        .actions([not, remove])
        .on_close(s.to(NOT))
}

fn name(s: &Session) -> String {
    let there = |v: &Option<String>| v.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(Into::into);
    let id = || s.id.chars().take(8).collect();
    there(&s.name).or_else(|| there(&s.title)).unwrap_or_else(id)
}

/// A removal that goes on beside the handler that asked for it, which Gasho gives 60 seconds.
pub struct Removal {
    path: String,
    /// What it gave, once it ended: nothing when the worktree stays. Its work has this too, and sees by the count
    /// whether a handler waits.
    gave: Rc<RefCell<Option<Removed>>>,
    ended: Stop,
}

impl Removal {
    /// Waits for it, not longer than a handler may, and leaves the screen of what is gone. The app does what a handler
    /// asks of its screen also when it closed the view meanwhile, as it does once the worktree is off its list.
    pub async fn leave(self, context: &Context, screen: &Screen) {
        let _ = with_timeout(WAITED, self.ended.stopped()).await;
        if let Some(removed) = self.gave.take() {
            go_home(removed, &self.path, context, screen);
        }
    }
}

fn go_home(removed: Removed, path: &str, context: &Context, screen: &Screen) {
    // Gasho may have forgotten the worktree by now; the view may also have gone to another one.
    if context.get().worktree.as_ref().is_none_or(|w| w.path == path) {
        if let Some(warning) = removed.warning {
            screen.notify(&warning, Notice::default().tone(NoticeTone::Warning));
        }
        screen.open_gasho("home");
    }
}

/// Removes the worktree at `path`. Once it is gone, so is what the view `view` is of: it goes to Gasho's home, by its
/// handler ([`Removal::leave`]), or by itself when that waits no more.
pub fn remove(
    s: &Scope<'_>,
    item: &Item,
    (view, context): (&str, &Context),
    path: &str,
    forced: bool,
) -> Result<Option<Removal>, PluginError> {
    if let Some(by) = REMOVING.with(|all| all.borrow().get(path).map(|r| r.view.clone())) {
        return match by == view {
            true => Ok(None),
            false => Err(PluginError::user(BY_ANOTHER)),
        };
    }
    let w = worktree(s, item).filter(|w| w.path == path);
    // The second press is of the changes that this screen counted.
    let is_next = matches!(came(view, path), Some(Came::HasChanges(_))) == forced;
    let Some((w, asking)) = w.zip(s.looks.removing.as_ref()).filter(|_| is_next) else {
        return Err(PluginError::user(CHANGED));
    };
    let path = w.path.clone();
    let options = RemoveOptions {
        branch: w.branch.clone().filter(|_| asking.deletes_branch),
        force: forced,
        pushed: item.head_oid.iter().cloned().collect(),
    };
    let of = Of {
        repo: s.repo().into(),
        number: item.number,
        kind: item.kind,
    };
    let (view, context) = (view.to_owned(), context.clone());
    let (gave, ended) = (Rc::default(), Stop::new());
    let removal = Removal {
        path: path.clone(),
        gave: Rc::clone(&gave),
        ended: ended.clone(),
    };
    let removing = Removing {
        view: view.clone(),
        forced,
    };
    REMOVING.with(|all| all.borrow_mut().insert(path.clone(), removing));
    change::redraw(&of);
    gasho_plugin::spawn(async move {
        let came = match worktrees::remove(&path, options).await {
            Ok(removed) => {
                if Rc::strong_count(&gave) > 1 {
                    gave.replace(Some(removed));
                } else if let Some(screen) = gasho_plugin::screen_of(&view) {
                    // The handler waits no more, and the view may still be there.
                    go_home(removed, &path, &context, &screen);
                }
                None
            }
            Err(RemoveError::HasChanges(changes)) if !forced => Some(Came::HasChanges(changes)),
            Err(RemoveError::HasChanges(changes)) => Some(Came::Failed(changes_text(&changes))),
            Err(RemoveError::Failed(why)) => Some(Came::Failed(why)),
        };
        REMOVING.with(|all| all.borrow_mut().remove(&path));
        OPEN.with(|all| {
            let mut all = all.borrow_mut();
            if let Some(open) = all.get_mut(&view).filter(|open| open.path == path) {
                open.came = came;
            }
        });
        change::redraw(&of);
        ended.stop();
    });
    Ok(Some(removal))
}
