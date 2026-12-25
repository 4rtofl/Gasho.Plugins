// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The kinds of parts, each with a screen of its own.

use gasho_plugin::tree::{NodeRef, Tree};

use crate::view::Scene;

mod asks;
mod choose;
mod gasho;
mod icons;
mod layout;
mod lists;
mod press;
mod show;
mod write;

pub use asks::ask;
pub use lists::board;

pub struct Kind {
    /// The param "kind" of the page, the panel or the worktree view.
    pub id: &'static str,
    pub title: &'static str,
    pub icon: &'static str,
    pub draw: for<'t> fn(&'t Tree, &Scene) -> NodeRef<'t>,
}

macro_rules! kinds {
    ($($id:literal $title:literal $icon:literal $draw:path;)+) => {
        [$(Kind { id: $id, title: $title, icon: $icon, draw: $draw }),+]
    };
}

pub const KINDS: &[Kind] = &kinds! {
    "layout" "置き方" "table-2" layout::draw;
    "show" "見せるもの" "eye" show::draw;
    "press" "押すもの" "hand" press::draw;
    "choose" "選ぶもの" "list-checks" choose::draw;
    "type" "打つもの" "pencil" write::draw;
    "lists" "一覧" "list" lists::draw;
    "gasho" "Gasho のもの" "terminal" gasho::draw;
    "asks" "画面への頼み" "send" asks::draw;
    "icons" "図の名前" "image" icons::draw;
};

/// The kind with this id: the first when there is none.
pub fn kind(id: Option<&str>) -> &'static Kind {
    KINDS.iter().find(|k| Some(k.id) == id).unwrap_or(&KINDS[0])
}
