// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The two panels beside the board: 「表示するリポジトリ」 (src/hub/repos.rs) and 「プラグインを作る」 (src/hub/chat.rs), and
//! what the board tells of the work on its plugins.

mod hub;

use hub::*;

const DIR: &str = "/data/kanban/plugins";

fn watched(path: &str, repo: &str, plugin: Option<&str>) -> Watched {
    Watched {
        path: path.into(),
        repo: Some(repo.into()),
        plugin: plugin.map(Into::into),
    }
}

/// A working server's kanban with the board plugins `names`, that watches 4rtofl/app.
fn desk(names: &[&str], plugin: Option<&str>) -> Desk {
    Desk {
        dir: DIR.into(),
        version: "v1".into(),
        names: texts(names),
        watched: vec![watched("/work/app", "4rtofl/app", plugin)],
        ..Desk::default()
    }
}

fn with_chat(mut desk: Desk, plugin: &str, session: &str, state: ChatState) -> Desk {
    let chat = Chat {
        session_id: session.into(),
        state,
    };
    desk.chats.insert(plugin.into(), chat);
    desk
}

/// The Gasho server with working servers whose kanbans are these.
fn desks(all: &[(&str, &Desk)]) -> (FakeHost, Daemons) {
    let boards: Vec<(&str, Cards)> = all.iter().map(|(id, _)| (*id, board(Vec::new()))).collect();
    let (host, daemons) = hub(&boards);
    for (id, desk) in all {
        daemons.desk(id, desk);
        daemons.give(id, "options", Ok(options(&[])));
        daemons.give(id, "choose", Ok(json!({})));
        daemons.give(id, "hold", Ok(json!({})));
        daemons.give(id, "forget", Ok(json!({})));
        daemons.give(id, "tell", Ok(json!({ "sessionId": "launched" })));
    }
    (host, daemons)
}

fn asked(host: &FakeHost, method: &str) -> Vec<Value> {
    let calls = host.daemon_calls().into_iter().filter(|c| c.method == method);
    calls.map(|c| serde_json::from_str(&c.params).unwrap()).collect()
}

fn summaries(host: &FakeHost, method: &str) -> Vec<String> {
    let calls = host.daemon_calls().into_iter().filter(|c| c.method == method);
    calls.filter_map(|c| c.options.summary).collect()
}

fn says(view: &FakeView<Views>, text: &str) -> bool {
    page(view).iter().any(|t| t == text)
}

fn part<T>(view: &FakeView<Views>, f: impl Fn(&Part) -> Option<T>) -> Option<T> {
    view.render().nodes.iter().find_map(|n| f(&n.part))
}

fn closed(view: &FakeView<Views>) -> bool {
    view.screen_actions().contains(&ScreenAction::ClosePanel)
}

/// Does something whose handle waits for an answer.
fn wait(host: &FakeHost, view: &FakeView<Views>, event: UiEvent) -> Result<(), PluginError> {
    let doing = view.start(event);
    host.run_tasks();
    doing.take().expect("at its end")
}

fn button(view: &FakeView<Views>, label: &str) -> UiEvent {
    let tree = view.render();
    let nodes = (0..=root(&tree)).chain(tree.header.iter().flat_map(|h| h.actions.clone()));
    let of = |n: u32| match &tree.nodes[n as usize].part {
        Part::Button(b) if b.label == label || b.tooltip.as_deref() == Some(label) => match &b.press {
            Press::Action(a) if !b.disabled => Some(action(a.clone())),
            _ => None,
        },
        _ => None,
    };
    nodes
        .into_iter()
        .find_map(of)
        .unwrap_or_else(|| panic!("no button {label}"))
}

fn can_press(view: &FakeView<Views>, label: &str) -> Option<bool> {
    part(view, |p| match p {
        Part::Button(b) if b.label == label || b.tooltip.as_deref() == Some(label) => Some(!b.disabled),
        _ => None,
    })
}

// ---- 「表示するリポジトリ」 ----

fn options(all: &[(&str, Option<&str>)]) -> Value {
    let of = |(path, github): &(&str, Option<&str>)| match github {
        Some(github) => json!({ "path": path, "github": github }),
        None => json!({ "path": path }),
    };
    all.iter().map(of).collect()
}

const OFFERED: [(&str, Option<&str>); 2] = [("/work/app", Some("4rtofl/app")), ("/work/lib", Some("4rtofl/lib"))];

/// The panel over one working server that offers `offered`.
fn repos(desk: &Desk, offered: &[(&str, Option<&str>)]) -> (FakeHost, Daemons, FakeView<Views>) {
    let (host, daemons) = desks(&[("m1", desk)]);
    daemons.give("m1", "options", Ok(options(offered)));
    let view = panel(&host, "repos", &[]);
    (host, daemons, view)
}

fn search(view: &FakeView<Views>, text: &str) {
    let search = part(view, |p| match p {
        Part::Field(f) => f.on_change.clone(),
        _ => None,
    });
    view.handle(UiEvent {
        value: EventValue::Text(text.into()),
        ..action(search.unwrap())
    })
    .unwrap();
}

/// The board plugins offered for a repository: the one chosen, the labels, and the change to another.
fn plugins_of(view: &FakeView<Views>, repo: &str) -> (String, Vec<String>, String) {
    let label = format!("{repo} のカンバン用のプラグイン");
    let of = |p: &Part| match p {
        Part::Select(s) if s.label == label => {
            let options = s.options.iter().map(|o| o.label.clone()).collect();
            Some((s.value.clone(), options, s.on_change.clone().unwrap()))
        }
        _ => None,
    };
    part(view, of).expect("a select")
}

#[test]
fn nothing_is_asked_when_nothing_changed() {
    let (host, _, view) = repos(&desk(&["example"], None), &OFFERED);
    wait(&host, &view, button(&view, "保存")).unwrap();
    assert!(closed(&view) && calls(&host, "choose") == 0);
}

