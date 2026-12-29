// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The files a pull request changes, each added, modified, removed or renamed, with the lines it adds and takes away.

use gasho_plugin::gh::{filled, json_num, list, num, text};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::Answer;
use crate::args;
use crate::core::{ItemRead, failed};
use crate::gh::map;

const PER_PAGE: usize = 100;
/// The first 300 files: the tab says how many more there are, to be seen on GitHub.
const PAGES: u32 = 3;

/// { repo, number, fresh? } → GitHubFile[], in GitHub's order. GitHub's REST API, since `gh pr view --json files` does not
/// say how a file changed; read when the tab of files shows, not in the background.
pub async fn files(p: &Value) -> Answer {
    let item = ItemRead::of(p)?;
    let ItemRead { repo, number, .. } = item;
    let mut files = Vec::new();
    for page in 1..=PAGES {
        // Only the fields used, as each file comes with its patch.
        let args = args![
            "api",
            format!("repos/{repo}/pulls/{number}/files?per_page={PER_PAGE}&page={page}"),
            "--jq",
            "[.[] | {filename, status, previous_filename, additions, deletions}]",
        ];
        let read = item.json(args).await;
        let read = read.map_err(failed(&format!("read the files of #{number}")))?;
        let before = files.len();
        files.extend(list(&read).iter().filter_map(file));
        if files.len() - before < PER_PAGE {
            break;
        }
    }
    Ok(files.into())
}

fn file(f: &Value) -> Option<Value> {
    let path = filled(&f["filename"])?;
    let status = match text(&f["status"]) {
        Some("added" | "copied") => "added",
        Some("removed") => "removed",
        Some("renamed") => "renamed",
        _ => "modified",
    };
    let previous = filled(&f["previous_filename"]).filter(|_| status == "renamed");
    let count = |key: &str| Some(json_num(num(&f[key]).unwrap_or(0.0)));
    let hash: String = Sha256::digest(path).iter().map(|b| format!("{b:02x}")).collect();
    let file = map([
        ("path", Some(path.into())),
        ("status", Some(status.into())),
        ("previousPath", previous.map(Into::into)),
        ("additions", count("additions")),
        ("deletions", count("deletions")),
        // The id of its diff on GitHub's page.
        ("anchor", Some(format!("diff-{hash}").into())),
    ]);
    Some(file.into())
}
