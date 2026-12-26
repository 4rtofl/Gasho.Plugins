// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The daemon part answers as the one in TypeScript did (1.12.4): the samples of test/samples/
//! (docs/development.md, "daemon の部分を Rust に移す").

use gasho_plugin::samples::Samples;
use gasho_plugin_github_implement::GitHubImplement;

#[test]
fn it_answers_as_the_typescript_did() {
    Samples::read(concat!(env!("CARGO_MANIFEST_DIR"), "/test/samples")).check::<GitHubImplement>();
}
