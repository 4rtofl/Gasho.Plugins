// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The repositories as the git of this machine tells them: a rebase that stopped, submodules, bare repositories and
//! worktrees, which 1.3 read from the files of `.git`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use gasho_plugin::ExecError;
use gasho_plugin::daemon::process::Output;
use gasho_plugin::daemon::{Call, DaemonPlugin, github};
use gasho_plugin::testing::{FakeHost, RunCall};
use gasho_plugin_kanban::Kanban;
use serde_json::{Value, json};

struct Repos(PathBuf);

impl Drop for Repos {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Repos {
    fn new(name: &str) -> Self {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir.canonicalize().unwrap())
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_str().unwrap().into()
    }

    /// Runs git in the folder `name`; whether it did it.
    fn tries(&self, name: &str, args: &[&str]) -> bool {
        let dir = self.path(name);
        fs::create_dir_all(&dir).unwrap();
        let config = [
            "user.name=t",
            "user.email=t@example.com",
            "init.defaultBranch=main",
            "protocol.file.allow=always",
            "commit.gpgsign=false",
        ];
        let mut git = Command::new("git");
        git.arg("-C").arg(dir).stdout(Stdio::null()).stderr(Stdio::null());
        git.args(config.iter().flat_map(|c| ["-c", c]));
        git.args(args).status().unwrap().success()
    }

    fn git(&self, name: &str, args: &[&str]) {
        assert!(self.tries(name, args), "git {args:?} in {name}");
    }

    /// A repository of o/<name> with one commit.
    fn repo(&self, name: &str) {
        self.git(name, &["init", "-q"]);
        fs::write(self.0.join(name).join("f"), "a\n").unwrap();
        self.git(name, &["add", "f"]);
        self.git(name, &["commit", "-qm", "a"]);
        self.git(
            name,
            &["remote", "add", "origin", &format!("git@github.com:o/{name}.git")],
        );
    }

    /// A working server whose folders are `folders`, with the git of this machine.
    fn server(&self, folders: &[&str]) -> FakeHost {
        let host = FakeHost::new();
        let folders: Vec<String> = folders.iter().map(|f| self.path(f)).collect();
        host.folders(&folders.iter().map(String::as_str).collect::<Vec<_>>());
        host.on_run(real);
        host.on_github(|asked| {
            let text = asked.args.join(" ");
            let answer = if text.contains("pr7: ") {
                json!({ "data": { "repository": { "pr7": { "number": 7, "title": "Theirs", "url": "https://github.com/o/sub/pull/7", "state": "OPEN" } } } })
            } else if text.starts_with("api") {
                json!({})
            } else if text.contains("--state open") {
                json!([{ "number": 6, "title": "Mine", "url": "https://github.com/o/r/pull/6", "headRefName": "feat/5-x" }])
            } else {
                json!([])
            };
            Ok(github::Output {
                stdout: answer.to_string(),
                stderr: String::new(),
            })
        });
        Kanban::init().unwrap();
        host.run_tasks();
        host
    }
}

fn real(ran: &RunCall) -> Result<Output, ExecError> {
    let mut command = Command::new(&ran.command);
    command.args(&ran.args).envs(ran.options.env.iter().cloned());
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().unwrap();
    let given = ran.options.stdin.clone().unwrap_or_default();
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), &given).unwrap();
    let out = child.wait_with_output().unwrap();
    let (stdout, stderr) = (
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    );
    match out.status.code() {
        Some(0) => Ok(Output { stdout, stderr }),
        code => Err(ExecError::exited(code.unwrap_or(-1), stdout, stderr)),
    }
}

fn call(host: &FakeHost, method: &str, params: Value) -> Value {
    let gave = host.run_until(Kanban::call(method.into(), params.to_string(), Call::default()));
    host.run_tasks();
    serde_json::from_str(&gave.unwrap()).unwrap()
}

fn read(host: &FakeHost, path: &str) -> Value {
    call(host, "watch", json!({ "paths": [path] }));
    let board = call(host, "board", Value::Null);
    assert_eq!(board["errors"], json!([]));
    board["repos"][0].clone()
}

#[test]
fn the_repositories_that_can_be_watched_are_one_per_primary_checkout() {
    let repos = Repos::new("options");
    ["main", "local", "short"].iter().for_each(|r| repos.repo(r));
    repos.git("main", &["worktree", "add", "-q", "--detach", &repos.path("wt")]);
    repos.git("local", &["remote", "remove", "origin"]);
    // With github.com under another name for ssh.
    repos.git("short", &["config", "url.work:.insteadOf", "git@github.com:"]);
    repos.git(".", &["clone", "-q", "--bare", &repos.path("main"), "bare.git"]);
    repos.git(
        "bare.git",
        &["worktree", "add", "-q", "--detach", &repos.path("bare-wt")],
    );
    fs::create_dir_all(repos.0.join("main/sub")).unwrap();
    // Not of the repository that holds the target folder.
    fs::create_dir_all(repos.0.join("plain/.git")).unwrap();
    let host = repos.server(&["wt", "main", "main/sub", "local", "short", "bare-wt", "plain", "gone"]);
    let options = call(&host, "options", Value::Null);
    let inside = |o: &&Value| o["path"].as_str().unwrap().starts_with(repos.0.to_str().unwrap());
    assert_eq!(
        options.as_array().unwrap().iter().filter(inside).collect::<Vec<_>>(),
        [
            &json!({ "path": repos.path("main"), "github": "o/main" }),
            &json!({ "path": repos.path("short"), "github": "o/short" }),
            &json!({ "path": repos.path("local") }),
        ]
    );
}

