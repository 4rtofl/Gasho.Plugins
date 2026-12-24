// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The working server new meetings run on, in Gasho's settings.

use gasho_plugin::PluginError;
use gasho_plugin::testing::FakeHost;
use gasho_plugin::tree::{EventValue, UiEvent, action};
use gasho_plugin_conversession::ConversessionHub;
use serde_json::json;

use crate::common::*;

fn settings(host: &FakeHost) -> Page {
    let view = host.view(context("settings", &[]));
    host.run_tasks();
    view
}

fn runs_on(page: &Page) -> String {
    let tree = page.render();
    let of = |n: &gasho_plugin::tree::Node| match &n.part {
        gasho_plugin::tree::Part::Text(t) => t.text.strip_suffix(" で動きます").map(str::to_owned),
        _ => None,
    };
    tree.nodes.iter().find_map(of).unwrap_or_default()
}

#[test]
fn the_working_server_chosen_is_kept_for_every_device() {
    let mut off = server("m3", "mini");
    off.online = false;
    let (host, _) = new_host(&[off, studio(), laptop()]);
    let (here, there, page) = (settings(&host), settings(&host), page(&host, &[("new", "1")]));
    let tree = here.render();
    let (_, select_) = select(&tree, "working server");
    // The first that is connected, until one is chosen.
    assert_eq!((&*select_.value, options(select_)), ("m1", vec!["studio", "laptop"]));
    assert_eq!(select_.options[0].label, "mini（オフライン）");
    assert_eq!(runs_on(&page), "studio");

    pick(&here, "working server", "laptop");
    assert_eq!(host.shared_sets(), [("workingServer".to_owned(), json!("m2"))]);
    for view in [&here, &there] {
        assert_eq!(select(&view.render(), "working server").1.value, "m2");
    }
    assert_eq!(runs_on(&page), "laptop");

    // From another part of the plugin: web.js, until it goes.
    host.change_shared::<ConversessionHub>("workingServer", json!("m1"));
    host.run_tasks();
    assert_eq!(select(&there.render(), "working server").1.value, "m1");
    assert_eq!(runs_on(&page), "studio");
    // One that is gone is as none.
    host.change_shared::<ConversessionHub>("workingServer", json!("m9"));
    host.run_tasks();
    assert_eq!(runs_on(&page), "studio");
}

#[test]
fn one_that_could_not_be_kept_says_why() {
    let (host, _) = new_host(&[studio(), laptop()]);
    host.on_shared_set(|_| Err(PluginError::user("書けません。")));
    let view = settings(&host);
    let event = UiEvent {
        value: EventValue::Text("m2".into()),
        ..action("choose")
    };
    let error = view.handle(event).unwrap_err();
    assert_eq!(error, PluginError::user("覚えられませんでした：書けません。"));
    assert_eq!(select(&view.render(), "working server").1.value, "m1");
}

#[test]
fn without_a_working_server_there_is_nothing_to_choose() {
    let (host, _) = new_host(&[]);
    let tree = settings(&host).render();
    assert!(texts(&tree).contains(&"つながっている working server がありません。"));
}
