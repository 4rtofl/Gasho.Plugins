// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The templates of the settings screen: to add, change and remove, and what is saved.

use gasho_plugin::PluginError;
use gasho_plugin::hub::HubPlugin;
use gasho_plugin::testing::{FakeHost, FakeView};
use gasho_plugin::tree::{EventValue, FieldValue, UiEvent, WitTree, action};
use gasho_plugin::view::ViewContext;
use gasho_plugin_github_review::hub::{Hub, Views};
use serde_json::{Value, json};

use crate::drawn::all;

struct Screen {
    host: FakeHost,
    view: FakeView<Views>,
}

fn shows(setting: &str) -> Screen {
    let host = FakeHost::new();
    host.settings(json!({ "templates": setting }));
    let view = host.view(ViewContext {
        slot: "settings".into(),
        id: "templates".into(),
        ..ViewContext::default()
    });
    Screen { host, view }
}

fn one(name: &str, body: &str) -> String {
    json!([{ "name": name, "body": body }]).to_string()
}

fn with_key(name: &str, key: &str, value: EventValue) -> UiEvent {
    UiEvent {
        key: Some(key.into()),
        value,
        ..action(name)
    }
}

impl Screen {
    fn draw(&self) -> WitTree {
        self.view.render()
    }

    /// The names of the fields shown, with their texts, in order.
    fn fields(&self) -> Vec<(String, String)> {
        use gasho_plugin::tree::Part;
        let tree = self.draw();
        let fields = all(&tree).nodes().into_iter().filter_map(|n| match n.part() {
            Part::Field(f) => Some((f.name.clone(), f.value.clone())),
            _ => None,
        });
        fields.collect()
    }

    fn texts(&self) -> Vec<String> {
        self.fields().into_iter().map(|f| f.1).collect()
    }

    /// The person writes in the nth field, and stops for a moment.
    fn write(&self, nth: usize, text: &str) {
        let name = self.fields()[nth].0.clone();
        self.view
            .handle(with_key("write", &name, EventValue::Text(text.into())))
            .unwrap();
    }

    fn press(&self, name: &str) {
        self.view.handle(action(name)).unwrap();
    }

    /// "保存", with what the fields hold now; `typed` is not told yet.
    fn save(&self, typed: &[(usize, &str)]) {
        let mut fields = self.fields();
        for (nth, text) in typed {
            fields[*nth].1 = (*text).into();
        }
        let values = fields
            .into_iter()
            .map(|(name, text)| (name, FieldValue::Text(text)))
            .collect();
        self.view
            .handle(UiEvent {
                value: EventValue::Form(values),
                ..action("save")
            })
            .unwrap();
    }

    /// What was asked to be kept, in order.
    fn kept(&self) -> Vec<Value> {
        let kept = self.host.settings_set().into_iter();
        kept.map(|(name, value)| {
            assert_eq!(name, "templates");
            serde_json::from_str(value.as_str().unwrap()).unwrap()
        })
        .collect()
    }
}

#[test]
fn templates_are_added_changed_and_removed_and_saved_as_the_setting() {
    let s = shows(&one("レビューする", "{url}"));
    assert!(all(&s.draw()).mentions("この順に並びます"));
    assert_eq!(s.texts(), ["レビューする", "{url}"]);
    assert_eq!(all(&s.draw()).button("元に戻す"), None);
    s.press("add");
    assert!(all(&s.draw()).says("名前の無いテンプレートがあります。"));
    s.write(2, " 軽く見る ");
    assert!(all(&s.draw()).says("本文の無いテンプレートがあります。"));
    // What was typed last comes with the press, before the field told it.
    s.save(&[(3, "#{number} を軽く")]);
    let both = json!([{ "name": "レビューする", "body": "{url}" }, { "name": "軽く見る", "body": "#{number} を軽く" }]);
    assert_eq!(s.kept(), [both]);
    assert_eq!(s.texts()[2], "軽く見る");
    assert_eq!(all(&s.draw()).button("元に戻す"), None);

    let first = s.fields()[0].0.replace("name-", "remove-");
    s.view.handle(with_key("remove", &first, EventValue::None)).unwrap();
    assert_eq!(s.texts(), ["軽く見る", "#{number} を軽く"]);
    s.save(&[]);
    assert_eq!(s.kept()[1], json!([{ "name": "軽く見る", "body": "#{number} を軽く" }]));
}

