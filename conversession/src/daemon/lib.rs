// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The daemon part of Conversession (daemon.wasm): it keeps the meetings in its data-dir, and makes them go on with
//! claude, codex and agy of the working server.
#![cfg(feature = "daemon")]

use std::rc::Rc;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::{Call, DaemonPlugin, host};
use gasho_plugin::view::NoViews;

pub mod agy;
pub mod cli;
pub mod codex_models;
pub mod engine;
pub mod prompts;
pub mod store;
pub mod types;
mod words;
mod work;

use engine::Engine;

gasho_plugin::part_static! {
    static ENGINE: Rc<Engine> = Rc::new(Engine::new(&host::data_dir()));
}

pub struct Conversession;

impl DaemonPlugin for Conversession {
    type View = NoViews;

    /// Reads the meetings, and writes none of them: those that were going on wait to be told to.
    async fn run() -> Result<(), PluginError> {
        let engine = ENGINE.with(Rc::clone);
        engine.ready().map_err(|e| PluginError::internal(e.to_string()))
    }

    async fn stop() {
        ENGINE.with(Rc::clone).stop().await;
    }

    async fn call(method: String, params: String, _call: Call) -> Result<String, PluginError> {
        ENGINE.with(Rc::clone).call(&method, &params).await
    }
}

gasho_plugin::daemon_plugin!(Conversession);