#[test]
fn a_repository_added_is_saved_and_the_board_is_read_again() {
    let (host, _, view) = repos(&desk(&["example"], None), &OFFERED);
    let board = open(&host);
    let read = calls(&host, "cards");
    view.handle(button(&view, "4rtofl/lib を追加")).unwrap();
    assert!(says(&view, "選択中 2") && says(&view, "2 / 30"));
    wait(&host, &view, button(&view, "保存")).unwrap();
    assert_eq!(
        asked(&host, "choose"),
        [json!({ "add": ["/work/lib"], "drop": [], "plugins": {} })]
    );
    assert_eq!(summaries(&host, "choose"), ["表示するリポジトリを 2 個にする"]);
    assert!(closed(&view));
    host.run_tasks();
    assert_eq!(calls(&host, "cards"), read + 1);
    drop(board);
}

#[test]
fn why_it_could_not_be_saved_shows_and_the_panel_stays() {
    let (host, daemons, view) = repos(&desk(&["example"], None), &OFFERED);
    daemons.give("m1", "choose", Err("書き込めません".into()));
    view.handle(button(&view, "4rtofl/lib を追加")).unwrap();
    let failed = wait(&host, &view, button(&view, "保存")).unwrap_err();
    assert_eq!(failed.message(), "m1-name：書き込めません");
    assert!(!closed(&view) && says(&view, "選択中 2"));
    assert_eq!(can_press(&view, "保存"), Some(true));
}

#[test]
fn only_the_working_servers_whose_choice_changed_are_told() {
    let one = desk(&["example"], None);
    let (host, daemons) = desks(&[("m1", &one), ("m2", &one)]);
    daemons.give("m1", "options", Ok(options(&OFFERED[..1])));
    daemons.give("m2", "options", Ok(options(&OFFERED)));
    let view = panel(&host, "repos", &[]);
    view.handle(button(&view, "4rtofl/lib を追加")).unwrap();
    wait(&host, &view, button(&view, "保存")).unwrap();
    let told = host.daemon_calls().into_iter().filter(|c| c.method == "choose");
    assert_eq!(told.map(|c| c.machine).collect::<Vec<_>>(), ["m2"]);
}

#[test]
fn what_others_changed_since_the_panel_opened_stays() {
    let mut now = desk(&["example"], None);
    let (host, daemons, view) = repos(&now, &OFFERED);
    // Another screen added one and chose a board plugin.
    now.watched = vec![
        watched("/work/app", "4rtofl/app", Some("example")),
        watched("/work/new", "4rtofl/new", None),
    ];
    daemons.desk("m1", &now);
    host.advance(60 * SECOND);
    let other = panel(&host, "repos", &[]);
    wait(&host, &other, button(&other, "保存")).unwrap();
    wait(&host, &view, button(&view, "保存")).unwrap();
    assert!(closed(&view) && calls(&host, "choose") == 0);
    view.handle(button(&view, "4rtofl/lib を追加")).unwrap();
    wait(&host, &view, button(&view, "保存")).unwrap();
    assert_eq!(
        asked(&host, "choose"),
        [json!({ "add": ["/work/lib"], "drop": [], "plugins": {} })]
    );
    assert_eq!(summaries(&host, "choose"), ["表示するリポジトリを 3 個にする"]);
}

#[test]
fn a_repository_taken_off_can_be_added_again_without_its_board_plugin() {
    let (host, _, view) = repos(&desk(&["example"], Some("example")), &OFFERED);
    assert_eq!(can_press(&view, "4rtofl/app を追加"), None);
    assert!(says(&view, "選択中"));
    view.handle(button(&view, "4rtofl/app を外す")).unwrap();
    assert!(says(&view, "リポジトリが選ばれていません"));
    view.handle(button(&view, "4rtofl/app を追加")).unwrap();
    wait(&host, &view, button(&view, "保存")).unwrap();
    assert_eq!(
        asked(&host, "choose"),
        [json!({ "add": [], "drop": [], "plugins": { "/work/app": null } })]
    );
}

#[test]
fn a_repository_chosen_before_that_is_gone_or_not_on_github_can_be_taken_off() {
    let mut now = desk(&["example"], None);
    now.watched.push(watched("/work/gone", "4rtofl/gone", None));
    now.watched.push(watched("/work/local", "local", None));
    let (host, _, view) = repos(&now, &[OFFERED[0], OFFERED[1], ("/work/local", None)]);
    assert!(says(&view, "見つかりません") && says(&view, "GitHub にありません"));
    // Neither is one of those that cannot be chosen.
    assert!(!page(&view).iter().any(|t| t.starts_with("GitHub 以外")));
    view.handle(button(&view, "/work/gone を外す")).unwrap();
    view.handle(button(&view, "/work/local を外す")).unwrap();
    wait(&host, &view, button(&view, "保存")).unwrap();
    assert_eq!(
        asked(&host, "choose"),
        [json!({ "add": [], "drop": ["/work/gone", "/work/local"], "plugins": {} })]
    );
}

#[test]
fn the_repositories_that_are_not_on_github_are_counted() {
    let (_host, _, view) = repos(&desk(&[], None), &[OFFERED[0], ("/work/local", None)]);
    assert!(says(&view, "GitHub 以外のリポジトリ（1）は選べません"));
    assert_eq!(can_press(&view, "/work/local を追加"), None);
}

#[test]
fn no_more_than_30_repositories_can_be_added() {
    let paths: Vec<(String, String)> = (0..31)
        .map(|i| (format!("/work/r{i}"), format!("4rtofl/r{i}")))
        .collect();
    let offered: Vec<(&str, Option<&str>)> = paths.iter().map(|(p, r)| (p.as_str(), Some(r.as_str()))).collect();
    let mut now = desk(&[], None);
    now.watched = paths[..30].iter().map(|(p, r)| watched(p, r, None)).collect();
    let (_host, _, view) = repos(&now, &offered);
    assert!(says(&view, "30 / 30"));
    assert_eq!(can_press(&view, "4rtofl/r30 を追加"), Some(false));
}

#[test]
fn what_is_typed_narrows_the_repositories_by_their_name_or_folder() {
    let (_host, _, view) = repos(&desk(&[], None), &[OFFERED[0], OFFERED[1], ("/work/local", None)]);
    search(&view, " LIB");
    assert_eq!(can_press(&view, "4rtofl/lib を追加"), Some(true));
    let said = page(&view);
    assert!(!said.contains(&"/work/app".to_owned()) && !said.iter().any(|t| t.starts_with("GitHub 以外")));
    // What is chosen stays.
    assert_eq!(can_press(&view, "4rtofl/app を外す"), Some(true));
    search(&view, "nothing");
    assert!(says(&view, "一致するリポジトリがありません"));
}