#[test]
fn what_cannot_be_saved_says_why_and_what_did_not_change_is_not_saved() {
    let s = shows(&one("A", "x"));
    s.save(&[]);
    s.write(0, "");
    s.save(&[]);
    assert!(all(&s.draw()).says("名前の無いテンプレートがあります。"));
    s.write(0, "A");
    s.press("add");
    s.save(&[(2, "A "), (3, "y")]);
    assert!(all(&s.draw()).says("同じ名前のテンプレートがあります。"));
    let long = "あ".repeat(4000);
    s.press("add");
    s.save(&[(1, &long), (2, "B"), (3, &long), (4, "C"), (5, &long)]);
    assert!(all(&s.draw()).says("テンプレートが長すぎます（JSON で 10,000 文字まで）。"));
    assert!(s.kept().is_empty());
    s.press("revert");
    assert_eq!(s.texts(), ["A", "x"]);
}

#[test]
fn there_are_twenty_templates_at_most() {
    let s = shows("");
    assert!(all(&s.draw()).says("テンプレートはありません。"));
    for _ in 0..21 {
        s.press("add");
    }
    assert_eq!(s.fields().len(), 40);
    assert_eq!(all(&s.draw()).button("テンプレートを足す"), Some(false));
}

#[test]
fn a_setting_that_cannot_be_read_says_so_and_can_be_written_anew() {
    let s = shows("not json");
    assert!(all(&s.draw()).mentions("保存すると、下の欄のとおりに書き直します。"));
    s.save(&[]);
    assert_eq!(s.kept(), [json!([])]);
    assert!(!all(&s.draw()).mentions("書き直します"));
}

#[test]
fn why_it_could_not_be_saved_is_said_and_what_was_written_stays() {
    let s = shows(&one("A", "x"));
    s.host
        .on_set_setting(|_, _| Err(PluginError::user("Gasho サーバーにつながりません")));
    s.save(&[(1, "y")]);
    assert!(all(&s.draw()).says("Gasho サーバーにつながりません"));
    assert_eq!(s.texts(), ["A", "y"]);
    assert_eq!(all(&s.draw()).button("元に戻す"), Some(true));
}

#[test]
fn what_another_device_saved_shows_unless_this_one_is_being_changed() {
    let s = shows(&one("A", "x"));
    let change = |body: &str| {
        s.host.settings(json!({ "templates": one("A", body) }));
        Hub::changed("settings".into(), None);
    };
    change("ほかの端末の文");
    assert_eq!(s.texts(), ["A", "ほかの端末の文"]);
    assert!(s.host.invalidated().contains(&s.view.instance().to_owned()));
    s.write(1, "書きかけ");
    change("また別の文");
    assert_eq!(s.texts(), ["A", "書きかけ"]);
    // It is saved over what is there now, and "元に戻す" goes back to that.
    s.press("revert");
    assert_eq!(s.texts(), ["A", "また別の文"]);
}

/// What is written while a save is on its way to the Gasho server stays, to be saved next: also when it is back to the
/// text of before the save.
#[test]
fn what_is_written_while_it_saves_is_kept() {
    for written in ["前の文と次の文と書き足した文", "前の文"] {
        let s = std::rc::Rc::new(shows(&one("レビューする", "前の文")));
        let body = s.fields()[1].0.clone();
        let during = std::rc::Rc::downgrade(&s);
        s.host.on_set_setting(move |_, _| {
            let s = during.upgrade().unwrap();
            s.view
                .handle(with_key("write", &body, EventValue::Text(written.into())))
                .unwrap();
            Ok(())
        });
        s.save(&[(1, "前の文と次の文")]);
        Hub::changed("settings".into(), None);
        assert_eq!(
            s.kept(),
            [json!([{ "name": "レビューする", "body": "前の文と次の文" }])]
        );
        assert_eq!(s.texts()[1], written);
        assert_eq!(all(&s.draw()).button("元に戻す"), Some(true));
        s.host.on_set_setting(|_, _| Ok(()));
        s.save(&[]);
        assert_eq!(s.kept()[1], json!([{ "name": "レビューする", "body": written }]));
        assert_eq!(all(&s.draw()).button("元に戻す"), None);
    }
}
