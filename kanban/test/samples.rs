// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The daemon part answers as the one in TypeScript did (1.3.8), which ran the board plugins in Node.js: the samples of
//! test/samples/ (docs/development.md, "daemon の部分を Rust に移す"). What git tells here in place of the files of `.git`, and of the
//! working server's time zone, which a component cannot read, is allowed beside them.
//!
//! A file of plugins/ that the kanban puts in the board plugins' folder is "<plugins/its path>" in a sample, and is here
//! what it is now. The versions of the folder and the hash of `example` in the samples are of plugins/example/ as it was
//! recorded: when it changes, they change in the samples with it (this test tells both).

use std::fs;
use std::path::Path;

use gasho_plugin::ExecError;
use gasho_plugin::daemon::process::Output;
use gasho_plugin::samples::Samples;
use gasho_plugin::testing::RunCall;
use gasho_plugin_kanban::Kanban;

mod zone;

fn allowed(ran: &RunCall) -> Option<Result<Output, ExecError>> {
    if let Some(times) = zone::times_of(ran, &zone::TOKYO) {
        return Some(times);
    }
    // An origin that is not GitHub's: the config has no other for it.
    if ran.command == "git" && ran.args[2..] == ["config", "--get", "remote.origin.url"] {
        return Some(Err(ExecError::exited(1, "", "")));
    }
    // No rebase stopped in the worktrees of the samples.
    (ran.command == "git" && ran.args.get(2).is_some_and(|a| a == "branch")).then(|| {
        Ok(Output {
            stdout: "(no branch)\n".into(),
            stderr: String::new(),
        })
    })
}

/// Writes the samples to `to`, with the files of plugins/ in the place of their names.
fn with_files(to: &Path) {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let of_plugins = |dir: &str| {
        let files = fs::read_dir(here.join(dir)).unwrap().map(|f| f.unwrap());
        let files = files.filter(|f| f.path().is_file());
        files
            .map(|f| {
                let text = fs::read_to_string(f.path()).unwrap();
                (format!("<{dir}/{}>", f.file_name().to_str().unwrap()), text)
            })
            .collect::<Vec<_>>()
    };
    let files = [of_plugins("plugins"), of_plugins("plugins/example")].concat();
    for sample in fs::read_dir(here.join("test/samples")).unwrap() {
        let sample = sample.unwrap();
        let mut text = fs::read_to_string(sample.path()).unwrap();
        for (name, file) in &files {
            text = text.replace(
                &serde_json::json!(name).to_string(),
                &serde_json::json!(file).to_string(),
            );
        }
        fs::write(to.join(sample.file_name()), text).unwrap();
    }
}

#[test]
fn it_answers_as_the_typescript_did() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("samples");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    with_files(&dir);
    Samples::read(&dir).allow(allowed).check::<Kanban>();
}
