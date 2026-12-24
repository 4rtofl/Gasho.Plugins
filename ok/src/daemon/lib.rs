// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The daemon part of OK (daemon.wasm): the prompts the person is likely to send next to a session, predicted from the
//! end of its conversation (predict.rs), and the history of what the person sent after the suggestions (history.rs),
//! which the settings screen counts and removes.
#![cfg(feature = "daemon")]

mod history;
mod predict;
mod prompt;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::{Call, DaemonPlugin};
use gasho_plugin::text::from_json;
use gasho_plugin::view::NoViews;
use serde_json::{Value, json};

pub struct Ok;

impl DaemonPlugin for Ok {
    type View = NoViews;

    async fn call(method: String, params: String, call: Call) -> Result<String, PluginError> {
        let failed = |e: &dyn std::fmt::Display| PluginError::internal(format!("{method}: {e}"));
        let answer = match method.as_str() {
            // The prediction for the last reply of the session of the call. `at`: the time of its last activity
            // (SessionInfo.lastActivityAt), so that a new reply is a new call. It goes on without a new reply too: such
            // a call gets the answer already given.
            "predict" => {
                let params: Value = from_json(&params).map_err(|e| failed(&e))?;
                let at = params["at"].as_f64();
                let at = at.ok_or_else(|| PluginError::user("返答の時刻が正しくありません。"))?;
                predict::predict(call.session, at).await?
            }
            // How many examples the history of this working server has.
            "history" => {
                let count = history::read().map_err(|e| failed(&e))?.examples.len();
                json!({ "count": count, "max": history::MAX })
            }
            // Removes the history of this working server.
            "clearHistory" => {
                history::clear().map_err(|e| failed(&e))?;
                json!({ "count": 0, "max": history::MAX })
            }
            _ => return Err(failed(&"no such method")),
        };
        Result::Ok(answer.to_string())
    }
}

gasho_plugin::daemon_plugin!(Ok);
