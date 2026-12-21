// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The daemon part of Word Meaning of plugin API 2 (daemon.wasm): the method `meaning` (explain.rs), as the daemon.js
//! of plugin API 1 has it, and the view of the selection's popup ("answer-selection" `meaning`, view.rs), which Gasho's
//! apps draw from its tree where they draw no app part.

#[cfg(not(feature = "daemon"))]
compile_error!("word-meaning has only a daemon part: build it with the feature daemon");

pub mod explain;
pub mod view;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::{Call, DaemonPlugin};

/// The daemon part.
pub struct WordMeaning;

impl DaemonPlugin for WordMeaning {
    type View = view::Meaning;

    async fn call(method: String, params: String, _call: Call) -> Result<String, PluginError> {
        match method.as_str() {
            "meaning" => {
                let (word, before, after) = explain::params_of(&params)?;
                let meaning = explain::explain(&word, &before, &after).await?;
                Ok(serde_json::json!({ "meaning": meaning }).to_string())
            }
            _ => Err(PluginError::internal(format!("word-meaning has no method {method}"))),
        }
    }
}

gasho_plugin::daemon_plugin!(WordMeaning);
