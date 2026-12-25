// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// A view on the fake host (WIT ui-2.view): what it shows for changes while it shows, and what it asks of its screen, in
// handle and after it (ui-host.screen-of).

use std::cell::RefCell;
use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::testing::FakeHost;
use gasho_plugin::time::sleep;
use gasho_plugin::tree::{NodeRef, Tree, UiEvent, action, to_json};
use gasho_plugin::view::{AppInfo, Context, Notice, NoticeTone, Screen, ScreenAction, View, ViewContext};
use serde_json::json;

/// Shows what its context says, read at each render, and counts the updates.
struct Page {
    instance: String,
    context: Context,
    /// The number it showed before each update.
    before: RefCell<Vec<Option<String>>>,
}

impl View for Page {
    fn new(instance: String, context: Context) -> Self {
        Self {
            instance,
            context,
            before: RefCell::default(),
        }
    }

    fn update(&self, before: &ViewContext) {
        self.before.borrow_mut().push(before.param("number"));
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let c = self.context.get();
        let app = &c.app;
        t.text(format!(
            "{} {} {} {} {:?} {}",
            c.param("number").unwrap_or_default(),
            app.narrow,
            app.settings,
            app.visible,
            c.drafts,
            app.kept("sort").unwrap_or_default(),
        ))
    }

    async fn handle(&self, event: UiEvent, screen: Screen) -> Result<(), PluginError> {
        match event.action.as_str() {
            "sort" => screen.keep("sort", Some("new")),
            "write" => {
                screen.toast("書いています");
                let instance = self.instance.clone();
                gasho_plugin::spawn(async move {
                    sleep(Duration::from_secs(90)).await;
                    if let Some(screen) = gasho_plugin::screen_of(&instance) {
                        screen.notify("書きました", Notice::default().tone(NoticeTone::Success));
                        screen.replace_page("issue", &[("number".into(), "18".into())]);
                    }
                });
            }
            "fail" => {
                screen.keep("sort", Some("new"));
                screen.notify("書きました", Notice::default());
                gasho_plugin::screen_of(&self.instance).unwrap().toast("書いています");
                return Err(PluginError::user("書けませんでした。"));
            }
            "wait" => {
                screen.toast("書きます");
                sleep(Duration::from_secs(5)).await;
                screen.toast("書きました");
            }
            other => return Err(PluginError::user(format!("{other} はありません。"))),
        }
        Ok(())
    }
}

/// A view that says nothing of updates: the context it was given has the new values all the same.
struct Plain(Context);

impl View for Plain {
    fn new(_instance: String, context: Context) -> Self {
        Self(context)
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        t.text(self.0.get().param("number").unwrap_or_default())
    }
}

fn issue(number: &str) -> ViewContext {
    ViewContext {
        slot: "page".into(),
        id: "issue".into(),
        params: vec![("number".into(), number.into())],
        ..Default::default()
    }
}

