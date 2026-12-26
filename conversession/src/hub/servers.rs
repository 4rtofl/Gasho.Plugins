// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The working servers, and the one that new meetings run on.

use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::daemons::{self, WorkingServer};
use gasho_plugin::reads::Reads;
use gasho_plugin::shared;
use serde_json::Value;

/// The shared value with the id of the working server that was chosen.
pub const WORKING_SERVER: &str = "workingServer";

gasho_plugin::part_static! {
    /// It is read again when it changed (`changed`).
    pub static CHOSEN: Reads<(), Option<String>> = Reads::new(read).stale_after(Duration::from_secs(60));
}

gasho_plugin::part_static! {
    /// Why the plugin's daemon part does not run on a working server, as the error of the read: the Gasho server tells it
    /// to who calls a method there, and nowhere else.
    pub static NOT_RUNNING: Reads<String, ()> = Reads::new(call).every(|_, _| Some(Duration::from_secs(8)));
}

async fn call(machine: String, _fresh: bool) -> Result<(), PluginError> {
    daemons::call(&machine, "list", "{}").await.map(drop)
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

/// The plugin's daemon part answers there.
pub fn is_ready(server: &WorkingServer) -> bool {
    server.online && server.plugin_version.is_some()
}

/// The one chosen while it is still listed, else the first that is connected, else the first.
pub fn for_new_meetings<'s>(servers: &'s [WorkingServer], chosen: Option<&str>) -> Option<&'s WorkingServer> {
    let is_chosen = |s: &&WorkingServer| Some(&*s.machine.id) == chosen;
    servers
        .iter()
        .find(is_chosen)
        .or_else(|| servers.iter().find(|s| s.online))
        .or(servers.first())
}

pub fn name_of<'s>(servers: &'s [WorkingServer], id: &'s str) -> &'s str {
    let found = servers.iter().find(|s| s.machine.id == id);
    found.map_or(id, |s| &s.machine.name)
}

/// The ids of those whose meetings are read.
pub fn ready_ids(servers: &[WorkingServer]) -> Vec<String> {
    let ready = servers.iter().filter(|s| is_ready(s));
    ready.map(|s| s.machine.id.clone()).collect()
}

pub fn all() -> Vec<WorkingServer> {
    daemons::all()
}
