// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The names of the icons that every app draws.

use gasho_plugin::tree::{AGENT_MARKS, Gap, ICON_ALIASES, ICONS, NodeRef, Tree};

use crate::view::Scene;

pub fn draw<'t>(t: &'t Tree, _: &Scene) -> NodeRef<'t> {
    let named = |name: &str| t.row([t.icon(name), t.text(name).mono()]);
    let icons = t.row(ICONS.iter().map(|i| named(i))).gap(Gap::Medium);
    let marks = t.row(AGENT_MARKS.iter().map(|i| named(i))).gap(Gap::Medium);
    let aliases = t.row(ICON_ALIASES.iter().map(|i| named(i))).gap(Gap::Medium);
    t.column([
        t.section("図", [icons]).trailing([t.badge(ICONS.len().to_string())]),
        t.section("エージェントの印", [marks]),
        t.section("別の名前", [aliases]),
    ])
    .gap(Gap::Large)
}