#[test]
fn a_working_server_that_answers_later_starts_from_what_it_watches() {
    let (host, daemons, view) = {
        let (host, daemons) = desks(&[("m1", &desk(&[], None))]);
        daemons.give("m1", "options", Ok(options(&OFFERED)));
        daemons.give("m1", "desk", Err("まだ答えられません。".into()));
        let view = panel(&host, "repos", &[]);
        (host, daemons, view)
    };
    assert!(says(&view, "まだ答えられません。"));
    assert_eq!(can_press(&view, "4rtofl/lib を追加"), None);
    daemons.desk("m1", &desk(&[], None));
    host.advance(5 * SECOND);
    view.handle(button(&view, "4rtofl/lib を追加")).unwrap();
    // What it answers after that changes nothing here.
    host.advance(5 * SECOND);
    wait(&host, &view, button(&view, "保存")).unwrap();
    assert_eq!(asked(&host, "choose")[0]["add"], json!(["/work/lib"]));
}

#[test]
fn the_board_plugin_chosen_for_a_repository_is_saved() {
    let (host, _, view) = repos(&desk(&["example"], None), &OFFERED);
    let (chosen, _, change) = plugins_of(&view, "4rtofl/app");
    assert_eq!(chosen, "");
    view.handle(UiEvent {
        value: EventValue::Text("example".into()),
        ..action(change)
    })
    .unwrap();
    wait(&host, &view, button(&view, "保存")).unwrap();
    assert_eq!(
        asked(&host, "choose"),
        [json!({ "add": [], "drop": [], "plugins": { "/work/app": "example" } })]
    );
    assert_eq!(
        summaries(&host, "choose"),
        ["repo ごとのカンバン用のプラグインを変える"]
    );
}

#[test]
fn the_board_plugins_offered_tell_which_cannot_be_loaded_and_the_one_chosen_that_is_gone() {
    let mut now = desk(&["example", "draft"], Some("old"));
    now.problems = vec![problem("draft", "SyntaxError")];
    let (_host, _, view) = repos(&now, &OFFERED);
    let (chosen, offered, _) = plugins_of(&view, "4rtofl/app");
    assert_eq!(chosen, "old");
    assert_eq!(
        offered,
        [
            "プラグインなし",
            "example",
            "draft（読み込めません）",
            "old（ありません）"
        ]
    );
}

#[test]
fn on_a_narrow_screen_the_board_plugin_of_a_repository_is_chosen_below_its_name() {
    let (host, _, wide) = repos(&desk(&["example"], None), &OFFERED);
    let below = |view: &FakeView<Views>| {
        let row = part(view, |p| match p {
            Part::Row(r) if r.title == "4rtofl/app" && r.press.is_none() && r.subtitle.is_none() => Some(r.clone()),
            _ => None,
        });
        let row = row.expect("the row of a chosen repository");
        (row.trailing.len(), row.children.len())
    };
    assert_eq!(below(&wide), (1, 0));
    let narrow = show(&host, "page-panel", "repos", &[], true);
    assert_eq!(below(&narrow), (1, 1));
    assert_eq!(plugins_of(&narrow, "4rtofl/app").0, plugins_of(&wide, "4rtofl/app").0);
}

#[test]
fn the_panels_say_so_without_a_working_server_that_runs_the_kanban() {
    let (host, _) = desks(&[]);
    let said = |id: &str| page(&panel(&host, id, &[]));
    assert_eq!(
        said("repos"),
        ["カンバンの daemon の部分が動く working server がつながると選べます。"]
    );
    assert_eq!(
        said("plugin"),
        ["カンバンの daemon の部分が動く working server がつながると、プラグインを作れます。"]
    );
    let board = open(&host);
    let tree = board.render();
    let opens = tree
        .header
        .unwrap()
        .actions
        .into_iter()
        .map(|n| match &tree.nodes[n as usize].part {
            Part::Button(b) => (b.label.clone(), b.disabled),
            _ => panic!("a button"),
        });
    assert_eq!(
        opens.collect::<Vec<_>>(),
        [("表示するリポジトリ".into(), true), ("プラグインを作る".into(), true)]
    );
    assert!(page(&board)[1].ends_with(
        "選べる working server がありません。カンバンの daemon の部分が動く working server がつながると選べます。"
    ));
}

// ---- 「プラグインを作る」: a plugin there is ----

fn problem(plugin: &str, error: &str) -> Problem {
    Problem {
        plugin: Some(plugin.into()),
        file: Some(format!("{plugin}/index.ts")),
        line: Some(12),
        error: error.into(),
    }
}

const FLOW: [(&str, &str); 2] = [("server", "m1"), ("plugin", "flow")];

/// The panel at the board plugin flow of m1.
fn flow(desk: &Desk) -> (FakeHost, Daemons, FakeView<Views>) {
    let (host, daemons) = desks(&[("m1", desk)]);
    let view = panel(&host, "plugin", &FLOW);
    (host, daemons, view)
}

/// The box of the panel itself: what it says at first, and what sends it.
fn own_box(view: &FakeView<Views>) -> Option<(String, String)> {
    let text = part(view, |p| match p {
        Part::Field(f) if f.name == "text" => Some(f.value.clone()),
        _ => None,
    })?;
    let submit = part(view, |p| match p {
        Part::Form(f) => Some(f.submits[0].action.clone()),
        _ => None,
    });
    Some((text, submit.unwrap()))
}

fn sending(view: &FakeView<Views>, fields: Vec<(&str, FieldValue)>) -> UiEvent {
    let (_, submit) = own_box(view).expect("a box");
    UiEvent {
        value: EventValue::Form(fields.into_iter().map(|(n, v)| (n.into(), v)).collect()),
        ..action(submit)
    }
}

fn message(view: &FakeView<Views>, text: &str) -> UiEvent {
    sending(view, vec![("text", FieldValue::Text(text.into()))])
}

/// The sessions whose transcript and whose chat box of Gasho's show.
fn conversation(view: &FakeView<Views>) -> (Option<String>, Option<String>) {
    let transcript = part(view, |p| match p {
        Part::Transcript(t) => Some(t.session_id.clone()),
        _ => None,
    });
    let input = part(view, |p| match p {
        Part::MessageInput(i) => Some(i.session.session_id.clone()),
        _ => None,
    });
    (transcript, input)
}

