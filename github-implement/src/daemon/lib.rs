// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! GitHub Implement: a worktree's issues and pull requests in tabs beside its sessions, one of them in full, and what can
//! be changed there, all with gh through gasho-daemon (`gasho_plugin::daemon::github`).
//!
//! [`screen`] draws the views and answers what is pressed; it reads and changes through the operations ([`ops`]).
//! What those share is in [`core`] (how old an answer may be, the reads of a worktree's items and of one item), [`gh`]
//! (gh's arguments and answers), [`detail`] (what is read of one item), [`store`] and [`seen`] (what is kept in the
//! data-dir). [`background`] reads the worktrees again while no app is open, and [`removal`] removes the merged ones.
#![cfg(feature = "daemon")]

mod background;
mod core;
mod detail;
mod edit_was;
mod gh;
mod head;
mod news;
mod ops;
mod removal;
mod screen;
mod seen;
mod store;
mod text_file;
mod threads;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::{Call, DaemonPlugin};
use gasho_plugin::text::from_json;
use gasho_plugin::tree::WitTree;
use gasho_plugin::view::{Session, Worktree};
use serde_json::Value;

use crate::ops::Kind;

pub struct GitHubImplement;

impl DaemonPlugin for GitHubImplement {
    type View = screen::Views;

    async fn run() -> Result<(), PluginError> {
        background::run().await;
        Ok(())
    }

    async fn stop() {
        background::stop();
    }

    fn changed(what: String, _: Option<String>) {
        screen::changed(&what);
    }

    fn contributions(place: String, _: Option<Session>, worktree: Option<Worktree>) -> WitTree {
        screen::contributions(&place, worktree.as_ref())
    }

    /// gasho-plugin.json names no methods, so nothing in Gasho calls this: only the samples (test/samples.rs) do, which
    /// hold what the operations ask gh for and answer.
    async fn call(method: String, params: String, _: Call) -> Result<String, PluginError> {
        let kind = match method.as_str() {
            "read" => Kind::Read,
            "write" => Kind::Write,
            _ => {
                return Err(PluginError::internal(format!(
                    "github-implement has no method {method}"
                )));
            }
        };
        let p: Value = from_json(&params).unwrap_or_default();
        Ok(ops::run(kind, &p).await?.to_string())
    }
}

gasho_plugin::daemon_plugin!(GitHubImplement);
