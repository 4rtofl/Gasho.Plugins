// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The working server that new chats run on.

use gasho_plugin::PluginError;
use gasho_plugin::tree::{EventValue, Part, Select, UiEvent, WitTree, action};
use gasho_plugin_just_chat::JustChatHub;

use crate::common::*;

fn select(tree: &WitTree) -> &Select {
    let found = parts(tree).into_iter().find_map(|p| match p {
        Part::Select(s) => Some(s),
        _ => None,
    });
    found.expect("the select of working servers")
}

fn choose(page: &Page, id: &str) -> Result<(), PluginError> {
    page.handle(UiEvent {
        value: EventValue::Text(id.into()),
        ..action(select(&page.render()).on_change.clone().unwrap())
    })
}

#[test]
fn the_working_server_is_chosen_and_kept_in_the_shared_value() {
    let mut off = server("m3", "pi");
    off.online = false;
    let mut old = server("m4", "old");
    old.profiles.clear();
    let (host, _) = new_host(&[studio(), laptop(), off, old]);
    let page: Page = host.view(context("settings", &[]));
    settle(&host, &page);
    let tree = page.render();
    let shown = select(&tree);
    assert_eq!((&*shown.label, &*shown.value), ("working server", "m1"));
    let options: Vec<_> = shown.options.iter().map(|o| (&*o.label, o.disabled)).collect();
    assert_eq!(
        options,
        [("studio", false), ("laptop", false), ("pi（オフライン）", true)]
    );

    choose(&page, "m2").unwrap();
    assert_eq!(host.shared_sets(), [("workingServer".to_owned(), "m2".into())]);
    assert_eq!(select(&page.render()).value, "m2");
    // On another screen.
    host.change_shared::<JustChatHub>("workingServer", "m1".into());
    settle(&host, &page);
    assert_eq!(select(&page.render()).value, "m1");
}

#[test]
fn a_choice_that_could_not_be_kept_says_why() {
    let (host, _) = new_host(&[studio(), laptop()]);
    host.on_shared_set(|_| Err(PluginError::user("容量がありません。")));
    let page: Page = host.view(context("settings", &[]));
    settle(&host, &page);
    let Err(PluginError::User(why)) = choose(&page, "m2") else {
        panic!("it is told")
    };
    assert_eq!(why, "覚えられませんでした：容量がありません。");
    assert_eq!(select(&page.render()).value, "m1");
}

#[test]
fn it_says_when_no_working_server_starts_chats() {
    let mut old = studio();
    old.profiles.clear();
    let (host, _) = new_host(&[old]);
    let page: Page = host.view(context("settings", &[]));
    settle(&host, &page);
    let text = "チャットを起動できる working server がありません。チャットに対応した gasho-daemon に更新してください。";
    assert!(has_text(&page.render(), text));
}