fn picked(view: &FakeView<Views>) -> (Value, Vec<String>) {
    let of = |p: &Part| match p {
        Part::Select(s) if s.name == "plugin" => {
            let labels = s.options.iter().map(|o| o.label.clone()).collect();
            Some((serde_json::from_str(&s.value).unwrap(), labels))
        }
        _ => None,
    };
    part(view, of).expect("a select")
}

#[test]
fn the_conversation_of_a_board_plugin_s_session_fills_the_panel_with_gasho_s_own_chat_box() {
    let (host, _, view) = flow(&with_chat(
        desk(&["flow"], Some("flow")),
        "flow",
        "chat",
        ChatState::Listed,
    ));
    host.sessions(&[session("m1", "chat", "chat", NOW)]);
    assert_eq!(conversation(&view), (Some("chat".into()), Some("chat".into())));
    assert!(view.render().fill && own_box(&view).is_none());
    assert!(says(&view, "使っている repo：4rtofl/app"));

    // A message sent from there has the board wait, before the work shows.
    let sent = part(&view, |p| match p {
        Part::MessageInput(i) => i.on_sent.clone(),
        _ => None,
    });
    view.handle(action(sent.unwrap())).unwrap();
    host.run_tasks();
    assert_eq!(asked(&host, "hold"), [json!({ "plugin": "flow", "on": true })]);

    // After /clear it goes on under another id.
    let mut next = session("m1", "next", "chat", NOW);
    next.previous_ids = vec!["chat".into()];
    host.sessions(&[next]);
    Kanban::changed("sessions".into(), None);
    assert_eq!(conversation(&view), (Some("next".into()), Some("next".into())));
    assert_eq!(calls(&host, "open"), 0);
}

#[test]
fn a_link_to_the_panel_shows_what_it_was_made_at() {
    let one = desk(&["example", "mine"], Some("mine"));
    let (host, _) = desks(&[("m1", &one), ("m2", &one)]);
    let at = |params: &[(&str, &str)]| {
        let view = panel(&host, "plugin", params);
        (picked(&view), own_box(&view).is_some())
    };
    let ((chosen, all), _) = at(&[("server", "m2"), ("plugin", "example")]);
    assert_eq!(chosen, json!({ "server": "m2", "plugin": "example" }));
    assert_eq!(
        all,
        [
            "m1-name · example",
            "m1-name · mine",
            "m2-name · example",
            "m2-name · mine",
            "新しく作る"
        ]
    );
    let ((chosen, _), _) = at(&[("server", "m2"), ("new", "1")]);
    assert_eq!(chosen, json!({ "server": "m2", "plugin": null }));
    // Without params: the plugin the first repository uses.
    let ((chosen, _), _) = at(&[]);
    assert_eq!(chosen, json!({ "server": "m1", "plugin": "mine" }));

    // What is picked goes in the params.
    let view = panel(&host, "plugin", &FLOW);
    let change = part(&view, |p| match p {
        Part::Select(s) => s.on_change.clone(),
        _ => None,
    });
    view.handle(UiEvent {
        value: EventValue::Text(json!({ "server": "m2", "plugin": "mine" }).to_string()),
        ..action(change.unwrap())
    })
    .unwrap();
    assert_eq!(
        params(&view),
        [("server".into(), "m2".into()), ("plugin".into(), "mine".into())]
    );
    view.handle(button(&view, "新しく作る")).unwrap();
    assert_eq!(
        params(&view),
        [("server".into(), "m1".into()), ("new".into(), "1".into())]
    );
}

#[test]
fn before_one_is_picked_a_plugin_that_is_not_the_sample_shows_or_a_new_one() {
    let (host, _) = desks(&[
        ("m1", &desk(&["example", "mine"], None)),
        ("m2", &desk(&["example"], None)),
    ]);
    let first = picked(&panel(&host, "plugin", &[])).0;
    assert_eq!(first, json!({ "server": "m1", "plugin": "mine" }));
    host.working_servers(&[working_server("m2")]);
    let first = picked(&panel(&host, "plugin", &[])).0;
    assert_eq!(first, json!({ "server": "m2", "plugin": null }));
}

#[test]
fn the_first_message_to_a_plugin_begins_its_conversation() {
    let (host, daemons, view) = flow(&desk(&["flow"], Some("flow")));
    assert_eq!(own_box(&view).unwrap().0, "");
    assert_eq!(
        wait(&host, &view, message(&view, " ")).unwrap_err().message(),
        "頼むことを書いてください。"
    );
    daemons.desk(
        "m1",
        &with_chat(desk(&["flow"], Some("flow")), "flow", "launched", ChatState::Listed),
    );
    wait(&host, &view, message(&view, "CI を見る")).unwrap();
    let told = asked(&host, "tell");
    assert_eq!(
        (told.len(), &told[0]["plugin"], &told[0]["trust"]),
        (1, &json!("flow"), &json!(false))
    );
    let text = told[0]["text"].as_str().unwrap();
    assert!(text.contains("「flow」について頼みます。") && text.ends_with("\n\nCI を見る"));
    assert_eq!(summaries(&host, "tell"), ["カンバン用のプラグイン flow の会話に送る"]);
    // The conversation takes the box's place once Gasho lists its session.
    host.sessions(&[session("m1", "launched", "launched", NOW)]);
    assert_eq!(conversation(&view), (Some("launched".into()), Some("launched".into())));
}

#[test]
fn what_was_pressed_before_another_plugin_showed_is_done_to_the_one_it_was_pressed_for() {
    let mut now = desk(&["flow", "other"], None);
    now = with_chat(now, "flow", "c1", ChatState::Listed);
    let (host, daemons, view) = flow(&now);
    host.sessions(&[session("m1", "c1", "c1", NOW)]);
    let forget = button(&view, "新しい会話");
    let other =
        |c: &mut ViewContext| c.params = vec![("server".into(), "m1".into()), ("plugin".into(), "other".into())];
    view.change(other);
    let to_other = message(&view, "CI を見る");
    daemons.give("m1", "forget", Ok(json!({})));
    wait(&host, &view, forget).unwrap();
    assert_eq!(asked(&host, "forget")[0]["plugin"], "flow");

    view.change(|c| c.params = FLOW.iter().map(|(n, v)| ((*n).into(), (*v).into())).collect());
    view.render();
    wait(&host, &view, to_other).unwrap();
    let told = asked(&host, "tell");
    assert_eq!((told.len(), &told[0]["plugin"]), (1, &json!("other")));
}