#[test]
fn a_worktree_whose_rebase_stopped_keeps_its_branch_and_a_detached_one_has_none() {
    for (n, how) in ["--merge", "--apply"].iter().enumerate() {
        let repos = Repos::new(&format!("rebase-{n}"));
        repos.repo("r");
        // The person's config may put the branches in columns.
        repos.git("r", &["config", "column.ui", "always"]);
        repos.git("r", &["worktree", "add", "-q", "-b", "feat/5-x", &repos.path("wt")]);
        repos.git("r", &["worktree", "add", "-q", "--detach", &repos.path("review-7")]);
        for (dir, text) in [("r", "b\n"), ("wt", "c\n")] {
            fs::write(repos.0.join(dir).join("f"), text).unwrap();
            repos.git(dir, &["commit", "-qam", text]);
        }
        // It stops at the conflict, with HEAD detached.
        assert!(!repos.tries("wt", &["rebase", how, "main"]));
        let host = repos.server(&["r"]);
        let mut read = read(&host, &repos.path("r"));
        for tree in read["worktrees"].as_array_mut().unwrap() {
            assert_eq!(
                tree.as_object_mut()
                    .unwrap()
                    .remove("head")
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .len(),
                40
            );
        }
        let mut trees = read["worktrees"].as_array().unwrap().clone();
        trees.sort_by_key(|t| t["path"].to_string());
        assert_eq!(
            trees,
            [
                json!({ "path": repos.path("review-7"), "detached": true }),
                json!({ "path": repos.path("wt"), "branch": "feat/5-x", "detached": true, "rebasing": true }),
            ],
            "{how}"
        );
    }
}

#[test]
fn a_submodule_comes_by_the_folder_it_is_checked_out_in_with_the_review_worktrees_beside_it() {
    let repos = Repos::new("submodule");
    ["sub", "main"].iter().for_each(|r| repos.repo(r));
    repos.git("main", &["submodule", "--quiet", "add", &repos.path("sub"), "libs/sub"]);
    repos.git("main", &["commit", "-qm", "add"]);
    let sub = "main/libs/sub";
    repos.git(sub, &["remote", "set-url", "origin", "https://github.com/o/sub.git"]);
    for tree in ["linked", "main/libs/review-sub-7"] {
        repos.git(sub, &["worktree", "add", "-q", "--detach", &repos.path(tree)]);
    }
    // In a worktree of its superproject, a submodule has another git folder.
    repos.git("main", &["worktree", "add", "-q", "--detach", &repos.path("other")]);
    repos.git("other", &["submodule", "--quiet", "update", "--init"]);
    for (folder, path) in [(sub, sub), ("linked", sub), ("other/libs/sub", "other/libs/sub")] {
        let host = repos.server(&[folder]);
        let options = call(&host, "options", Value::Null);
        assert_eq!(options[0]["path"], json!(repos.path(path)), "{folder}");
        assert_eq!(options.as_array().unwrap().len(), 1);
    }
    let host = repos.server(&["linked"]);
    host.advance(std::time::Duration::from_secs(600));
    let read = read(&host, &repos.path(sub));
    assert_eq!(read["primary"]["path"], json!(repos.path(sub)));
    let review = &read["reviews"][0];
    assert_eq!(
        (&review["path"], &review["number"]),
        (&json!(repos.path("main/libs/review-sub-7")), &json!(7))
    );
}

#[test]
fn a_new_board_plugin_is_a_copy_of_the_sample_as_the_folder_has_it() {
    let repos = Repos::new("create");
    let host = repos.server(&[]);
    let folder = PathBuf::from(host.data_dir()).join("plugins");
    fs::write(folder.join("example/mine.ts"), "export const mine = 1;\n").unwrap();
    fs::create_dir_all(folder.join("example/node_modules/x")).unwrap();
    fs::create_dir_all(folder.join("example/lib/deep")).unwrap();
    fs::write(folder.join("example/lib/deep/a.ts"), "export const a = 1;\n").unwrap();
    let set = call(&host, "createPlugin", json!({ "name": "flow", "sample": true }));
    assert_eq!(set["names"], json!(["example", "flow"]));
    assert_eq!(
        fs::read_to_string(folder.join("flow/lib/deep/a.ts")).unwrap(),
        "export const a = 1;\n"
    );
    assert!(folder.join("flow/mine.ts").exists() && folder.join("flow/index.ts").exists());
    assert!(!folder.join("flow/node_modules").exists());
    // Without the sample there, the one the kanban brings.
    fs::remove_dir_all(folder.join("example")).unwrap();
    let set = call(&host, "createPlugin", json!({ "name": "again", "sample": true }));
    assert_eq!(set["names"], json!(["again", "flow"]));
}
