// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What came since an item's screen was last open, for the number on its worktree tab.

use gasho_plugin::PluginError;
use gasho_plugin::futures::future::join_all;
use gasho_plugin::gh::{number_or_text_arg, repo_arg, text};
use gasho_plugin::js;
use gasho_plugin::text::js_len;
use gasho_plugin::time::now;
use serde_json::{Map, Value, json};

use super::Answer;
use crate::core::{ItemRead, is_fresh, log, read_detail, refresh_seconds};
use crate::gh::Kind;
use crate::news::Marks;
use crate::seen;

fn items_arg(v: &Value) -> Result<Vec<(Kind, u32)>, PluginError> {
    let items = v.as_array().filter(|items| items.len() <= 20);
    let items = items.ok_or_else(|| PluginError::user("Issue と Pull request の指定が正しくありません。"))?;
    let of = |i: &Value| Ok((Kind::arg(&i["kind"])?, number_or_text_arg(&i["number"])?));
    items.iter().map(of).collect()
}

/// { repo, items: [{ kind, number }], fresh? } → { [number]: ItemNews }, only the items with some. The screen asks it for
/// the items the background reads (the issue the branch is named after and the branch's open pull requests), so that
/// their reads are what gasho-daemon kept of the background's, and nothing when the background reads are off
/// (refreshSeconds 0). An item it has not met before starts with nothing new: what it has then counts as seen.
pub async fn news(p: &Value) -> Answer {
    let repo = repo_arg(&p["repo"])?;
    let items = items_arg(&p["items"])?;
    if refresh_seconds() == 0.0 {
        return Ok(json!({}));
    }
    let fresh = is_fresh(p);
    let of = |(kind, number): (Kind, u32)| async move {
        let item = match read_detail(ItemRead { repo, number, fresh }, kind).await {
            Ok(item) => item,
            // The item's screen says why; its tab just has no number.
            Err(e) => {
                log(&format!("could not read the news of {repo}#{number}"), &e);
                return None;
            }
        };
        let key = seen::key(repo, number);
        match seen::get(&key) {
            Some(marks) => Some((number.to_string(), marks.news(&item)?)),
            None => {
                seen::mark(&key, &Marks::of(&item), now());
                None
            }
        }
    };
    let news: Map<String, Value> = join_all(items.into_iter().map(of))
        .await
        .into_iter()
        .flatten()
        .collect();
    Ok(news.into())
}

fn marks_arg(v: &Value) -> Result<Marks, PluginError> {
    let of = |key: &str| match v.get(key) {
        None => Ok(None),
        Some(t) => text(t)
            .filter(|t| js_len(t) <= 40 && js::time(t).is_some())
            .map(|t| Some(t.to_owned()))
            .ok_or_else(|| PluginError::user("見た印の指定が正しくありません。")),
    };
    Ok(Marks {
        comment: of("comment")?,
        review: of("review")?,
        check: of("check")?,
    })
}

/// What an item's screen shows, every time it reads the item: { repo, number, marks: SeenMarks }. The item's worktree tab
/// then counts only what comes after. It changes only what github-implement keeps, as "items" writes down that a worktree
/// showed, and opening a tab is not an operation for Gasho's log: a read.
pub fn seen(p: &Value) -> Answer {
    let repo = repo_arg(&p["repo"])?;
    let number = number_or_text_arg(&p["number"])?;
    seen::mark(&seen::key(repo, number), &marks_arg(&p["marks"])?, now());
    Ok(json!({ "ok": true }))
}
