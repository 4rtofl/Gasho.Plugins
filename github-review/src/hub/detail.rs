// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! One pull request, as a working server reads it (`detail` of its daemon part): its body, its latest comments, the checks
//! of its head. Read when its panel comes to it and once a minute while it is seen. What shows the images that GitHub shows
//! only to people signed in is read apart (`attachments`), so that the text does not wait for them.

use std::collections::BTreeMap;
use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::gh::parts::attachment_urls;
use gasho_plugin::gh::{self, CheckState};
use gasho_plugin::reads::Reads;
use serde::Deserialize;
use serde_json::json;

use crate::hub::listing::Pr;
use crate::hub::lists::ask;

const EVERY: Duration = Duration::from_secs(60);

/// One check of the head commit.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Check {
    pub name: String,
    pub state: String,
    pub url: Option<String>,
    /// What a commit status says of itself.
    pub description: Option<String>,
    pub started_at: Option<i64>,
}

impl From<&Check> for gh::Check {
    fn from(c: &Check) -> Self {
        let state = match c.state.as_str() {
            "success" => CheckState::Success,
            "failure" => CheckState::Failure,
            "pending" => CheckState::Pending,
            "skipped" => CheckState::Skipped,
            "cancelled" => CheckState::Cancelled,
            _ => CheckState::Neutral,
        };
        Self {
            name: c.name.clone(),
            state,
            url: c.url.clone(),
            description: c.description.clone(),
            started_at: c.started_at,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Comment {
    pub author: Option<String>,
    pub body: String,
    /// ISO 8601
    pub at: Option<String>,
    pub url: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Detail {
    pub pr: Pr,
    pub body: String,
    /// The latest, the oldest first.
    pub comments: Vec<Comment>,
    /// How many older ones are left out.
    pub comments_more: u64,
    pub checks: Vec<Check>,
}

/// OWNER/REPO and the number of a pull request.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PrRef {
    pub repo: String,
    pub number: u32,
}

impl PrRef {
    pub fn is(&self, pr: &Pr) -> bool {
        self.number == pr.number && self.repo.eq_ignore_ascii_case(&pr.repo)
    }
}

/// The id of the working server that reads it, and which.
pub type Key = (String, PrRef);

/// The id of the working server that reads them, and the addresses of images pasted on GitHub.
pub type ImagesKey = (String, Vec<String>);
/// What shows in place of images, by their address: the app asks the working server for them. Those anyone can read, and
/// those that could not be read, are left out.
pub type Images = BTreeMap<String, String>;

gasho_plugin::part_static! {
    pub static DETAILS: Reads<Key, Detail> = Reads::new(read).stale_after(EVERY).every(|_, _| Some(EVERY)).shows_time();
    /// Read again now and then: gasho-daemon does not keep them for ever.
    pub static IMAGES: Reads<ImagesKey, Images> = Reads::new(read_images).stale_after(EVERY).every(|_, _| Some(10 * EVERY));
}

async fn read((machine, PrRef { repo, number }): Key, fresh: bool) -> Result<Detail, PluginError> {
    let mut params = json!({ "repo": repo, "number": number });
    if fresh {
        params["fresh"] = json!(true);
    }
    ask(&machine, "detail", params).await
}

async fn read_images((machine, urls): ImagesKey, _fresh: bool) -> Result<Images, PluginError> {
    ask(&machine, "attachments", json!({ "urls": urls })).await
}

impl Detail {
    /// The addresses of the images pasted on GitHub in its body and its comments, each once.
    pub fn images(&self) -> Vec<String> {
        let comments = self.comments.iter().map(|c| c.body.as_str());
        let texts: Vec<&str> = [self.body.as_str()].into_iter().chain(comments).collect();
        attachment_urls(&texts.join("\n\n"))
    }
}

/// Reads a pull request from GitHub again on every working server a panel read it on.
pub async fn read_again(machines: &[String], pr: &PrRef) {
    for machine in machines {
        let key = (machine.clone(), pr.clone());
        let is_shown = DETAILS.with(|d| d.latest(&key).value.is_some());
        if is_shown {
            let again = DETAILS.with(Clone::clone);
            // Why it failed is with what there is of it.
            let _ = again.read_again(&key).await;
        }
    }
}
