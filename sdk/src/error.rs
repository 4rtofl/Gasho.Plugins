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

    /// The failure of process.run as exec of plugin API 1 told it, for the plugins whose words for a failure come from
    /// its message: "Command failed: git -C /r status (exit code 128)", then what it wrote to stderr. gasho-daemon says
    /// how the command ended in words of its own (Gasho.Daemon's wasm_plugins/imports.rs), which are for no person. One
    /// that is for the person, and one that is not of the command's end, stay as they are. gh's failures have these words
    /// already.
    pub fn of_command(mut self, command: &str, args: &[String]) -> Self {
        if self.for_person {
            return self;
        }
        if self.not_found {
            self.message = format!("{command}: spawn {command} ENOENT");
            return self;
        }
        // Ended by a signal that gasho-daemon did not send: 1.x had it as no stop.
        if self.killed && self.message.starts_with(&format!("{command} が失敗しました（")) {
            self.killed = false;
        } else if !self.killed && self.exit_code.is_none() {
            return self;
        }
        let why = if self.killed && self.message.ends_with("バイトを超えました。") {
            "output too large".to_owned()
        } else if self.killed {
            "stopped (took too long or was aborted)".to_owned()
        } else {
            format!("exit code {}", self.exit_code.map_or("null".into(), |c| c.to_string()))
        };
        self.message = format!("Command failed: {command} {} ({why})\n{}", args.join(" "), self.stderr);
        self
    }
}
