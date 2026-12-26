// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The form of a new meeting.

use gasho_plugin::PluginError;
use gasho_plugin::hub::HubPlugin;
use gasho_plugin::tree::{Direction, Part, Press, Select, Target, WitTree};
use gasho_plugin::view::ScreenAction;
use gasho_plugin_conversession::ConversessionHub;
use serde_json::{Value, json};

use crate::common::*;

/// The participants as they are named.
fn names(tree: &WitTree) -> Vec<&str> {
    let shown = parts(tree).into_iter();
    shown
        .filter_map(|p| match p {
            Part::Badge(b) => Some(&*b.label),
            _ => None,
        })
        .collect()
}

/// What a select has picked, and the options of it.
fn picked<'t>(tree: &'t WitTree, label: &str) -> (&'t str, Vec<&'t str>) {
    let (_, select) = select(tree, label);
    (&select.value, options(select))
}

const NOTE: &str = "Antigravity を議事録担当に選んだ場合、";

#[test]
fn it_starts_with_claude_code_and_codex_haiku_as_the_router_and_opus_for_the_minutes() {
    let (host, _) = new_host(&[studio()]);
    let page = page(&host, &[("new", "1")]);
    let tree = page.render();
    assert_eq!(names(&tree), ["◆ Opus", "● GPT-5.4"]);
    let models = vec!["Opus 5.5", "Sonnet 5.5", "Haiku 5.5", "GPT-5.4"];
    assert_eq!(
        picked(&tree, "参加 AI 1（Opus）のモデル"),
        ("claude:opus", models.clone())
    );
    assert_eq!(picked(&tree, "参加 AI 1（Opus）のエフォート").0, "medium");
    assert_eq!(picked(&tree, "ルーターのモデル"), ("claude:haiku", models.clone()));
    assert_eq!(picked(&tree, "ルーターのエフォート").0, "low");
    let minutes = [models, vec!["Gemini 3"]].concat();
    assert_eq!(picked(&tree, "議事録担当のモデル"), ("claude:opus", minutes));
    assert_eq!(picked(&tree, "議事録担当のエフォート").0, "high");
    assert_eq!(
        (&*field(&tree, "minutes").value, &*field(&tree, "turns").value),
        ("15", "80")
    );
    let topic = field(&tree, "topic");
    assert_eq!(
        (topic.max_length, topic.hint.as_deref()),
        (Some(4000), Some("0 / 4,000"))
    );
    let head = tree.header.as_ref().unwrap();
    assert_eq!(head.actions.len(), 2);
    assert!(
        tree.nodes
            .iter()
            .any(|n| matches!(&n.part, Part::Text(t) if t.text == "studio で動きます"))
    );
    assert!(calls(&host, "models").is_empty());
}

#[test]
fn the_efforts_are_those_of_the_model_and_the_same_model_twice_has_a_number() {
    let (host, _) = new_host(&[studio()]);
    let page = page(&host, &[("new", "1")]);
    pick(&page, "参加 AI 1（Opus）のエフォート", "max");
    pick(&page, "参加 AI 1（Opus）のモデル", "Haiku 5.5");
    let tree = page.render();
    // Haiku has no "max".
    let efforts = vec!["low", "medium", "high"];
    assert_eq!(picked(&tree, "参加 AI 1（Haiku）のエフォート"), ("low", efforts));
    pick(&page, "参加 AI 1（Haiku）のエフォート", "high");
    pick(&page, "参加 AI 1（Haiku）のモデル", "GPT-5.4");
    let tree = page.render();
    assert_eq!(names(&tree), ["◆ GPT-5.4", "● GPT-5.4 2"]);
    let efforts = vec!["low", "medium", "high", "xhigh"];
    assert_eq!(picked(&tree, "参加 AI 1（GPT-5.4）のエフォート"), ("high", efforts));
}

#[test]
fn from_two_to_five_ais_take_part() {
    let (host, _) = new_host(&[studio()]);
    let page = page(&host, &[("new", "1")]);
    assert!(button(&page.render(), "Opus を外す").disabled);
    for _ in 0..3 {
        press(&page, "AI を追加");
    }
    let tree = page.render();
    assert_eq!(
        names(&tree),
        ["◆ Opus", "● GPT-5.4", "▲ Haiku", "■ GPT-5.4 2", "★ Opus 2"]
    );
    assert!(button(&tree, "AI を追加").disabled);
    pick(&page, "参加 AI 3（Haiku）のエフォート", "high");
    press(&page, "GPT-5.4 を外す");
    let tree = page.render();
    assert_eq!(names(&tree), ["◆ Opus", "● Haiku", "▲ GPT-5.4", "■ Opus 2"]);
    // The others keep what was picked for them.
    assert_eq!(picked(&tree, "参加 AI 2（Haiku）のエフォート").0, "high");
}

