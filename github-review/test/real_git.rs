// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The real git, in a temporary folder of a test.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};

use gasho_plugin::ExecError;
use gasho_plugin::daemon::process::Output;
use gasho_plugin::testing::FakeHost;

/// A folder of a test alone, removed after it.
pub struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Runs git in the folder `dir` of `root`: what it wrote.
pub fn git_in(root: &Path, dir: &str, args: &[&str]) -> String {
    let all = ["-C", &root.join(dir).to_string_lossy()]
        .iter()
        .chain(args)
        .map(|a| (*a).into())
        .collect::<Vec<_>>();
    let ran = run(root, &all, &[]);
    let out = ran.unwrap_or_else(|e| panic!("git {args:?} in {dir}: {}", e.stderr));
    out.stdout.trim().into()
}

/// What git is told by its environment, in place of the settings of the person who runs the tests. GitHub is the bare
/// repositories in the folder github.com of the test. Each commit is of the same person and time: its id is the same each
/// time (worktrees/ was recorded with the same).
fn environment(root: &Path) -> Vec<(String, String)> {
    let github = format!("url.file://{}/github.com/.insteadOf", root.display());
    let config = [
        ("user.name", "t"),
        ("user.email", "t@example.com"),
        ("init.defaultBranch", "main"),
        ("commit.gpgsign", "false"),
        ("protocol.file.allow", "always"),
        (&github, "https://github.com/"),
    ];
    let mut env = vec![("GIT_CONFIG_COUNT".to_owned(), config.len().to_string())];
    for (i, (key, value)) in config.into_iter().enumerate() {
        env.push((format!("GIT_CONFIG_KEY_{i}"), key.into()));
        env.push((format!("GIT_CONFIG_VALUE_{i}"), value.into()));
    }
    let fixed = [
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_AUTHOR_DATE", "2026-11-17T10:00:00Z"),
        ("GIT_COMMITTER_DATE", "2026-11-17T10:00:00Z"),
        ("GIT_TERMINAL_PROMPT", "0"),
        ("LC_ALL", "C"),
    ];
    env.extend(fixed.map(|(k, v)| (k.to_owned(), v.to_owned())));
    env
}

/// Runs a git of the plugin's as gasho-daemon does.
fn run(root: &Path, args: &[String], env: &[(String, String)]) -> Result<Output, ExecError> {
    let mut git = Command::new("git");
    let env = environment(root).into_iter().chain(env.iter().cloned());
    let out = git.args(args).envs(env).output().expect("git runs");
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

    pub fn root(&self) -> &Path {
        &self.0
    }

    pub fn git(&self, dir: &str, args: &[&str]) -> String {
        git_in(&self.0, dir, args)
    }

    /// Makes a repository with one commit, whose origin says `origin`.
    pub fn repository(&self, dir: &str, origin: &str) {
        fs::create_dir_all(self.0.join(dir)).unwrap();
        self.git(dir, &["init", "-q"]);
        self.git(dir, &["remote", "add", "origin", origin]);
        self.git(dir, &["commit", "-q", "--allow-empty", "-m", "first"]);
    }

    /// The host runs the real git, and reads the files in this folder. `ran` is told of each git that ended: its
    /// arguments, its environment and its timeout.
    pub fn serve(&self, host: &FakeHost, ran: impl Fn(&[String], &[(String, String)], Option<u32>) + 'static) {
        let ran = Rc::new(ran);
        let (root, tell) = (self.0.clone(), ran.clone());
        host.on_run(move |call| {
            assert_eq!(call.command, "git");
            let out = run(&root, &call.args, &call.options.env);
            tell(&call.args, &call.options.env, call.options.timeout_ms);
            out
        });
        let root = self.0.clone();
        host.on_spawn(move |call, child| {
            assert_eq!(call.command, "git");
            let out = run(&root, &call.args, &call.options.env);
            ran(&call.args, &call.options.env, None);
            Ok(Box::pin(async move {
                let (code, stdout, stderr) = match out {
                    Ok(out) => (0, out.stdout, out.stderr),
                    Err(e) => (e.exit_code.unwrap_or(-1), e.stdout, e.stderr),
                };
                child.print(stdout).await;
                child.eprint(stderr).await;
                code
            }))
        });
        host.repositories_on_disk(&self.0);
    }
}
