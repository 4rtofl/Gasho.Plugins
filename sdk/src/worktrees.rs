// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The worktrees of this working server (WIT worktrees). In a test, they are what [`FakeHost::worktrees`] was given.

use std::time::Duration;

use crate::bindings::daemon::gasho::plugin::worktrees as wit;
use crate::testing::{Asked, FakeHost, current, not_permitted};

pub use crate::view::Worktree;
pub use wit::{Changes, RemoveError, RemoveOptions, RemoveUnusedError, Removed};

// The bindings derive no Default.
#[allow(clippy::derivable_impls)]
impl Default for RemoveOptions {
    fn default() -> Self {
        Self {
            branch: None,
            force: false,
            pushed: Vec::new(),
        }
    }
}

/// The worktrees of the repositories registered with this working server, and those of its sessions.
pub fn all() -> Vec<Worktree> {
    match current() {
        Some(f) => f.0.borrow().worktrees.all.clone(),
        None => wit::all().iter().map(Worktree::from).collect(),
    }
}

/// Removes a worktree with its sessions, as "削除…" of its row in the sidebar does (needs "worktree.remove"). With
/// changes left in it, it is not removed ([`RemoveError::HasChanges`]) unless `force` says so.
pub async fn remove(path: &str, options: RemoveOptions) -> Result<Removed, RemoveError> {
    match current() {
        Some(f) => {
            let call = RemoveCall {
                path: path.to_owned(),
                options,
            };
            f.asked(
                |s| &mut s.worktrees.removes,
                call,
                |_| Err(RemoveError::Failed(not_permitted("worktree.remove"))),
            )
            .await
        }
        None => wit::remove(path.to_owned(), options).await,
    }
}

/// A worktree the plugin asked to remove ([`remove`]), as the fake host keeps it ([`FakeHost::removed_worktrees`]).
#[derive(Clone, Debug, PartialEq)]
pub struct RemoveCall {
    pub path: String,
    pub options: RemoveOptions,
}

/// [`remove`], only when the worktree is not used, which gasho-daemon looks at right before it removes it: no session in it
/// works, waits for an answer, has a message waiting or a task in the background, waits for something to go on, or did
/// anything in the last `unused_for` ([`RemoveUnusedError::InUse`] says by what). Whether someone looks at it does not
/// count. It is `InUse` too while gasho-daemon is not connected to the Gasho server (and right after it connects), and
/// when gasho-daemon could not read the list of sessions. Since plugin API 2.2.
pub async fn remove_unused(
    path: &str,
    options: RemoveOptions,
    unused_for: Duration,
) -> Result<Removed, RemoveUnusedError> {
    match current() {
        Some(f) => {
            let call = RemoveUnusedCall {
                path: path.to_owned(),
                options,
                unused_for,
            };
            f.asked(
                |s| &mut s.worktrees.unused_removes,
                call,
                |_| Err(RemoveUnusedError::Failed(not_permitted("worktree.remove"))),
            )
            .await
        }
        None => {
            let ms = u64::try_from(unused_for.as_millis()).unwrap_or(u64::MAX);
            wit::remove_unused(path.to_owned(), options, ms).await
        }
    }
}

/// A worktree the plugin asked to remove when it is not used ([`remove_unused`]), as the fake host keeps it
/// ([`FakeHost::removed_unused_worktrees`]).
#[derive(Clone, Debug, PartialEq)]
pub struct RemoveUnusedCall {
    pub path: String,
    pub options: RemoveOptions,
    pub unused_for: Duration,
}

/// What the fake host keeps of the worktrees.
#[derive(Default)]
pub(crate) struct Fake {
    all: Vec<Worktree>,
    removes: Asked<RemoveCall, Result<Removed, RemoveError>>,
    unused_removes: Asked<RemoveUnusedCall, Result<Removed, RemoveUnusedError>>,
}

impl FakeHost {
    /// The worktrees [`all`] gives from now on.
    pub fn worktrees(&self, worktrees: &[Worktree]) -> &Self {
        self.0.borrow_mut().worktrees.all = worktrees.to_vec();
        self
    }

    /// What removing a worktree gives ([`remove`]): without it, it fails as without the permission. It does not take
    /// the worktree off [`all`].
    pub fn on_remove_worktree(&self, f: impl FnMut(&RemoveCall) -> Result<Removed, RemoveError> + 'static) -> &Self {
        self.0.borrow_mut().worktrees.removes.on = Some(Box::new(f));
        self
    }

    /// The worktrees the plugin asked to remove, in order.
    pub fn removed_worktrees(&self) -> Vec<RemoveCall> {
        self.0.borrow().worktrees.removes.calls.clone()
    }

    /// What removing a worktree that is not used gives ([`remove_unused`]): as [`FakeHost::on_remove_worktree`].
    pub fn on_remove_unused_worktree(
        &self,
        f: impl FnMut(&RemoveUnusedCall) -> Result<Removed, RemoveUnusedError> + 'static,
    ) -> &Self {
        self.0.borrow_mut().worktrees.unused_removes.on = Some(Box::new(f));
        self
    }

    /// The worktrees the plugin asked to remove when they are not used, in order.
    pub fn removed_unused_worktrees(&self) -> Vec<RemoveUnusedCall> {
        self.0.borrow().worktrees.unused_removes.calls.clone()
    }
}
