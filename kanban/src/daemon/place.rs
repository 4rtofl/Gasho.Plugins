// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Runs the board plugins' `state` and `headings`, for the cards of the repositories that chose one, as cards.rs makes
//! them from what was read and the sessions of the moment: where each goes.

#[cfg(not(target_family = "wasm"))]
use gasho_plugin::PluginError;
use serde_json::{Value, json};

use crate::daemon::folder::{self, Loaded};
use crate::daemon::{dates, engine, reader};

/// Whether `v` is what the screen sent (before.rs): { version, repos: [{ path, plugin, cards }] }.
#[cfg(not(target_family = "wasm"))]
fn is_ask(v: &Value) -> bool {
    let card = |c: &Value| c["id"].is_string() && c["sessions"].is_array();
    let repo = |r: &Value| {
        r["path"].is_string()
            && r["plugin"].is_string()
            && r["cards"].as_array().is_some_and(|all| all.iter().all(card))
    };
    v["version"].is_string() && v["repos"].as_array().is_some_and(|all| all.iter().all(repo))
}

/// Where a card goes when its board plugin `name` could not tell, with why.
pub fn unplaced(id: &Value, name: &str, error: &str) -> Value {
    json!({ "id": id, "column": "mine", "reason": { "text": format!("列を決められませんでした（{name}）"), "error": error } })
}

/// The cards of one repository, and its headings.
pub async fn one(repo: &Value, name: &str, plugin: Option<&Loaded>, read: reader::Placing) -> Value {
    let cards = repo["cards"].as_array().map(Vec::as_slice).unwrap_or_default();
    let all = |error: &str| -> Vec<Value> { cards.iter().map(|c| unplaced(&c["id"], name, error)).collect() };
    let usable = match plugin {
        None => Err(format!("置き場に {name}/index.ts がありません。")),
        Some(Err(error)) => Err(error.clone()),
        Some(Ok(usable)) => Ok(usable),
    };
    let usable = match usable {
        Ok(usable) => usable,
        Err(error) => return json!({ "path": repo["path"], "cards": all(&error) }),
    };
    let fetched = read.fetched.map(|v| v.to_string());
    let placed = engine::place(&usable.code, read.material, fetched, repo["cards"].to_string()).await;
    let cards = match placed.cards {
        Err(error) => all(&error),
        Ok(Value::Array(given)) => {
            let told = |card: Value| match card["error"].as_str() {
                Some(error) => unplaced(&card["id"], name, error),
                None => card,
            };
            given.into_iter().map(told).collect()
        }
        Ok(_) => Vec::new(),
    };
    let mut answer = json!({ "path": repo["path"], "cards": cards });
    if let (Some(Value::Object(shown)), Some(answer)) = (placed.headings, answer.as_object_mut()) {
        answer.extend(shown);
    }
    answer
}

/// Where the board plugins put the cards of `params`, with the marks and instructions, and the headings (PlaceAnswer).
#[cfg(not(target_family = "wasm"))]
pub async fn place(params: &Value) -> Result<Value, PluginError> {
    if !is_ask(params) {
        return Err(PluginError::user("列を決めるカードの指定が正しくありません。"));
    }
    dates::refresh().await;
    let plugins = folder::at(params["version"].as_str().unwrap_or_default());
    let mut repos = Vec::new();
    for repo in params["repos"].as_array().into_iter().flatten() {
        let name = repo["plugin"].as_str().unwrap_or_default();
        let plugin = plugins.get(name);
        let hash = plugin
            .and_then(|p| p.as_ref().ok())
            .filter(|p| p.fetch)
            .map(|p| p.code.hash.as_str());
        if let Some(read) = reader::placing(repo["path"].as_str().unwrap_or_default(), name, hash) {
            repos.push(one(repo, name, plugin, read).await);
        }
    }
    Ok(json!({ "repos": repos }))
}
