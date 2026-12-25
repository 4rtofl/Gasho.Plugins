// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The methods answer as the daemon part in TypeScript did, for what asks no copy (test/samples/).

use gasho_plugin::samples::Samples;
use gasho_plugin_kaimami::Kaimami;

#[test]
fn it_answers_as_the_typescript_did() {
    Samples::read(concat!(env!("CARGO_MANIFEST_DIR"), "/test/samples")).check::<Kaimami>();
}
