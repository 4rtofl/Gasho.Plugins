// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The worktrees of this working server (WIT worktrees). In a test, they are what [`FakeHost::worktrees`] was given.

use crate::bindings::daemon::gasho::plugin::worktrees as wit;
use crate::testing::{Asked, FakeHost, current, not_permitted};

pub use crate::view::Worktree;
pub use wit::{Changes, RemoveError, RemoveOptions, Removed};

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

/// What the fake host keeps of the worktrees.
#[derive(Default)]
pub(crate) struct Fake {
    all: Vec<Worktree>,
    removes: Asked<RemoveCall, Result<Removed, RemoveError>>,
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
}