#[test]
fn an_ai_that_cannot_be_used_there_says_why_and_cannot_be_picked() {
    let mut without = studio();
    without.agents.remove(2);
    without.agents[1].status = "loginRequired".into();
    let (host, _) = new_host(&[without]);
    let page = page(&host, &[("new", "1")]);
    let tree = page.render();
    assert_eq!(names(&tree), ["◆ Opus", "● Sonnet"]);
    let missing = |label: &str| -> Vec<_> {
        let (_, select) = select(&tree, label);
        let disabled = select.options.iter().filter(|o| o.disabled);
        disabled.map(|o| (o.label.clone(), o.hint.clone().unwrap())).collect()
    };
    let codex = ("Codex".to_owned(), "ログインが要ります。".to_owned());
    let agy = (
        "Antigravity".to_owned(),
        "この working server に入っていません。".to_owned(),
    );
    assert_eq!(missing("参加 AI 1（Opus）のモデル"), std::slice::from_ref(&codex));
    assert_eq!(missing("ルーターのモデル"), std::slice::from_ref(&codex));
    assert_eq!(missing("議事録担当のモデル"), [codex, agy]);
    assert!(
        calls(&host, "models").is_empty(),
        "Codex cannot be asked before the person logs in"
    );
}

#[test]
fn antigravity_is_for_the_minutes_only_and_comes_with_a_note() {
    let (host, _) = new_host(&[studio()]);
    let page = page(&host, &[("new", "1")]);
    let noted = |page: &Page| texts(&page.render()).iter().any(|t| t.starts_with(NOTE));
    assert!(!noted(&page));
    pick(&page, "議事録担当のモデル", "Gemini 3");
    assert!(noted(&page));
    assert_eq!(
        picked(&page.render(), "議事録担当のエフォート"),
        ("high", vec!["low", "high"])
    );
    pick(&page, "議事録担当のモデル", "Sonnet 5.5");
    assert!(!noted(&page));
}

#[test]
fn models_that_gasho_daemon_does_not_tell_are_asked_of_the_daemon_part() {
    let mut quiet = studio();
    quiet.agents[1].models.clear();
    quiet.agents[2].models.clear();
    let (host, answers) = new_host(&[quiet]);
    let gpt = json!({ "id": "gpt-6", "name": "GPT-6", "efforts": ["low", "high"], "defaultEffort": "high" });
    let gemini = json!({ "id": "gemini-4", "name": "Gemini 4", "efforts": [] });
    answers.set("m1", "models", Ok(json!({ "codex": [gpt], "antigravity": [gemini] })));
    let page: Page = host.view(context("page", &[("new", "1")]));
    // The CLI's own until then.
    assert_eq!(names(&page.render()), ["◆ Opus", "● Codex"]);
    pick(&page, "議事録担当のモデル", "Antigravity");
    pick(&page, "参加 AI 2（Codex）のエフォート", "low");
    host.run_tasks();
    let tree = page.render();
    assert_eq!(names(&tree), ["◆ Opus", "● GPT-6"]);
    assert_eq!(picked(&tree, "参加 AI 2（GPT-6）のエフォート").0, "low");
    assert_eq!(picked(&tree, "議事録担当のモデル").0, "antigravity:gemini-4");
    // It takes no effort.
    let (_, effort) = select(&tree, "議事録担当のエフォート");
    assert!(effort.disabled && effort.value.is_empty() && options(effort) == ["—"]);
    let asked = calls(&host, "models");
    let params: Value = serde_json::from_str(&asked[0].params).unwrap();
    assert_eq!(
        (asked.len(), params),
        (1, json!({ "wantCodex": true, "wantAntigravity": true }))
    );
}

