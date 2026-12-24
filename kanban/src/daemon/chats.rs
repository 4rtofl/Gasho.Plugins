// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The conversation last used for each board plugin in the board's 「プラグインを作る」 panel, kept in chats.json of the
//! kanban's data-dir: the panel opens it again for that plugin. Only the session's id is kept; the conversation itself is
//! Claude Code's, on the working server.

use std::path::{Path, PathBuf};

use gasho_plugin::PluginError;
use gasho_plugin::daemon::host;
use gasho_plugin::files::write_json;
use gasho_plugin::text::{from_json, js_len};
use serde_json::{Map, Value};

use crate::daemon::board::is_plugin_name;

fn file() -> PathBuf {
    Path::new(&host::data_dir()).join("chats.json")
}

fn is_session(id: &str) -> bool {
    (1..=200).contains(&js_len(id))
}

/// { plugin: sessionId }: as the file has it now. A broken file is taken for none.
pub fn all() -> Map<String, Value> {
    let read = std::fs::read(file()).ok();
    let read = read.and_then(|b| from_json::<Value>(&String::from_utf8_lossy(&b)).ok());
    let Some(Value::Object(mut chats)) = read else {
        return Map::new();
    };
    chats.retain(|name, id| is_plugin_name(name) && id.as_str().is_some_and(is_session));
    chats
}

/// Keeps { plugin, sessionId } as the plugin's conversation, or forgets the plugin's without `sessionId`; all of them.
pub fn remember(params: &Value) -> Result<Map<String, Value>, PluginError> {
    let plugin = params["plugin"].as_str().filter(|p| is_plugin_name(p));
    let session = params.get("sessionId");
    let Some(plugin) = plugin.filter(|_| session.is_none_or(|s| s.as_str().is_some_and(is_session))) else {
        return Err(PluginError::user("覚える会話の指定が正しくありません。"));
    };
    let mut next = all();
    match session {
        Some(id) => drop(next.insert(plugin.into(), id.clone())),
        None => drop(next.shift_remove(plugin)),
    }
    write_json(file(), &next).map_err(|e| PluginError::user(format!("会話を覚えられませんでした：{e}")))?;
    Ok(next)
}
