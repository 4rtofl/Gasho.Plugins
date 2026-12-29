// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The repositories a meeting can be about on a working server.

use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::daemons;
use gasho_plugin::reads::Reads;
use gasho_plugin::text::from_json;

use crate::types::Repositories;

gasho_plugin::part_static! {
    /// By working server. A daemon part before 1.2.0 answers with an error: it has none to pick.
    pub static READ: Reads<String, Repositories> = Reads::new(read).stale_after(Duration::from_secs(60));
}

async fn read(machine: String, _fresh: bool) -> Result<Repositories, PluginError> {
    let answer = daemons::call(&machine, "repositories", "{}").await?;
    from_json(&answer).map_err(|e| PluginError::internal(format!("repositories of {machine}: {e}")))
}
