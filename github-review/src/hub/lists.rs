// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The lists of every working server, as its daemon part gives them (`list`): one for each search, read when a view comes
//! to it and once a minute while it is seen, and kept for all the views. "更新" reads GitHub again, without what
//! gasho-daemon keeps of it.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::hub::host::{self, LogLevel};
use gasho_plugin::reads::Reads;
use gasho_plugin::text::from_json;
use gasho_plugin::{PluginError, daemons};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::hub::listing::Listing;
use crate::hub::servers::Server;

/// How often the lists are read while they are seen.
const EVERY: Duration = Duration::from_secs(60);
pub const DEFAULT_QUERY: &str = "is:open";

/// The search words, and the id of the working server.
pub type Key = (String, String);

gasho_plugin::part_static! {
    pub static LISTS: Reads<Key, Listing> = Reads::new(read).stale_after(EVERY).every(|_, _| Some(EVERY)).shows_time();
    /// What each working server watches, read without gh once its list could not be read: the page then still names them.
    static WATCHED: RefCell<BTreeMap<String, Vec<String>>> = RefCell::default();
}

async fn read((query, machine): Key, fresh: bool) -> Result<Listing, PluginError> {
    let params = if fresh {
        json!({ "query": query, "fresh": true })
    } else {
        json!({ "query": query })
    };
    let out = ask(&machine, "list", params).await;
    if out.is_err()
        && let Ok(paths) = ask(&machine, "watched", json!({})).await
    {
        WATCHED.with(|w| w.borrow_mut().insert(machine, paths));
    }
    out
}

/// Calls a method of the daemon part on a working server.
pub async fn ask<T: DeserializeOwned>(machine: &str, method: &str, params: Value) -> Result<T, PluginError> {
    let text = daemons::call(machine, method, &params.to_string()).await?;
    from_json(&text).map_err(|e| PluginError::internal(format!("{method} of {machine}: {e}")))
}

/// What the page knows of a working server's list.
#[derive(Clone, Debug, Default)]
pub struct Source {
    pub server: Server,
    /// None until one came.
    pub listing: Option<Rc<Listing>>,
    /// The repositories it watches: those of its list, or read on their own when no list came.
    pub watched: Option<Vec<String>>,
    pub error: Option<String>,
    /// It is being read, for the first time or because the person asked for it.
    pub reading: bool,
}

/// What there is of a working server's list for the search words, now.
pub fn source(server: &Server, query: &str) -> Source {
    let latest = LISTS.with(|r| r.latest(&(query.to_owned(), server.id.clone())));
    let watched = match &latest.value {
        Some(list) => Some(list.watched.clone()),
        None => WATCHED.with(|w| w.borrow().get(&server.id).cloned()),
    };
    Source {
        server: server.clone(),
        listing: latest.value,
        watched,
        error: latest.error,
        reading: latest.reading,
    }
}

/// Why a call failed, for the person. What only the log is for is logged.
pub fn why(e: &PluginError) -> String {
    match e {
        PluginError::User(why) => why.clone(),
        PluginError::Internal(why) => {
            host::log(LogLevel::Error, why);
            "処理に失敗しました".into()
        }
    }
}

/// What a working server watches changed: its lists no longer hold.
pub fn outdated(machine: &str) {
    WATCHED.with(|w| w.borrow_mut().remove(machine));
    LISTS.with(|r| r.outdate(|(_, m)| m == machine));
}

/// Reads GitHub again for the lists of these working servers.
pub async fn read_again(query: String, machines: Vec<String>) {
    let lists = LISTS.with(Clone::clone);
    for machine in machines {
        // Why it failed is with the list.
        let _ = lists.read_again(&(query.clone(), machine)).await;
    }
}