#[test]
fn a_gasho_daemon_that_tells_of_no_agents_runs_claude_code_and_the_codex_it_has() {
    let mut old = studio();
    old.agents.clear();
    let (host, answers) = new_host(&[old]);
    let gpt = json!({ "id": "gpt-6", "name": "GPT-6", "efforts": [] });
    answers.set("m1", "models", Ok(json!({ "codex": [gpt] })));
    let page: Page = host.view(context("page", &[("new", "1")]));
    assert_eq!(
        picked(&page.render(), "ルーターのモデル").1,
        ["Opus", "Sonnet", "Haiku"]
    );
    host.run_tasks();
    let tree = page.render();
    assert_eq!(
        picked(&tree, "ルーターのモデル").1,
        ["Opus", "Sonnet", "Haiku", "GPT-6"]
    );
    // What was picked before Codex was found stays.
    assert_eq!(names(&tree), ["◆ Opus", "● Sonnet"]);
}

#[test]
fn it_cannot_be_sent_while_something_is_wrong() {
    let (host, _) = new_host(&[studio()]);
    let page = page(&host, &[("new", "1")]);
    assert!(!can_start(&page));
    type_in(&page, "topic", " \n");
    assert!(!can_start(&page));
    type_in(&page, "topic", "何を先に作るか");
    assert!(can_start(&page));
    assert_eq!(field(&page.render(), "topic").hint.as_deref(), Some("7 / 4,000"));
    for (name, wrong, why, right) in [
        ("minutes", "0", "制限時間は 1〜180 分で入力してください。", "180"),
        ("minutes", "", "制限時間は 1〜180 分で入力してください。", "1"),
        ("turns", "501", "発言数の上限は 4〜500 で入力してください。", "4"),
        ("turns", "たくさん", "発言数の上限は 4〜500 で入力してください。", "500"),
    ] {
        type_in(&page, name, wrong);
        assert!(!can_start(&page), "{name} {wrong}");
        assert_eq!(field(&page.render(), name).error.as_deref(), Some(why));
        type_in(&page, name, right);
        assert!(can_start(&page), "{name} {right}");
        assert_eq!(field(&page.render(), name).error, None);
    }
    type_in(&page, "topic", "");
    assert!(!can_start(&page));
}

#[test]
fn a_meeting_that_was_started_is_opened() {
    let (host, answers) = new_host(&[studio()]);
    answers.set("m1", "start", Ok(json!({ "id": "new-one", "topic": "何を先に作るか" })));
    let page = page(&host, &[("new", "1")]);
    pick(&page, "参加 AI 1（Opus）のエフォート", "max");
    type_in(&page, "topic", "何を");
    let read = calls(&host, "list").len();
    page.handle(sent(&page, " 何を先に作るか\n", "30", "12")).unwrap();
    let start = calls(&host, "start").pop().unwrap();
    assert_eq!(
        (&*start.machine, start.options.summary.as_deref()),
        ("m1", Some("Conversession の会議を始める"))
    );
    let opus = |effort: &str| json!({ "agent": "claude", "model": "opus", "modelLabel": "Opus 5.5", "effort": effort });
    let params: Value = serde_json::from_str(&start.params).unwrap();
    assert_eq!(
        params,
        json!({
            "topic": "何を先に作るか",
            "durationMinutes": 30,
            "maxTurns": 12,
            "participants": [
                opus("max"),
                { "agent": "codex", "model": "gpt-5.4", "modelLabel": "GPT-5.4", "effort": "medium" },
            ],
            "router": { "agent": "claude", "model": "haiku", "modelLabel": "Haiku 5.5", "effort": "low" },
            "minutesWriter": opus("high"),
        })
    );
    let opened = params_of(&[("machine", "m1"), ("meeting", "new-one")]);
    assert_eq!(
        page.screen_actions(),
        [ScreenAction::OpenPage {
            page: "conversession".into(),
            params: opened
        }]
    );
    host.run_tasks();
    assert_eq!(calls(&host, "list").len(), read + 1);

    // The next form is a new one.
    page.change(|c| c.params = params_of(&[("machine", "m1"), ("meeting", "new-one")]));
    page.render();
    page.change(|c| c.params = params_of(&[("new", "1")]));
    assert!(!can_start(&page));
    assert_eq!(picked(&page.render(), "参加 AI 1（Opus）のエフォート").0, "medium");
}