#[test]
fn a_view_is_told_when_what_it_shows_for_changed() {
    let host = FakeHost::new();
    let view = host.view::<Page>(issue("17"));
    let text = || {
        to_json(&view.render())["nodes"][0]["part"]["val"]["text"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert_eq!(text(), "17 false {} true [] ");

    view.change(|c| c.params = vec![("number".into(), "18".into())]);
    assert_eq!(text(), "18 false {} true [] ");
    view.change(|c| {
        c.app.narrow = true;
        c.app.settings = json!({ "limit": 5 });
        c.app.visible = false;
        c.drafts = vec!["comment-18".into()];
    });
    assert_eq!(text(), "18 true {\"limit\":5} false [\"comment-18\"] ");
    // The same again: gasho-daemon calls it only when something is another than before.
    view.change(|c| c.app.narrow = true);
    let _ = text();
    assert_eq!(*view.view().before.borrow(), [Some("17".into()), Some("18".into())]);

    let plain = host.view::<Plain>(issue("1"));
    plain.change(|c| c.params[0].1 = "2".into());
    assert_eq!(to_json(&plain.render())["nodes"][0]["part"]["val"]["text"], json!("2"));
}

#[test]
fn what_a_view_keeps_in_the_app_is_told_to_all_of_them() {
    let host = FakeHost::new();
    let first = host.view::<Page>(issue("1"));
    let second = host.view::<Page>(issue("2"));
    first.handle(action("sort")).unwrap();
    for (view, number) in [(&first, "1"), (&second, "2")] {
        let tree = to_json(&view.render());
        let text = tree["nodes"][0]["part"]["val"]["text"].as_str().unwrap();
        assert_eq!(text, format!("{number} false {{}} true [] new"));
        assert_eq!(view.view().before.borrow().len(), 1);
    }
    // A view that is opened later has it from the start, and so has a test that says it itself.
    assert_eq!(
        host.view::<Page>(issue("3"))
            .context()
            .get()
            .app
            .kept("sort")
            .as_deref(),
        Some("new")
    );
    let app = AppInfo {
        kept: [("sort", "old")].into(),
        ..Default::default()
    };
    assert_eq!(app.kept("sort").as_deref(), Some("old"));
    assert_eq!(app.kept("other"), None);
}

#[test]
fn what_is_asked_of_a_view_s_screen_is_read_by_the_view_in_handle_and_after_it() {
    let host = FakeHost::new();
    let view = host.view::<Page>(issue("17"));
    let other = host.view::<Page>(issue("17"));
    view.handle(action("write")).unwrap();
    assert_eq!(view.screen_actions(), [ScreenAction::Toast("書いています".into())]);
    host.advance(Duration::from_secs(90));
    assert_eq!(
        view.screen_actions()[1..],
        [
            ScreenAction::Notify {
                message: "書きました".into(),
                notice: Notice::default().tone(NoticeTone::Success),
            },
            ScreenAction::ReplacePage {
                page: "issue".into(),
                params: vec![("number".into(), "18".into())],
            }
        ]
    );
    assert_eq!(host.screen_actions_of(view.instance()), view.screen_actions());
    assert!(other.screen_actions().is_empty());
    assert_eq!(view.handle(action("fly")), Err(PluginError::user("fly はありません。")));
}

#[test]
fn what_a_handle_that_fails_asked_of_its_screen_is_dropped() {
    let host = FakeHost::new();
    let view = host.view::<Page>(issue("17"));
    assert_eq!(
        view.handle(action("fail")),
        Err(PluginError::user("書けませんでした。"))
    );
    // What it asked with screen_of had reached the app by then.
    assert_eq!(view.screen_actions(), [ScreenAction::Toast("書いています".into())]);
    view.render();
    assert_eq!(view.context().get().app.kept("sort"), None);
}

#[test]
fn what_a_handle_asks_of_its_screen_reaches_the_app_at_its_end() {
    let host = FakeHost::new();
    let view = host.view::<Page>(issue("17"));
    let handle = view.start(action("wait"));
    assert_eq!(view.screen_actions(), []);
    host.advance(Duration::from_secs(5));
    assert_eq!(handle.take(), Some(Ok(())));
    assert_eq!(
        view.screen_actions(),
        ["書きます", "書きました"].map(|t| ScreenAction::Toast(t.into()))
    );
}

#[test]
fn a_contribution_event_asks_of_its_screen_as_a_handle_does() {
    let host = FakeHost::new();
    let event = |fails: bool| {
        host.contribution_event(|screen| async move {
            screen.toast("移しました");
            if fails {
                return Err(PluginError::user("移せませんでした。"));
            }
            Ok(())
        })
    };
    assert_eq!(event(true), Err(PluginError::user("移せませんでした。")));
    assert_eq!(host.screen_actions(), []);
    assert_eq!(event(false), Ok(()));
    assert_eq!(host.screen_actions(), [ScreenAction::Toast("移しました".into())]);
}

#[test]
fn a_view_that_no_app_shows_has_no_screen() {
    let host = FakeHost::new();
    let view = host.view::<Page>(issue("17"));
    let instance = view.instance().to_owned();
    view.handle(action("write")).unwrap();
    assert!(gasho_plugin::screen_of(&instance).is_some());
    drop(view);
    host.advance(Duration::from_secs(90));
    assert!(gasho_plugin::screen_of(&instance).is_none());
    assert_eq!(
        host.screen_actions_of(&instance),
        [ScreenAction::Toast("書いています".into())]
    );
}

#[test]
fn a_screen_is_asked_for_all_there_is() {
    let host = FakeHost::new();
    let screen = host.screen();
    let params = [("a".to_owned(), "b".to_owned())];
    screen.open_session_panel("m", "s1", "issue", &params);
    screen.replace_worktree_view("m", "/r", "issue", &params);
    screen.open_gasho("settings");
    screen.keep("sort", None);
    let notice = Notice::default().detail("理由").action("元に戻す", "undo");
    screen.notify("消しました", notice.clone());
    screen.end_terminal("m", "s1").unwrap();
    screen.send_input("m", "s1", "続けて").unwrap();
    assert_eq!(
        host.screen_actions(),
        [
            ScreenAction::OpenSessionPanel {
                machine: "m".into(),
                session_id: "s1".into(),
                panel: "issue".into(),
                params: params.to_vec(),
            },
            ScreenAction::ReplaceWorktreeView {
                machine: "m".into(),
                path: "/r".into(),
                view: "issue".into(),
                params: params.to_vec(),
            },
            ScreenAction::OpenGasho("settings".into()),
            ScreenAction::Keep {
                name: "sort".into(),
                value: None,
            },
            ScreenAction::Notify {
                message: "消しました".into(),
                notice,
            },
            ScreenAction::EndTerminal {
                machine: "m".into(),
                session_id: "s1".into(),
            },
            ScreenAction::SendInput {
                machine: "m".into(),
                session_id: "s1".into(),
                text: "続けて".into(),
            },
        ]
    );
    // Without their permissions, they fail and nothing is asked.
    host.without_permission("terminal").without_permission("session.input");
    assert!(screen.end_terminal("m", "s1").is_err());
    assert!(screen.send_input("m", "s1", "続けて").is_err());
    assert_eq!(host.screen_actions().len(), 7);
}
