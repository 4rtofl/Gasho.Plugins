// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the kanban's screen in TypeScript asked, up to 1.4: no part of the component. The samples of test/samples/, which
//! say how the daemon part in TypeScript read the repositories and ran the board plugins, are of these methods.

use gasho_plugin::PluginError;
use serde_json::Value;

use crate::card::new_plugin_problem;
use crate::daemon::{chats, folder, look, place, reader};

/// Makes the folder of a new board plugin { name }, a copy of the sample with { sample: true }.
async fn create_plugin(params: &Value) -> Result<Value, PluginError> {
    let sample = match params.get("sample") {
        None => Some(false),
        Some(sample) => sample.as_bool(),
    };
    let (Some(name), Some(sample)) = (params["name"].as_str(), sample) else {
        return Err(PluginError::user("作るプラグインの指定が正しくありません。"));
    };
    if let Some(problem) = new_plugin_problem(name, &folder::names()) {
        return Err(PluginError::user(problem));
    }
    let made = folder::create(name, sample).await;
    let changed = made.map_err(|e| PluginError::user(format!("{name} を作れませんでした：{e}")))?;
    reader::plugins_changed(&changed);
    Ok(folder::current())
}

pub async fn call(method: &str, params: &Value) -> Result<Value, PluginError> {
    Ok(match method {
        // The repositories as last read (Board of the screen).
        "board" => {
            look().await;
            reader::board()
        }
        // The board plugins in the folder, and why those that cannot be used cannot (PluginSet).
        "plugins" => {
            look().await;
            folder::current()
        }
        // Watches { paths } from now on, with { plugins } (the board plugin of each, by path).
        "watch" => reader::watch(params).await?,
        // Where the board plugins put the cards of { version, repos } (PlaceAsk): a PlaceAnswer.
        "place" => place::place(params).await?,
        "createPlugin" => create_plugin(params).await?,
        // The conversation last used for each board plugin: { plugin: sessionId }.
        "chats" => chats::all().into(),
        "rememberChat" => chats::remember(params)?.into(),
        _ => return Err(PluginError::internal(format!("kanban has no method {method}"))),
    })
}
