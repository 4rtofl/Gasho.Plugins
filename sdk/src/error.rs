// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Why something failed (WIT types.plugin-error and types.exec-error). wit-bindgen gives them Display and Error.

pub use crate::bindings::types::{ExecError, PluginError};

impl PluginError {
    /// For the person: shown as it is.
    pub fn user(message: impl Into<String>) -> Self {
        Self::User(message.into())
    }

    /// Logged with the plugin's id; the person sees "処理に失敗しました".
    pub fn internal(message: impl Into<String>) -> Self {
        Self::Internal(message.into())
    }

    /// Its message, whoever it is for.
    pub fn message(&self) -> &str {
        match self {
            Self::User(m) | Self::Internal(m) => m,
        }
    }
}

impl ExecError {
    /// An error of a command that ran and exited with `exit_code`, with what it wrote.
    pub fn exited(exit_code: i32, stdout: impl Into<String>, stderr: impl Into<String>) -> Self {
        Self {
            message: format!("exited with {exit_code}"),
            exit_code: Some(exit_code),
            not_found: false,
            killed: false,
            stdout: stdout.into(),
            stderr: stderr.into(),
            for_person: false,
        }
    }

    /// The command is not there, or not one of gasho-plugin.json `commands`.
    pub fn not_found(command: &str) -> Self {
        Self {
            message: format!("{command}: not found"),
            exit_code: None,
            not_found: true,
            killed: false,
            stdout: String::new(),
            stderr: String::new(),
            for_person: false,
        }
    }

    /// Stopped for taking too long, or for writing more than it may.
    pub fn killed(command: &str) -> Self {
        Self {
            message: format!("{command}: killed"),
            exit_code: None,
            not_found: false,
            killed: true,
            stdout: String::new(),
            stderr: String::new(),
            for_person: false,
        }
    }
}