#[test]
fn when_it_could_not_be_started_it_says_why_and_what_was_written_stays() {
    let (host, answers) = new_host(&[studio()]);
    answers.set("m1", "start", Err(PluginError::user("ほかの会議が進行中です。")));
    let page = page(&host, &[("new", "1")]);
    press(&page, "AI を追加");
    // The app shows the error under the form, and empties only a form that says so.
    let error = page.handle(sent(&page, "何を先に作るか", "30", "12")).unwrap_err();
    assert_eq!(error, PluginError::user("ほかの会議が進行中です。"));
    let tree = page.render();
    assert!(!form(&tree).reset && !form(&tree).busy && !form(&tree).disabled);
    assert_eq!(names(&tree).len(), 3);
    assert!(can_start(&page));
    assert!(page.screen_actions().is_empty());

    // What the fields had not told yet is looked at too.
    let error = page.handle(sent(&page, "何を先に作るか", "0", "12")).unwrap_err();
    assert_eq!(error, PluginError::user("制限時間は 1〜180 分で入力してください。"));
    assert_eq!(calls(&host, "start").len(), 1);
}

#[test]
fn a_meeting_that_goes_on_there_is_opened_and_no_other_started() {
    let (host, answers) = new_host(&[studio()]);
    answers.list("m1", &[going_on(meeting("a", "相談", HOUR), false)], Some("a"));
    let page = page(&host, &[("new", "1")]);
    type_in(&page, "topic", "何を先に作るか");
    let tree = page.render();
    let says = "studio では現在進行中の会議があります（同時に進められる会議は 1 つです）。";
    assert!(texts(&tree).contains(&says));
    let open = &button(&tree, "進行中の会議を開く").press;
    assert_eq!(opens(open), params_of(&[("machine", "m1"), ("meeting", "a")]));
    assert!(!can_start(&page));

    // It ends: what was written is there still.
    answers.meetings("m1", &[meeting("a", "相談", 0)]);
    host.advance(std::time::Duration::from_secs(8));
    assert!(!has_button(&page.render(), "進行中の会議を開く"));
    assert!(can_start(&page));
}

#[test]
fn it_says_why_no_meeting_can_be_started() {
    let says = |servers: &[_]| {
        let (host, _) = new_host(servers);
        let page = page(&host, &[("new", "1")]);
        type_in(&page, "topic", "何を先に作るか");
        assert!(!can_start(&page));
        let tree = page.render();
        let settings = parts(&tree).into_iter().any(|p| {
            matches!(p, Part::Link(l) if l.label == "設定を開く" && l.press == Press::Open(Target::gasho("settings")))
        });
        (texts(&tree)[0].to_owned(), settings)
    };
    let none = "working server が見つかりません。Gasho に working server を接続してからやり直してください。";
    assert_eq!(says(&[]), (none.into(), false));
    let mut server = studio();
    server.agents.iter_mut().for_each(|a| a.status = "loginRequired".into());
    let ais = "studio で使える Claude Code または Codex が見つかりません。ログインを確認するか、設定で別の working server を選んでください。";
    assert_eq!(says(&[server.clone()]), (ais.into(), true));
    server.plugin_version = None;
    let plugin = "studio で会議を始める準備ができていません。このサーバーでプラグインを有効にするか、設定で別の working server を選んでください。";
    assert_eq!(says(&[server.clone()]), (plugin.into(), true));
    server.online = false;
    let offline = "studio はオフラインです。接続を待つか、設定で別の working server を選んでください。";
    assert_eq!(says(&[server]), (offline.into(), true));
}

#[test]
fn a_working_server_whose_daemon_part_does_not_run_says_why_as_the_gasho_server_tells() {
    let mut server = studio();
    server.plugin_version = None;
    let (host, answers) = new_host(&[server.clone()]);
    let not_running = |why: &str| answers.set("m1", "list", Err(PluginError::user(why)));
    let old = "この working server の gasho-daemon は古いため、wasm のプラグインを動かせません。gasho-daemon を更新してください。";
    not_running(old);
    let page = page(&host, &[("new", "1")]);
    type_in(&page, "topic", "何を先に作るか");
    let shown = |why: &str| {
        let tree = page.render();
        let text = format!("studio：{why}\n設定で別の working server を選ぶこともできます。");
        assert_eq!(texts(&tree)[0], text);
        assert!(
            parts(&tree)
                .into_iter()
                .any(|p| matches!(p, Part::Link(l) if l.label == "設定を開く"))
        );
        assert!(!can_start(&page));
    };
    shown(old);

    // It was updated since, and fails.
    let failed = "Conversession は、この working server で動かせませんでした：メモリが足りません";
    not_running(failed);
    host.advance(std::time::Duration::from_secs(8));
    shown(failed);

    // It runs.
    answers.meetings("m1", &[]);
    answers.set("m1", "repositories", repositories(&["/work/shop"]));
    server.plugin_version = Some("1.3.0".into());
    host.working_servers(&[server]);
    ConversessionHub::changed("machines".into(), None);
    page.render();
    host.run_tasks();
    assert!(can_start(&page));
    assert!(repository(&page.render()).is_some());
}