#[test]
fn the_box_stays_while_its_message_is_sent_and_says_why_it_was_not() {
    let (host, daemons, view) = flow(&desk(&["flow"], None));
    host.answers_after(3 * SECOND);
    let doing = view.start(message(&view, "CI を見る"));
    host.advance(SECOND);
    assert!(says(&view, "セッションを起動しています…"));
    assert_eq!(own_box(&view).unwrap().0, "");
    // Sent, and what the panel shows is read again before the box goes.
    host.sessions(&[session("m1", "launched", "launched", NOW)]);
    daemons.desk(
        "m1",
        &with_chat(desk(&["flow"], None), "flow", "launched", ChatState::Listed),
    );
    host.advance(4 * SECOND);
    assert!(!doing.is_done() && own_box(&view).is_some());
    host.advance(10 * SECOND);
    assert_eq!(doing.take(), Some(Ok(())));
    assert!(own_box(&view).is_none());
    drop(view);

    let (view, why) = (
        panel(&host, "plugin", &[("server", "m1"), ("plugin", "other")]),
        "送れませんでした。",
    );
    host.advance(3 * SECOND);
    daemons.give("m1", "tell", Err(why.into()));
    let doing = view.start(message(&view, "CI を見る"));
    host.advance(10 * SECOND);
    // The form keeps what is in it, and shows why.
    assert_eq!(doing.take().unwrap().unwrap_err().message(), why);
    assert!(own_box(&view).is_some() && !says(&view, why));
}

#[test]
fn a_message_that_takes_longer_than_the_form_waits_is_given_back_when_it_fails() {
    let (host, daemons, view) = flow(&desk(&["flow"], None));
    host.answers_after(60 * SECOND);
    daemons.give("m1", "tell", Err("起動しませんでした。".into()));
    let doing = view.start(message(&view, "CI を見る"));
    host.advance(51 * SECOND);
    assert_eq!(doing.take(), Some(Ok(())));
    assert!(own_box(&view).is_none() && says(&view, "セッションを起動しています…"));
    host.advance(120 * SECOND);
    assert_eq!(told(&view), ["起動しませんでした。"]);
    assert_eq!(own_box(&view).unwrap().0, "CI を見る");
}

#[test]
fn a_draft_kept_on_the_device_shows_in_its_box_over_a_conversation_there_is() {
    let now = with_chat(desk(&["flow"], None), "flow", "chat", ChatState::Listed);
    let (host, _, view) = flow(&now);
    host.sessions(&[session("m1", "chat", "chat", NOW)]);
    view.change(|c| c.drafts = vec!["say m1 flow".into()]);
    assert_eq!(conversation(&view), (Some("chat".into()), None));
    let tree = view.render();
    let Part::Field(field) = &tree.nodes[node_of(&tree, "say m1 flow") as usize].part else {
        panic!("a field")
    };
    assert!(field.keep_draft);
}

#[test]
fn a_conversation_whose_session_ended_is_opened_again_once_and_the_person_can_ask_again() {
    let (host, daemons) = desks(&[("m1", &with_chat(desk(&["flow"], None), "flow", "old", ChatState::Gone))]);
    daemons.give("m1", "open", Err("claude が見つかりません".into()));
    let view = panel(&host, "plugin", &FLOW);
    assert!(says(&view, "会話を続きから開いています…"));
    host.run_tasks();
    assert_eq!(asked(&host, "open"), [json!({ "plugin": "flow" })]);
    assert_eq!(
        told(&view),
        ["前の会話を、続きから開けませんでした。 | claude が見つかりません"]
    );
    // Neither again by itself, nor for another view.
    let other = panel(&host, "plugin", &FLOW);
    other.render();
    host.advance(30 * SECOND);
    assert_eq!(calls(&host, "open"), 1);

    daemons.give("m1", "open", Ok(json!({ "sessionId": "resumed" })));
    daemons.desk(
        "m1",
        &with_chat(desk(&["flow"], None), "flow", "resumed", ChatState::Listed),
    );
    host.sessions(&[session("m1", "resumed", "resumed", NOW)]);
    view.handle(button(&view, "もう一度開く")).unwrap();
    host.run_tasks();
    assert_eq!(calls(&host, "open"), 2);
    assert_eq!(conversation(&view).0.as_deref(), Some("resumed"));

    // 「新しい会話」.
    daemons.desk("m1", &desk(&["flow"], None));
    wait(&host, &view, button(&view, "新しい会話")).unwrap();
    assert_eq!(asked(&host, "forget"), [json!({ "plugin": "flow" })]);
    assert!(conversation(&view) == (None, None) && own_box(&view).is_some());
    assert_eq!(calls(&host, "open"), 2);
}

#[test]
fn a_conversation_that_ended_again_after_it_was_opened_waits_for_the_person() {
    let gone = with_chat(desk(&["flow"], None), "flow", "old", ChatState::Gone);
    let (host, daemons) = desks(&[("m1", &gone)]);
    daemons.give("m1", "open", Ok(json!({ "sessionId": "old" })));
    let view = panel(&host, "plugin", &FLOW);
    view.render();
    host.run_tasks();
    assert_eq!(calls(&host, "open"), 1);
    assert_eq!(told(&view), ["会話のセッションが終わりました。 | "]);
    view.handle(button(&view, "もう一度開く")).unwrap();
    host.run_tasks();
    assert_eq!(calls(&host, "open"), 2);
}

#[test]
fn a_panel_no_one_sees_opens_no_conversation() {
    let (host, _) = desks(&[("m1", &with_chat(desk(&["flow"], None), "flow", "old", ChatState::Gone))]);
    let view = host.view::<Views>(ViewContext {
        slot: "page-panel".into(),
        id: "plugin".into(),
        params: FLOW.iter().map(|(n, v)| ((*n).into(), (*v).into())).collect(),
        ..ViewContext::default()
    });
    host.run_tasks();
    view.change(|c| c.app.visible = false);
    view.render();
    host.run_tasks();
    assert_eq!(calls(&host, "open"), 0);
}

