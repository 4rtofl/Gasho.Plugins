// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The models Codex offers on this working server, as `codex app-server` lists them: the screen has them before a
//! session of Codex was ever opened in Gasho.

use std::path::Path;
use std::time::Duration;

use gasho_plugin::daemon::process::{self, Child, SpawnOptions};
use gasho_plugin::js::trim;
use gasho_plugin::tasks::Stop;
use gasho_plugin::text::from_json;
use gasho_plugin::time::with_timeout;
use serde_json::{Value, json};

use super::work;
use crate::cli::env;
use crate::types::ModelInfo;

const TIMEOUT: Duration = Duration::from_secs(8);
const MODEL_PAGES_MAX: u32 = 5;

fn non_empty(v: &Value) -> Option<String> {
    v.as_str().map(trim).filter(|s| !s.is_empty()).map(str::to_owned)
}

/// One page of `model/list`, and where the next one starts.
pub fn parse_page(page: &Value) -> (Vec<ModelInfo>, Option<String>) {
    let Some(data) = page["data"].as_array() else {
        return (Vec::new(), None);
    };
    let models = data.iter().filter(|m| m["hidden"] != true).filter_map(|m| {
        let id = non_empty(&m["model"]).or_else(|| non_empty(&m["id"]))?;
        let mut efforts: Vec<String> = Vec::new();
        for effort in m["supportedReasoningEfforts"].as_array().into_iter().flatten() {
            efforts.extend(non_empty(&effort["reasoningEffort"]).filter(|e| !efforts.contains(e)));
        }
        Some(ModelInfo {
            name: non_empty(&m["displayName"]).unwrap_or_else(|| id.clone()),
            id,
            efforts,
            default_effort: non_empty(&m["defaultReasoningEffort"]),
        })
    });
    (models.collect(), non_empty(&page["nextCursor"]))
}

/// Asks a `codex app-server` of its own. None on a failure.
pub async fn read(cwd: &Path) -> Vec<ModelInfo> {
    read_until(cwd, &Stop::new()).await
}

/// Asks a `codex app-server` of its own, ending it when `stop` is told to.
pub async fn read_until(cwd: &Path, stop: &Stop) -> Vec<ModelInfo> {
    if stop.is_stopped() {
        return Vec::new();
    }
    let options = SpawnOptions {
        cwd: Some(cwd.to_string_lossy().into_owned()),
        env: env(),
    };
    let Ok(mut child) = process::spawn("codex", ["app-server"], options) else {
        return Vec::new();
    };
    let models = match stop.unless_stopped(with_timeout(TIMEOUT, list(&mut child))).await {
        Some(Ok(models)) => models,
        _ => Vec::new(),
    };
    work::end(child);
    models
}

/// The pages it gives, up to where it ends.
async fn list(child: &mut Child) -> Vec<ModelInfo> {
    let mut models: Vec<ModelInfo> = Vec::new();
    let mut pages = 0;
    let mut waiting_for = 1;
    let hello = json!({ "clientInfo": { "name": "gasho-conversession", "version": "1.0.0" }, "capabilities": {} });
    request(child, waiting_for, "initialize", hello).await;
    while let Ok(Some(line)) = child.next_line().await {
        let Ok(answer) = from_json::<Value>(trim(&line)) else {
            continue;
        };
        if answer["id"] != waiting_for {
            continue;
        }
        if !matches!(answer["error"], Value::Null) {
            break;
        }
        let mut cursor = None;
        if pages > 0 {
            let (page, next) = parse_page(&answer["result"]);
            for model in page {
                if !models.iter().any(|m| m.id == model.id) {
                    models.push(model);
                }
            }
            if next.is_none() || pages >= MODEL_PAGES_MAX {
                break;
            }
            cursor = next;
        }
        pages += 1;
        waiting_for += 1;
        request(child, waiting_for, "model/list", json!({ "cursor": cursor })).await;
    }
    models
}

async fn request(child: &mut Child, id: u32, method: &str, params: Value) {
    let request = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
    // One that has ended does not read it: the next line says so.
    let _ = child.write(format!("{request}\n")).await;
}