#[test]
fn on_a_narrow_screen_the_selects_of_an_ai_are_below_its_name() {
    let (host, _) = new_host(&[studio()]);
    let page = page(&host, &[("new", "1")]);
    // The rows that name an AI or have its selects: what is in each, and whether it is spread.
    let rows = |page: &Page| {
        let tree = page.render();
        let what = |id: &u32| match &tree.nodes[*id as usize].part {
            Part::Badge(b) => Some(b.label.clone()),
            Part::Text(t) => Some(t.text.clone()),
            Part::Select(s) => Some(s.label.clone()),
            Part::Button(b) => b.tooltip.clone(),
            _ => None,
        };
        let is_of = |row: &[String], who: &str| row.iter().any(|w| w.contains(who));
        let rows = parts(&tree).into_iter().filter_map(|p| match p {
            Part::Stack(s) if s.direction == Direction::Row => {
                let row: Vec<_> = s.children.iter().filter_map(what).collect();
                Some((row, s.spread))
            }
            _ => None,
        });
        let of_one = rows.filter(|(row, _)| is_of(row, "● GPT-5.4") || is_of(row, "のモデル"));
        let of_one = of_one.filter(|(row, _)| !is_of(row, "Opus") && !is_of(row, "議事録担当"));
        of_one.collect::<Vec<_>>()
    };
    let row = |what: &[&str], is_spread: bool| (what.iter().map(|w| w.to_string()).collect::<Vec<_>>(), is_spread);
    let ai = ["参加 AI 2（GPT-5.4）のモデル", "参加 AI 2（GPT-5.4）のエフォート"];
    let router = ["ルーターのモデル", "ルーターのエフォート"];
    let wide = [
        row(&["● GPT-5.4", ai[0], ai[1], "GPT-5.4 を外す"], false),
        row(&["ルーター", router[0], router[1]], false),
    ];
    assert_eq!(rows(&page), wide);

    page.change(|c| c.app.narrow = true);
    let narrow = [
        row(&["● GPT-5.4", "GPT-5.4 を外す"], true),
        row(&ai, false),
        row(&router, false),
    ];
    assert_eq!(rows(&page), narrow);
    assert!(texts(&page.render()).contains(&"ルーター"));
}

// ---- the repository they talk about ----

fn repositories(paths: &[&str]) -> Answer {
    let all = paths.iter().map(|p| json!({ "path": p, "name": p.rsplit('/').next() }));
    Ok(json!({ "repositories": all.collect::<Vec<_>>() }))
}

fn repository(tree: &WitTree) -> Option<&Select> {
    parts(tree).into_iter().find_map(|p| match p {
        Part::Select(s) if s.name == "repository" => Some(s),
        _ => None,
    })
}

const REPOSITORY: &str = "リポジトリ（任意）";

#[test]
fn the_repositories_are_those_of_the_working_server_it_is_held_on() {
    let (host, answers) = new_host(&[studio(), laptop()]);
    answers.set("m1", "repositories", repositories(&["/work/shop", "/old/shop"]));
    answers.set("m2", "repositories", repositories(&["/home/me/blog"]));
    let page = page(&host, &[("new", "1")]);
    let tree = page.render();
    assert_eq!(picked(&tree, REPOSITORY), ("", vec!["選ばない", "shop", "shop"]));
    // Two of the same name are told apart by where they are.
    let hints: Vec<_> = repository(&tree)
        .unwrap()
        .options
        .iter()
        .map(|o| o.hint.as_deref())
        .collect();
    assert_eq!(hints, [None, Some("/work/shop"), Some("/old/shop")]);
    pick(&page, REPOSITORY, "shop");
    assert_eq!(picked(&page.render(), REPOSITORY).0, "/work/shop");

    host.change_shared::<ConversessionHub>("workingServer", json!("m2"));
    host.run_tasks();
    page.render();
    host.run_tasks();
    assert_eq!(picked(&page.render(), REPOSITORY), ("", vec!["選ばない", "blog"]));
}