#[test]
fn a_session_that_gasho_never_listed_says_why_instead_of_being_opened_again() {
    let (host, _, view) = flow(&with_chat(desk(&["flow"], None), "flow", "s9", ChatState::Unlisted));
    assert!(
        page(&view)
            .iter()
            .any(|t| t.starts_with("このセッションは Gasho の一覧に出ていないので、会話を出せません。"))
    );
    host.run_tasks();
    assert_eq!(calls(&host, "open"), 0);
}

#[test]
fn a_folder_that_is_not_trusted_is_asked_about_and_what_was_written_comes_back_on_a_no() {
    let (host, daemons, view) = flow(&desk(&["flow"], None));
    daemons.give("m1", "tell", Ok(json!({ "needsTrust": ["hook を動かします"] })));
    wait(&host, &view, message(&view, "CI を見る")).unwrap();
    let (tree, at) = dialog(&view).unwrap();
    let said = said(&tree, at);
    assert_eq!(said[0], "このフォルダーを信頼しますか");
    assert!(said.contains(&DIR.into()) && said.contains(&"・hook を動かします".into()));
    view.handle(press_in(&tree, at, "やめる")).unwrap();
    host.run_tasks();
    assert!(dialog(&view).is_none());
    assert_eq!(own_box(&view).unwrap().0, "CI を見る");
    // The board waits for nothing.
    assert_eq!(asked(&host, "hold"), [json!({ "plugin": "flow", "on": false })]);

    wait(&host, &view, message(&view, "CI を見る")).unwrap();
    let (tree, at) = dialog(&view).unwrap();
    daemons.give("m1", "tell", Ok(json!({ "sessionId": "launched" })));
    view.handle(press_in(&tree, at, "信頼して起動する")).unwrap();
    host.run_tasks();
    let told = asked(&host, "tell");
    assert_eq!(
        (told.len(), &told[2]["trust"], &told[2]["text"]),
        (3, &json!(true), &told[1]["text"])
    );
    assert!(dialog(&view).is_none());
}

#[test]
fn a_panel_at_a_working_server_that_is_offline_says_so() {
    let (host, _, view) = flow(&desk(&["flow"], None));
    let mut gone = working_server("m1");
    gone.online = false;
    host.working_servers(&[gone]);
    Kanban::changed("machines".into(), None);
    assert_eq!(host.invalidated().last().unwrap(), view.instance());
    assert_eq!(
        page(&view),
        ["m1-name はオフラインです。つながると、続きから会話できます。"]
    );
}

// ---- 「プラグインを作る」: a new one ----

const NEW: [(&str, &str); 2] = [("server", "m1"), ("new", "1")];

fn change(view: &FakeView<Views>, label: &str, value: EventValue) {
    let on_change = part(view, |p| match p {
        Part::Field(f) if f.label == label => f.on_change.clone(),
        Part::Checkbox(c) if c.label == label => c.on_change.clone(),
        _ => None,
    });
    let on_change = on_change.unwrap_or_else(|| panic!("no {label}"));
    view.handle(UiEvent {
        value,
        ..action(on_change)
    })
    .unwrap();
}

fn request(view: &FakeView<Views>, name: &str, text: &str) -> UiEvent {
    let fields = vec![
        ("name", FieldValue::Text(name.into())),
        ("use /work/app", FieldValue::Flag(true)),
        ("sample", FieldValue::Flag(true)),
        ("text", FieldValue::Text(text.into())),
    ];
    sending(view, fields)
}

fn made(view: &FakeView<Views>, plugin: &str) {
    let to = [("server".to_owned(), "m1".to_owned()), ("plugin".into(), plugin.into())];
    assert_eq!(params(view), to);
    view.change(|c| c.params = to.to_vec());
}

#[test]
fn a_new_board_plugin_is_made_for_the_repositories_chosen_and_its_conversation_begins() {
    let (host, daemons) = desks(&[("m1", &desk(&["example"], None))]);
    daemons.give("m1", "make", Ok(json!({ "repos": ["4rtofl/app"] })));
    let view = panel(&host, "plugin", &NEW);
    change(&view, "名前", EventValue::Text("ci-flow".into()));
    change(&view, "4rtofl/app", EventValue::Flag(true));
    let hint = || {
        part(&view, |p| match p {
            Part::Field(f) if f.name == "text" => f.hint.clone(),
            _ => None,
        })
    };
    assert_eq!(hint().unwrap(), "送ると ci-flow を作り、app で使います");
    change(&view, "4rtofl/app", EventValue::Flag(false));
    assert_eq!(hint().unwrap(), "送ると ci-flow を作ります");
    // Enter in the name's field sends nothing.
    let submit_on = part(&view, |p| match p {
        Part::Form(f) => Some(f.submit_on),
        _ => None,
    });
    assert_eq!(submit_on, Some(SubmitOn::ModEnter));

    // One of the requests offered goes in the box.
    let tree = view.render();
    let idea = "CI が落ちている PR のカードを「自分の番」に置く";
    let press = tree.nodes.iter().find_map(|n| match &n.part {
        Part::Row(r) if r.title == idea => r.press.clone(),
        _ => None,
    });
    let Some(Press::Action(press)) = press else {
        panic!("a row")
    };
    view.handle(action(press)).unwrap();
    assert_eq!(own_box(&view).unwrap().0, idea);

    host.answers_after(2 * SECOND);
    let doing = view.start(request(&view, "ci-flow", idea));
    host.advance(SECOND);
    assert!(says(&view, "ci-flow を作っています…"));
    host.advance(SECOND);
    assert_eq!(doing.take(), Some(Ok(())));
    assert_eq!(
        asked(&host, "make"),
        [json!({ "name": "ci-flow", "sample": true, "repos": ["/work/app"] })]
    );
    made(&view, "ci-flow");
    // Its conversation begins by itself.
    assert!(own_box(&view).is_none() && says(&view, "セッションを起動しています…"));
    host.advance(10 * SECOND);
    let told = asked(&host, "tell");
    let text = told[0]["text"].as_str().unwrap();
    assert!(text.contains("ci-flow/ に、カンバン用のプラグイン「ci-flow」を作ってください。"));
    assert!(text.contains("見本（example/）を写してあります。") && text.contains("4rtofl/app のカードに使います。"));
    assert!(text.ends_with(idea));

    // Another starts with nothing written.
    let before = own_key(&panel(&host, "plugin", &NEW));
    view.change(|c| c.params = NEW.iter().map(|(n, v)| ((*n).into(), (*v).into())).collect());
    assert_eq!(own_box(&view).unwrap().0, "");
    assert_ne!(own_key(&view), before);
}

