// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// How git's answers are read (git.rs), against what the TypeScript of github-review, kanban and github-implement
// answered for the same input (fixtures/github.json, as gh.rs says), and how git is run, on the fake host.

mod common;

use common::{fixture, optional};
use gasho_plugin::git::{self, ReviewFolder};
use serde_json::{Value, json};

fn text(v: &Value) -> &str {
    v.as_str().unwrap()
}

#[test]
fn a_path_of_git_is_resolved_as_node_does() {
    for (dir, path, want) in [
        ("/w/app", ".git", "/w/app/.git"),
        ("/w/app", "../app/.git/", "/w/app/.git"),
        ("/w/app/", "/r//.git/./modules/x/..", "/r/.git/modules"),
        ("/w", "../../..", "/"),
        ("/w", "", "/w"),
    ] {
        assert_eq!(git::resolve(dir, path), want, "{dir} {path}");
    }
}

// ---- 6. the worktrees and the remote ----

#[test]
fn worktrees_are_read_as_the_plugins_do() {
    for (input, want) in fixture("worktrees") {
        let all = git::parse_worktrees(text(&input));
        let some = |b: bool| b.then_some(true);
        let entry = |w: &git::Worktree, detached: bool| {
            optional(json!({
                "path": w.path, "head": w.head, "branch": w.branch, "bare": some(w.bare), "prunable": some(w.prunable),
                "detached": some(w.detached && detached),
            }))
        };
        let review: Vec<Value> = all.iter().map(|w| entry(w, false)).collect();
        let kanban = optional(json!({
            "primary": all.first().map(|w| entry(w, true)),
            "worktrees": all.iter().skip(1).filter(|w| !w.prunable).map(|w| entry(w, true)).collect::<Vec<_>>(),
        }));
        assert_eq!(json!(review), want["review"], "{input}");
        assert_eq!(kanban, want["kanban"], "{input}");
        // github-implement keeps those with a whole commit id, by their folder without a "/" at its end.
        let implement: Vec<Value> = all
            .iter()
            .filter_map(|w| {
                let head = w.head.as_deref().filter(|h| git::is_commit_id(h))?;
                let folder = if w.path.len() > 1 {
                    w.path.trim_end_matches('/')
                } else {
                    &w.path
                };
                Some(json!([folder, optional(json!({ "head": head, "branch": w.branch }))]))
            })
            .collect();
        assert_eq!(json!(implement), want["implement"], "{input}");
    }
}

#[test]
fn a_worktree_is_detached_bare_locked_or_prunable() {
    let all = git::parse_worktrees(
        "worktree /r.git\nbare\n\nworktree /r/a\nHEAD 1\ndetached\nlocked\n\nworktree /r/b\nHEAD 2\nbranch refs/heads/b\nlocked on a usb disk\nprunable gitdir file points to non-existent location\n",
    );
    let flags: Vec<_> = all.iter().map(|w| (w.bare, w.detached, w.locked, w.prunable)).collect();
    assert_eq!(
        flags,
        [
            (true, false, false, false),
            (false, true, true, false),
            (false, false, true, true)
        ]
    );
    assert_eq!(all[2].branch.as_deref(), Some("b"));
}

#[test]
fn the_repository_of_a_github_url_is_read_as_the_plugins_do() {
    for (input, want) in fixture("githubUrl") {
        assert_eq!(json!(git::parse_github_url(text(&input))), want, "{input}");
    }
}

// ---- 7. review worktrees ----

#[test]
fn review_worktrees_are_named_as_github_review_names_them() {
    for (input, want) in fixture("reviewPaths") {
        let (primary, repo, n) = (text(&input[0]), text(&input[1]), input[2].as_u64().unwrap() as u32);
        let got = json!({ "name": git::review_name(repo, n), "paths": git::review_paths(primary, repo, n) });
        assert_eq!(got, want, "{input}");
    }
    assert_eq!(git::repo_name("o/a b/../c"), "c");
    assert_eq!(git::repo_name("o/.github"), "github");
}

#[test]
fn review_worktrees_are_found_as_github_review_and_kanban_find_them() {
    for (input, want) in fixture("reviewNumber") {
        let (repo, path) = (text(&input[0]), text(&input[1]));
        let got = json!({
            "review": git::review_number("/r/main", repo, path),
            "kanban": git::review_number_any_case("/r/main", repo, path),
        });
        assert_eq!(got, want, "{input}");
    }
}

#[test]
fn a_review_worktrees_name_gives_its_repository_and_number() {
    let read =
        |name: &str| git::review_folder(name).map(|ReviewFolder { repo, number }| (repo.map(str::to_owned), number));
    assert_eq!(read("review-my.repo_x-2-3"), Some((Some("my.repo_x-2".into()), 3)));
    assert_eq!(read("review-5"), Some((None, 5)));
    for not in [
        "review-r-x",
        "review-",
        "review--5",
        "xreview-r-5",
        "review-r-1234567890",
        "review-r-5 ",
    ] {
        assert_eq!(read(not), None, "{not}");
    }
}

