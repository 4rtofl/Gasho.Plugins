// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The real git, in a temporary folder of a test.

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

use gasho_plugin::ExecError;
use gasho_plugin::daemon::process::Output;
use gasho_plugin::testing::{FakeHost, RunCall};

/// A folder of a test alone, removed after it.
pub struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// git as on a machine without a configuration: what the person who runs the tests set changes nothing.
fn git() -> Command {
    let mut git = Command::new("git");
    git.env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1");
    for (key, value) in [
        ("user.name", "a"),
        ("user.email", "a@example.com"),
        ("init.defaultBranch", "main"),
        ("commit.gpgsign", "false"),
        ("protocol.file.allow", "always"),
    ] {
        git.args(["-c", &format!("{key}={value}")]);
    }
    git
}

/// Runs a command of the plugin's as gasho-daemon does.
fn run(call: &RunCall) -> Result<Output, ExecError> {
    assert_eq!(call.command, "git");
    let mut command = git();
    command.args(&call.args).envs(call.options.env.iter().cloned());
    let out = command.output().expect("git runs");
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
    if out.status.success() {
        return Ok(Output { stdout, stderr });
    }
    Err(ExecError::exited(out.status.code().unwrap_or(-1), stdout, stderr))
}

impl Temp {
    pub fn new(name: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("github-review-{name}-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        // git gives real paths.
        Self(dir.canonicalize().unwrap())
    }

    pub fn path(&self, inside: &str) -> String {
        self.0.join(inside).to_string_lossy().into_owned()
    }

    /// Runs git in the folder `dir`: what it wrote.
    pub fn git(&self, dir: &str, args: &[&str]) -> String {
        let out = git().arg("-C").arg(self.0.join(dir)).args(args).output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "git {args:?} in {dir}: {stderr}");
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    /// Makes a repository with one commit, whose origin says `origin`.
    pub fn repository(&self, dir: &str, origin: &str) {
        fs::create_dir_all(self.0.join(dir)).unwrap();
        self.git(dir, &["init", "-q"]);
        self.git(dir, &["remote", "add", "origin", origin]);
        self.git(dir, &["commit", "-q", "--allow-empty", "-m", "first"]);
    }

    /// The host runs the real git, and reads the files in this folder.
    pub fn serve(&self, host: &FakeHost) {
        host.on_run(run).repositories_on_disk(&self.0);
    }
}