#[test]
fn a_name_that_cannot_be_taken_is_not_said_to_be_made() {
    let desk = with_chat(desk(&["example"], None), "gone", "old", ChatState::Gone);
    let (host, _) = desks(&[("m1", &desk)]);
    let view = panel(&host, "plugin", &NEW);
    for (name, made) in [
        ("my flow", false),
        ("example", false),
        ("gone", false),
        ("-x", false),
        ("", false),
        ("x", true),
    ] {
        change(&view, "名前", EventValue::Text(name.into()));
        let hint = part(&view, |p| match p {
            Part::Field(f) if f.name == "text" => Some(f.hint.clone()),
            _ => None,
        });
        assert_eq!(hint.unwrap().is_some(), made, "{name}");
    }
}

#[test]
fn what_is_chosen_for_a_new_plugin_is_there_again_when_the_panel_opens_again() {
    let (host, daemons) = desks(&[("m1", &desk(&["example"], None)), ("m2", &desk(&[], None))]);
    daemons.give("m1", "make", Ok(json!({ "repos": [] })));
    let chosen = |view: &FakeView<Views>| {
        let checked = |label: &str| {
            part(view, |p| match p {
                Part::Checkbox(c) if c.label == label => Some(c.checked),
                _ => None,
            })
        };
        let hint = part(view, |p| match p {
            Part::Field(f) if f.name == "text" => f.hint.clone(),
            _ => None,
        });
        (
            checked("4rtofl/app").unwrap(),
            checked("見本（example）を写して始める").unwrap(),
            own_box(view).unwrap().0,
            hint,
        )
    };
    let view = panel(&host, "plugin", &NEW);
    let idea = "CI が落ちている PR のカードを「自分の番」に置く";
    change(&view, "名前", EventValue::Text("ci".into()));
    change(&view, "4rtofl/app", EventValue::Flag(true));
    change(&view, "見本（example）を写して始める", EventValue::Flag(false));
    let tree = view.render();
    let press = tree.nodes.iter().find_map(|n| match &n.part {
        Part::Row(r) if r.title == idea => r.press.clone(),
        _ => None,
    });
    let Some(Press::Action(press)) = press else {
        panic!("a row")
    };
    view.handle(action(press)).unwrap();
    let (written, key) = (chosen(&view), own_key(&view));
    let hint = Some("送ると ci を作り、app で使います".into());
    assert_eq!(written, (true, false, idea.into(), hint));
    drop(view);

    let again = panel(&host, "plugin", &NEW);
    assert_eq!((chosen(&again), own_key(&again)), (written, key.clone()));
    // Another working server's is its own.
    let other = panel(&host, "plugin", &[("server", "m2"), ("new", "1")]);
    let nothing = (false, true, String::new(), None);
    assert_eq!(chosen(&other), nothing);

    // Once it is made, the next starts with nothing, in a box of its own.
    wait(&host, &again, request(&again, "ci", idea)).unwrap();
    drop(again);
    let next = panel(&host, "plugin", &NEW);
    assert_eq!(chosen(&next), nothing);
    assert_ne!(own_key(&next), key);
}

/// The key a device keeps what is written in the box by.
fn own_key(view: &FakeView<Views>) -> Option<String> {
    let tree = view.render();
    let at = tree
        .nodes
        .iter()
        .find(|n| matches!(&n.part, Part::Field(f) if f.name == "text"));
    at.unwrap().key.clone()
}

#[test]
fn a_new_plugin_whose_folder_cannot_be_made_stays_as_it_was_written() {
    let (host, daemons) = desks(&[("m1", &desk(&["example"], None))]);
    daemons.give("m1", "make", Err("ci-flow を作れませんでした：EACCES".into()));
    let view = panel(&host, "plugin", &NEW);
    change(&view, "見本（example）を写して始める", EventValue::Flag(false));
    let before = own_key(&view);
    let failed = wait(&host, &view, request(&view, "ci-flow", "CI を見る")).unwrap_err();
    assert_eq!(failed.message(), "ci-flow を作れませんでした：EACCES");
    assert_eq!((own_key(&view), calls(&host, "tell")), (before, 0));
    let sample = part(&view, |p| match p {
        Part::Checkbox(c) if c.name == "sample" => Some(c.checked),
        _ => None,
    });
    assert_eq!(sample, Some(false));
}

#[test]
fn a_first_message_that_did_not_go_is_in_the_new_plugin_s_box_and_goes_again_as_it_was() {
    let (host, daemons) = desks(&[("m1", &desk(&["example"], None))]);
    daemons.give(
        "m1",
        "make",
        Ok(json!({ "repos": ["4rtofl/app"], "warning": "見本を写せませんでした。" })),
    );
    daemons.give("m1", "tell", Err("claude が見つかりません".into()));
    let view = panel(&host, "plugin", &NEW);
    let sent = view.start(request(&view, "ci-flow", "CI を見る"));
    host.run_tasks();
    assert_eq!(sent.take(), Some(Ok(())));
    made(&view, "ci-flow");
    assert_eq!(told(&view), ["claude が見つかりません"]);
    assert!(says(&view, "見本を写せませんでした。"));
    assert_eq!(own_box(&view).unwrap().0, "CI を見る");

    daemons.give("m1", "tell", Ok(json!({ "sessionId": "launched" })));
    wait(&host, &view, message(&view, "CI を見る")).unwrap();
    let told_it = asked(&host, "tell");
    assert_eq!((told_it.len(), calls(&host, "make")), (2, 1));
    assert_eq!(told_it[0]["text"], told_it[1]["text"]);
    // The next one is about a plugin there is.
    wait(&host, &view, message(&view, "Draft も見る")).unwrap();
    assert!(
        asked(&host, "tell")[2]["text"]
            .as_str()
            .unwrap()
            .contains("「ci-flow」について頼みます。")
    );
}