#[test]
fn the_repository_that_was_picked_is_told_to_start_and_none_when_none_was() {
    let (host, answers) = new_host(&[studio()]);
    answers.set("m1", "repositories", repositories(&["/work/shop"]));
    answers.set("m1", "start", Err(PluginError::user("始められません。")));
    let page = page(&host, &[("new", "1")]);
    let started = |host: &_| -> Value { serde_json::from_str(&calls(host, "start").pop().unwrap().params).unwrap() };
    page.handle(sent(&page, "何を先に作るか", "15", "80")).unwrap_err();
    assert!(started(&host).get("repository").is_none());

    pick(&page, REPOSITORY, "shop");
    page.handle(sent(&page, "何を先に作るか", "15", "80")).unwrap_err();
    assert_eq!(started(&host)["repository"], "/work/shop");
    // It is still picked for the next try, and can be left out again.
    pick(&page, REPOSITORY, "選ばない");
    page.handle(sent(&page, "何を先に作るか", "15", "80")).unwrap_err();
    assert!(started(&host).get("repository").is_none());
}

#[test]
fn it_says_to_which_companies_the_code_goes() {
    let (host, answers) = new_host(&[studio()]);
    answers.set("m1", "repositories", repositories(&["/work/shop"]));
    let page = page(&host, &[("new", "1")]);
    let goes_to = |companies: &str| {
        let hint = repository(&page.render()).unwrap().hint.clone().unwrap();
        assert!(
            hint.contains(&format!("コードの抜粋は、AI の会社（{companies}）に送られます。")),
            "{hint}"
        );
    };
    goes_to("Anthropic・OpenAI");
    pick(&page, "参加 AI 2（GPT-5.4）のモデル", "Sonnet 5.5");
    goes_to("Anthropic");
    // Claude Code reads the code, whoever talks about it.
    for ai in ["参加 AI 1（Opus）のモデル", "参加 AI 2（Sonnet）のモデル"] {
        pick(&page, ai, "GPT-5.4");
    }
    goes_to("Anthropic・OpenAI");
    pick(&page, "議事録担当のモデル", "Gemini 3");
    goes_to("Anthropic・OpenAI・Google");
}

#[test]
fn once_a_repository_is_picked_it_says_of_the_wait_and_of_the_secrets_in_the_code() {
    let (host, answers) = new_host(&[studio()]);
    answers.set("m1", "repositories", repositories(&["/work/shop"]));
    let page = page(&host, &[("new", "1")]);
    let hint = || repository(&page.render()).unwrap().hint.clone().unwrap();
    let says = |hint: &str| ["始めの 1〜4 分", ".env や鍵のファイルは読みません"].map(|s| hint.contains(s));
    assert_eq!(says(&hint()), [false, false], "{}", hint());
    pick(&page, "リポジトリ（任意）", "shop");
    assert_eq!(says(&hint()), [true, true], "{}", hint());
    assert!(hint().contains("コードの抜粋は、AI の会社（Anthropic・OpenAI）に送られます。"));
    pick(&page, "リポジトリ（任意）", "選ばない");
    assert_eq!(says(&hint()), [false, false], "{}", hint());
}

#[test]
fn a_daemon_part_that_knows_of_no_repositories_starts_meetings_as_before() {
    for answer in [
        Err(PluginError::user("このメソッドはありません：repositories")),
        repositories(&[]),
    ] {
        let (host, answers) = new_host(&[studio()]);
        answers.set("m1", "repositories", answer);
        answers.set("m1", "start", Ok(json!({ "id": "new-one" })));
        let page = page(&host, &[("new", "1")]);
        let tree = page.render();
        assert!(repository(&tree).is_none());
        assert!(
            !texts(&tree)
                .iter()
                .any(|t| t.contains("リポジトリ") || t.contains("repositories"))
        );
        page.handle(sent(&page, "何を先に作るか", "15", "80")).unwrap();
        let params: Value = serde_json::from_str(&calls(&host, "start")[0].params).unwrap();
        assert!(params.get("repository").is_none());
    }
}
