// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The bindings of wit/ (wit-bindgen): `common`, the types every world shares (the interfaces types, ui-types and
//! parts-2), and one module for each world a feature picks (daemon, hub, app), which uses those of `common`. A plugin
//! rarely needs them: the rest of the SDK wraps them, and the fake host stands in for them in tests.
//!
//! A build picks one world: their exports are macros of the same names (wit-bindgen's `export!`), so the features
//! daemon, hub and app are built one at a time, as daemon.wasm, hub.wasm and app.wasm are.
#![allow(missing_docs, clippy::all)]

#[cfg(any(
    all(feature = "daemon", feature = "hub"),
    all(feature = "daemon", feature = "app"),
    all(feature = "hub", feature = "app")
))]
compile_error!("gasho-plugin: build one world at a time: one of the features daemon, hub and app");

/// The interfaces types, ui-types and parts-2, which the three worlds import alike.
pub mod common {
    wit_bindgen::generate!({
        inline: "package gasho:sdk; world common { import gasho:plugin/ui-types@2.2.0; import gasho:plugin/parts-2@2.2.0; }",
        path: "../wit",
        world: "gasho:sdk/common",
        generate_all,
        additional_derives: [PartialEq],
    });
}

/// `parts`: those of revision 2 (WIT parts-2), which the SDK's views are made of.
pub use common::gasho::plugin::{parts_2 as parts, types, ui_types};

/// World gasho:plugin/daemon-plugin (daemon.wasm).
#[cfg(feature = "daemon")]
pub mod daemon {
    wit_bindgen::generate!({
        path: "../wit",
        world: "gasho:plugin/daemon-plugin",
        generate_all,
        with: {
            "gasho:plugin/types@2.2.0": crate::bindings::types,
            "gasho:plugin/ui-types@2.2.0": crate::bindings::ui_types,
            "gasho:plugin/parts-2@2.2.0": crate::bindings::parts,
        },
        additional_derives: [PartialEq],
        pub_export_macro: true,
        default_bindings_module: "gasho_plugin::bindings::daemon",
    });
}

/// World gasho:plugin/hub-plugin (hub.wasm).
#[cfg(feature = "hub")]
pub mod hub {
    wit_bindgen::generate!({
        path: "../wit",
        world: "gasho:plugin/hub-plugin",
        generate_all,
        with: {
            "gasho:plugin/types@2.2.0": crate::bindings::types,
            "gasho:plugin/ui-types@2.2.0": crate::bindings::ui_types,
            "gasho:plugin/parts-2@2.2.0": crate::bindings::parts,
        },
        additional_derives: [PartialEq],
        pub_export_macro: true,
        default_bindings_module: "gasho_plugin::bindings::hub",
    });
}

/// World gasho:plugin/app-plugin (app.wasm).
#[cfg(feature = "app")]
pub mod app {
    wit_bindgen::generate!({
        path: "../wit",
        world: "gasho:plugin/app-plugin",
        generate_all,
        with: {
            "gasho:plugin/types@2.2.0": crate::bindings::types,
            "gasho:plugin/ui-types@2.2.0": crate::bindings::ui_types,
            "gasho:plugin/parts-2@2.2.0": crate::bindings::parts,
        },
        additional_derives: [PartialEq],
        pub_export_macro: true,
        default_bindings_module: "gasho_plugin::bindings::app",
    });
}
