// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Word Meaning of plugin API 2, built one part at a time:
//!
//! - feature daemon, the daemon part (daemon.wasm): the method `meaning` (explain.rs), as the daemon.js of plugin API 1
//!   has it, and the view of the selection's popup ("answer-selection" `meaning`, view.rs), which Gasho's apps draw
//!   from its tree where they draw no app part
//! - feature app, the app part (app.wasm): the same view, which Gasho.GPUI runs, and which asks the daemon part for the
//!   meaning

#[cfg(not(any(feature = "daemon", feature = "app")))]
compile_error!("word-meaning is built one part at a time: with the feature daemon or app");
#[cfg(all(feature = "daemon", feature = "app"))]
compile_error!("word-meaning is built one part at a time: with the feature daemon or app, not both");

#[cfg(feature = "daemon")]
pub mod explain;
pub mod text;
pub mod view;

/// The part the crate is built as.
pub struct WordMeaning;

#[cfg(feature = "app")]
impl gasho_plugin::app::AppPlugin for WordMeaning {
    type View = view::Meaning;
}

#[cfg(feature = "app")]
gasho_plugin::app_plugin!(WordMeaning);

#[cfg(feature = "daemon")]
use gasho_plugin::PluginError;
#[cfg(feature = "daemon")]
use gasho_plugin::daemon::{Call, DaemonPlugin};

#[cfg(feature = "daemon")]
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

#[cfg(feature = "daemon")]
gasho_plugin::daemon_plugin!(WordMeaning);
