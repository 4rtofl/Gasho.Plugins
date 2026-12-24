// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! JSON values the Gasho server keeps for this plugin: the same for its hub part, on every working server and in every
//! app (WIT shared). Up to 64 KB a key, 256 KB in all. When one changes, `changed` of the part's trait hears of it
//! ("shared", with its key).

use std::collections::BTreeMap;

use serde_json::Value;

#[cfg(feature = "app")]
use crate::app::AppPlugin as Plugin;
#[cfg(feature = "app")]
use crate::bindings::app::gasho::plugin::shared as wit;
#[cfg(feature = "daemon")]
use crate::bindings::daemon::gasho::plugin::shared as wit;
#[cfg(feature = "hub")]
use crate::bindings::hub::gasho::plugin::shared as wit;
#[cfg(feature = "daemon")]
use crate::daemon::DaemonPlugin as Plugin;
use crate::error::PluginError;
#[cfg(feature = "hub")]
use crate::hub::HubPlugin as Plugin;
use crate::testing::{Asked, FakeHost, current};
use crate::text::from_json;

/// The value of `key`: none when nothing was set.
pub async fn get(key: &str) -> Result<Option<Value>, PluginError> {
    let text = match current() {
        Some(f) => return Ok(f.0.borrow().shared.values.get(key).cloned()),
        None => wit::get(key.to_owned()).await?,
    };
    text.map(|t| from_json(&t))
        .transpose()
        .map_err(|e| PluginError::internal(format!("shared {key}: {e}")))
}

/// Sets the value of `key`, for all of the plugin's parts.
pub async fn set(key: &str, value: &Value) -> Result<(), PluginError> {
    match current() {
        Some(f) => {
            let out = f
                .asked(
                    |s| &mut s.shared.sets,
                    (key.to_owned(), value.clone()),
                    |(_, value)| fits(value),
                )
                .await;
            if out.is_ok() {
                f.shared_value(key, value.clone());
            }
            out
        }
        None => wit::set(key.to_owned(), value.to_string()).await,
    }
}

/// The Gasho server's limit of a key.
fn fits(value: &Value) -> Result<(), PluginError> {
    if value.to_string().len() > 64 * 1024 {
        return Err(PluginError::user("値が大きすぎます（64KB まで）。"));
    }
    Ok(())
}

/// What the fake host keeps of the shared values.
#[derive(Default)]
pub(crate) struct Fake {
    values: BTreeMap<String, Value>,
    sets: Asked<(String, Value), Result<(), PluginError>>,
}

impl FakeHost {
    /// The value [`get`] gives for `key` from now on, as when it was there before the part started.
    pub fn shared_value(&self, key: &str, value: Value) -> &Self {
        self.0.borrow_mut().shared.values.insert(key.to_owned(), value);
        self
    }

    /// Changes the value of `key` as another part of the plugin `P` does, and tells `P` of it
    /// (its `changed`). The Gasho server tells a part of its own [`set`] too: that is for the test to do.
    pub fn change_shared<P: Plugin>(&self, key: &str, value: Value) -> &Self {
        self.shared_value(key, value);
        P::changed("shared".into(), Some(key.to_owned()));
        self
    }

    /// What [`set`] gives: without it, a value of up to 64 KB is taken. One that is refused is not kept.
    pub fn on_shared_set(&self, f: impl FnMut(&(String, Value)) -> Result<(), PluginError> + 'static) -> &Self {
        self.0.borrow_mut().shared.sets.on = Some(Box::new(f));
        self
    }

    /// The values the plugin set ([`set`]), in order, with their keys.
    pub fn shared_sets(&self) -> Vec<(String, Value)> {
        self.0.borrow().shared.sets.calls.clone()
    }
}