// ---- the board, while and after Claude works ----

#[test]
fn the_board_says_that_its_columns_wait_for_the_work_and_opens_its_conversation() {
    let works = Cards {
        working: Some("flow".into()),
        ..board(vec![card("a", Column::Mine)])
    };
    let (host, daemons, view) = shown(works);
    let waits = "flow を Claude が書き換えているので、カードの列は、作業が終わると描き直します。";
    assert!(says(&view, waits));
    let opens = part(&view, |p| match p {
        Part::Button(b) if b.label == "会話を開く" => Some(b.press.clone()),
        _ => None,
    });
    assert_eq!(
        opens,
        Some(Press::Open(
            Target::panel("plugin").param("server", "m1").param("plugin", "flow")
        ))
    );
    daemons.board("m1", &board(vec![card("a", Column::Mine)]));
    host.advance(60 * SECOND);
    assert!(!says(&view, waits));
}

#[test]
fn the_board_tells_once_what_claude_s_work_on_a_board_plugin_moved() {
    let flow = |column, version: &str, working: Option<&str>, at: u64| Cards {
        version: version.into(),
        working: working.map(Into::into),
        updated_at: Some(NOW + at),
        ..board(vec![card("a", column)])
    };
    let (host, daemons, view) = shown(flow(Column::Mine, "v1", Some("flow"), 0));
    // Work that saved nothing is not told.
    daemons.board("m1", &flow(Column::Mine, "v1", None, 1));
    host.advance(60 * SECOND);
    assert!(told(&view).is_empty());
    daemons.board("m1", &flow(Column::Mine, "v1", Some("flow"), 2));
    host.advance(60 * SECOND);
    assert!(told(&view).is_empty());

    daemons.board("m1", &flow(Column::Review, "v2", None, 2));
    host.advance(5 * SECOND);
    assert_eq!(
        told(&view),
        ["flow を読み込み直しました。1 枚のカードの列が変わりました。"]
    );
    assert!(card_says(&view, "a").contains(&"自分の番から".into()));
    // A reading that moves nothing leaves it; one that moves a card takes its place.
    daemons.board("m1", &flow(Column::Review, "v2", None, 3));
    host.advance(60 * SECOND);
    assert_eq!(
        told(&view),
        ["flow を読み込み直しました。1 枚のカードの列が変わりました。"]
    );
    daemons.board("m1", &flow(Column::Mine, "v2", None, 4));
    host.advance(60 * SECOND);
    assert_eq!(told(&view), ["1 枚のカードの列が変わりました。"]);

    // Work that moved nothing is told too.
    daemons.board("m1", &flow(Column::Mine, "v2", Some("flow"), 5));
    host.advance(60 * SECOND);
    daemons.board("m1", &flow(Column::Mine, "v3", None, 5));
    host.advance(5 * SECOND);
    assert_eq!(
        told(&view),
        ["flow を読み込み直しました。列が変わったカードはありません。"]
    );
}

#[test]
fn the_panel_says_that_the_board_waits_and_on_a_narrow_screen_which_cards_moved() {
    let one = |column, version: &str, working: Option<&str>| Cards {
        version: version.into(),
        working: working.map(Into::into),
        ..board(vec![card("a", column)])
    };
    let working = Desk {
        working: Some("flow".into()),
        ..with_chat(desk(&["flow"], Some("flow")), "flow", "chat", ChatState::Listed)
    };
    let (host, daemons) = hub(&[("m1", one(Column::Mine, "v1", Some("flow")))]);
    daemons.desk("m1", &working);
    host.sessions(&[session("m1", "chat", "chat", NOW)]);
    let view = show(&host, "page-panel", "plugin", &FLOW, true);
    let waits = "作業が終わったら、ボードを描き直します";
    assert!(says(&view, waits));
    assert!(told(&view).is_empty());

    daemons.board("m1", &one(Column::Review, "v2", None));
    daemons.desk(
        "m1",
        &Desk {
            version: "v2".into(),
            working: None,
            ..working
        },
    );
    host.advance(5 * SECOND);
    assert!(!says(&view, waits));
    assert_eq!(told(&view), ["列が変わったカード 1 枚 | a → レビュー待ち"]);
    view.handle(button(&view, "ボードで見る")).unwrap();
    assert!(closed(&view));
    // Beside the board, the board itself shows them.
    assert!(told(&panel(&host, "plugin", &FLOW)).is_empty());
}

#[test]
fn what_keeps_a_board_plugin_from_loading_is_sent_to_its_conversation_to_be_mended() {
    let broken = |problems: Vec<Problem>| Cards {
        problems,
        ..board(Vec::new())
    };
    let one = problem("flow", "state を export していません。");
    let (host, daemons, view) = shown(broken(vec![one.clone()]));
    daemons.give("m1", "tell", Ok(json!({ "sessionId": "launched" })));
    view.handle(button(&view, "Claude に直してもらう")).unwrap();
    host.run_tasks();
    assert_eq!(
        params(&view),
        [("server".into(), "m1".into()), ("plugin".into(), "flow".into())]
    );
    let told = asked(&host, "tell");
    let text = told[0]["text"].as_str().unwrap();
    assert!(text.contains("カンバン用のプラグイン「flow」を、カンバンが読み込めません。"));
    assert!(text.ends_with("- flow/index.ts:12：state を export していません。"));

    // Several: each has its own button, and its own problems are sent.
    let other = problem("other", "書きかけです。");
    daemons.board("m1", &broken(vec![one, other, problem("other", "もう 1 つです。")]));
    host.advance(60 * SECOND);
    let tree = view.render();
    let ask = |b: &(String, Press, bool)| b.0 == "Claude に直してもらう";
    let all: Vec<_> = buttons(&tree, root(&tree)).into_iter().filter(ask).collect();
    assert_eq!(all.len(), 2);
    let Press::Action(second) = &all[1].1 else {
        panic!("an action")
    };
    view.handle(action(second.clone())).unwrap();
    host.run_tasks();
    let text = asked(&host, "tell")[1]["text"].as_str().unwrap().to_owned();
    assert!(text.ends_with("- other/index.ts:12：書きかけです。\n- other/index.ts:12：もう 1 つです。"));
}
