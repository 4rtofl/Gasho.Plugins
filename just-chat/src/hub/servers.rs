// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The working servers that start chats, and the one that new chats run on.

use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::daemons::{self, WorkingServer};
use gasho_plugin::reads::Reads;
use gasho_plugin::shared;
use serde_json::Value;

/// The shared value with the id of the working server that was chosen.
pub const WORKING_SERVER: &str = "workingServer";

/// Said when there is none.
pub const NO_SERVER: &str =
    "チャットを起動できる working server がありません。チャットに対応した gasho-daemon に更新してください。";

gasho_plugin::part_static! {
    /// It is read again when it changed (`changed`).
    pub static CHOSEN: Reads<(), Option<String>> = Reads::new(read).stale_after(Duration::from_secs(60));
}

async fn read((): (), _fresh: bool) -> Result<Option<String>, PluginError> {
    let value = shared::get(WORKING_SERVER).await?;
    Ok(value.as_ref().and_then(Value::as_str).map(str::to_owned))
}

pub async fn choose(id: String) -> Result<(), PluginError> {
    shared::set(WORKING_SERVER, &Value::from(id.as_str())).await?;
    CHOSEN.with(|c| c.edit(&(), |v| *v = Some(id)));
    Ok(())
}

/// Those whose gasho-daemon starts chats.
pub fn all() -> Vec<WorkingServer> {
    let mut all = daemons::all();
    all.retain(|s| s.profiles.iter().any(|p| p == "chat"));
    all
}

/// The plugin's daemon part answers there.
pub fn is_ready(server: &WorkingServer) -> bool {
    server.online && server.plugin_version.is_some()
}

/// The one chosen while it is still listed, else the first that is connected, else the first.
pub fn for_new_chats<'s>(servers: &'s [WorkingServer], chosen: Option<&str>) -> Option<&'s WorkingServer> {
    let is_chosen = |s: &&WorkingServer| Some(&*s.machine.id) == chosen;
    servers
        .iter()
        .find(is_chosen)
        .or_else(|| servers.iter().find(|s| s.online))
        .or(servers.first())
}

/// Why no chat can be started on the working server.
pub fn problem(server: &WorkingServer) -> Option<String> {
    let name = &server.machine.name;
    if !server.online {
        return Some(format!("{name} はオフラインです。"));
    }
    let is_there = server.plugin_version.is_some();
    (!is_there).then(|| format!("{name} で Just Chat の daemon の部分が動いていません。"))
}