// ---- running git ----

#[cfg(feature = "daemon")]
mod run {
    use super::*;
    use gasho_plugin::ExecError;
    use gasho_plugin::daemon::process::Output;
    use gasho_plugin::testing::{FakeHost, block_on};

    #[test]
    fn git_runs_in_the_folder_with_english_output_and_no_optional_locks_for_a_read() {
        let host = FakeHost::new();
        host.on_run(|_| {
            Ok(Output {
                stdout: "out".into(),
                stderr: String::new(),
            })
        });
        let args = ["worktree", "list", "--porcelain"];
        assert_eq!(block_on(git::run("/r", args, git::Options::default())).unwrap(), "out");
        let write = git::Options {
            write: true,
            timeout_ms: 60_000,
            ..git::Options::default()
        };
        block_on(git::run("/r", ["fetch"], write)).unwrap();
        let runs = host.runs();
        assert_eq!(
            (runs[0].command.as_str(), runs[0].args.join(" ")),
            ("git", "-C /r worktree list --porcelain".into())
        );
        let env = |i: usize| {
            runs[i]
                .options
                .env
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(
            (env(0), env(1)),
            ("LC_ALL=C GIT_OPTIONAL_LOCKS=0".into(), "LC_ALL=C".into())
        );
        let limits = |i: usize| (runs[i].options.timeout_ms, runs[i].options.max_output);
        assert_eq!(limits(0), (Some(15_000), Some(8 * 1024 * 1024)));
        assert_eq!(limits(1), (Some(60_000), Some(8 * 1024 * 1024)));
    }

    /// What git::run gives when gasho-daemon says `e` (the messages of its wasm_plugins/imports.rs).
    fn failed(e: ExecError) -> ExecError {
        let host = FakeHost::new();
        host.on_run(move |_| Err(e.clone()));
        block_on(git::run("/r", ["status"], git::Options::default())).unwrap_err()
    }

    #[test]
    fn a_failure_is_in_the_words_exec_of_plugin_api_1_had() {
        let exited = failed(ExecError {
            message: "git が失敗しました（exit status: 128）。".into(),
            ..ExecError::exited(128, "", "hint: x\nfatal: not a git repository\n")
        });
        assert_eq!(
            exited.message,
            "Command failed: git -C /r status (exit code 128)\nhint: x\nfatal: not a git repository\n"
        );
        assert_eq!(git::words(&exited), "fatal: not a git repository");
        assert!(git::error_text(&exited).starts_with("hint: x\n"));
        // Nothing but how it ended: the message is not taken for git's words.
        let silent = failed(ExecError {
            message: "git が失敗しました（exit status: 1）。".into(),
            ..ExecError::exited(1, "", "")
        });
        assert_eq!(
            (silent.exit_code, git::words(&silent).as_str()),
            (Some(1), "原因が分かりません")
        );

        let slow = failed(ExecError {
            message: "git が 15000 ms のうちに終わりませんでした。".into(),
            ..ExecError::killed("git")
        });
        assert_eq!(
            slow.message,
            "Command failed: git -C /r status (stopped (took too long or was aborted))\n"
        );
        assert_eq!(git::words(&slow), "git が時間内に終わりませんでした。");
        let large = failed(ExecError {
            message: "git の出力が 8388608 バイトを超えました。".into(),
            ..ExecError::killed("git")
        });
        assert_eq!(large.message, "Command failed: git -C /r status (output too large)\n");
        // Ended by a signal of another's: 1.x did not say that it was stopped.
        let signal = failed(ExecError {
            message: "git が失敗しました（signal: 9 (SIGKILL)）。".into(),
            ..ExecError::killed("git")
        });
        assert_eq!(
            (signal.killed, signal.message.as_str()),
            (false, "Command failed: git -C /r status (exit code null)\n")
        );

        let gone = failed(ExecError {
            message: "git を動かせませんでした：No such file".into(),
            ..ExecError::not_found("git")
        });
        assert_eq!((gone.not_found, gone.message.as_str()), (true, "git: spawn git ENOENT"));
        // For the person: as it is.
        let refused = ExecError {
            message: "動かせません。".into(),
            for_person: true,
            ..ExecError::not_found("git")
        };
        assert_eq!(failed(refused.clone()), refused);
    }

    #[test]
    fn gits_words_are_its_first_error_cut_short() {
        let words = |stderr: &str| git::words(&ExecError::exited(1, "", stderr));
        assert_eq!(words("hint: a\nPreparing worktree\nerror: b\nfatal: c"), "error: b");
        assert_eq!(words("hint: a\n  Preparing  \n"), "Preparing");
        assert_eq!(
            words(&format!("fatal: {}😀x", "x".repeat(292))),
            format!("fatal: {}", "x".repeat(292))
        );
    }
}
