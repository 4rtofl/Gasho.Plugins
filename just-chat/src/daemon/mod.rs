// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The daemon part of Just Chat (daemon.wasm): the list of this working server's chats and their folders (store.rs), and
//! the sessions that run them (running.rs). GPUI and Mobile call the methods of the list too, and start and remove the
//! sessions themselves, so the names, params and answers of those stay as they are.

mod running;
mod store;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::{Call, DaemonPlugin};
use gasho_plugin::text::from_json;
use gasho_plugin::view::NoViews;
use serde_json::Value;

pub struct JustChat;

impl DaemonPlugin for JustChat {
    type View = NoViews;

    // Nothing waits (`.await`) between reading the list and writing it, so that the changes of two calls at once are
    // made one after the other, and neither is lost.
    async fn call(method: String, params: String, _call: Call) -> Result<String, PluginError> {
        let params: Value = from_json(&params).map_err(|e| PluginError::internal(format!("{method}: {e}")))?;
        let (id, now) = (&params["id"], gasho_plugin::time::now());
        let answer = match method.as_str() {
            "list" => store::list(now),
            "open" => store::open(id, now),
            "create" => store::create(&params, now),
            "attach" => store::attach(id, &params["sessionId"], now),
            "rename" => store::rename(id, &params["title"], now),
            "startRemove" => store::start_remove(id, now),
            "cancelRemove" => store::cancel_remove(id, now),
            "remove" => store::remove(id),
            "start" => running::start(&params).await,
            "reopen" => running::reopen(id).await,
            "end" => running::end(id).await,
            _ => Err(PluginError::internal(format!("no method {method}"))),
        }?;
        Ok(answer.to_string())
    }
}

gasho_plugin::daemon_plugin!(JustChat);
