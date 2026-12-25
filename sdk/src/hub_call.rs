// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! This plugin's hub part, on the Gasho server (WIT hub).

use crate::bindings::daemon::gasho::plugin::hub as wit;
use crate::error::PluginError;
use crate::testing::{Asked, FakeHost, current};

/// Calls a method of the hub part, with the caller "daemon" and this working server: params and result are JSON. A user
/// error when the plugin has no hub part, or the Gasho server is not connected.
pub async fn call(method: &str, params: &str) -> Result<String, PluginError> {
    match current() {
        Some(f) => {
            let call = HubCall {
                method: method.to_owned(),
                params: params.to_owned(),
            };
            f.asked(
                |s| &mut s.hub,
                call,
                |_| {
                    Err(PluginError::user(
                        "このプラグインには、Gasho サーバーで動く部分（hub part）がありません。",
                    ))
                },
            )
            .await
        }
        None => wit::call(method.to_owned(), params.to_owned()).await,
    }
}

/// A call of a method of the hub part ([`call`]), as the fake host keeps it ([`FakeHost::hub_calls`]).
#[derive(Clone, Debug, PartialEq)]
pub struct HubCall {
    pub method: String,
    /// JSON.
    pub params: String,
}

/// What the fake host keeps of the hub part.
pub(crate) type Fake = Asked<HubCall, Result<String, PluginError>>;

impl FakeHost {
    /// What a call of the hub part gives ([`call`]): without it, a call fails as for a plugin that has none.
    pub fn on_hub_call(&self, f: impl FnMut(&HubCall) -> Result<String, PluginError> + 'static) -> &Self {
        self.0.borrow_mut().hub.on = Some(Box::new(f));
        self
    }

    /// The calls of the hub part the plugin made, in order.
    pub fn hub_calls(&self) -> Vec<HubCall> {
        self.0.borrow().hub.calls.clone()
    }
}
