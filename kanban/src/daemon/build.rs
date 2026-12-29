// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The stack of the component: Boa and swc read a board plugin by recursion, and with the 1 MB that the linker gives,
//! brackets some 50 deep would stop the whole daemon part.
fn main() {
    println!("cargo::rerun-if-changed=src/daemon/build.rs");
    if std::env::var("CARGO_CFG_TARGET_FAMILY").is_ok_and(|f| f == "wasm") {
        println!("cargo::rustc-link-arg-cdylib=-zstack-size=4194304");
    }
}
