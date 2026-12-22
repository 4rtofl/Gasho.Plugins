// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A call of one of the plugin's methods (WIT methods.call), in the daemon part and in the hub part.

use crate::bindings::types;
use crate::view::Session;

/// A call of one of the plugin's methods (WIT types.call-context), as it stood when the call was made.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    /// The method's kind in gasho-plugin.json: "read" or "write".
    pub kind: String,
    /// Who called: "app", "hub", "daemon" or "automation".
    pub caller: String,
    /// The working server whose daemon part made the call: for calls into the hub part.
    pub machine: Option<String>,
    /// The session the call is about, when it names one.
    pub session: Option<Session>,
}

impl Default for Call {
    fn default() -> Self {
        Self {
            kind: "read".into(),
            caller: "app".into(),
            machine: None,
            session: None,
        }
    }
}

impl From<&types::CallContext> for Call {
    fn from(c: &types::CallContext) -> Self {
        Self {
            kind: c.kind(),
            caller: c.caller(),
            machine: c.machine(),
            session: c.session().as_ref().map(Session::from),
        }
    }
}
