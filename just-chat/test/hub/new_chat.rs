// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The first screen of a new chat, and what a press of an agent does.

use gasho_plugin::PluginError;
use gasho_plugin::tree::{Press, Target, WitTree};
use gasho_plugin::view::ScreenAction;
use serde_json::{Value, json};

use crate::common::*;

const AGENTS: [(&str, &str); 3] = [("Claude", "claude"), ("GPT", "codex"), ("Gemini", "antigravity")];

/// The agents that can be pressed.
fn can_press(tree: &WitTree) -> Vec<&'static str> {
    let can = |name: &str| !button(tree, &format!("{name} でチャットを始める")).disabled;
    AGENTS.iter().map(|a| a.0).filter(|n| can(n)).collect()
}

fn opened(page: &Page) -> Vec<Vec<(String, String)>> {
    let actions = page.screen_actions().into_iter();
    actions
        .filter_map(|a| match a {
            ScreenAction::OpenPage { page, params } if page == "chat" => Some(params),
            _ => None,
        })
        .collect()
}

#[test]
fn a_press_makes_one_chat_on_the_chosen_working_server_and_opens_it() {
    for (name, agent) in AGENTS {
        let (host, answers) = new_host(&[studio(), laptop()]);
        host.shared_value("workingServer", "m2".into());
        let made = with(chat("a", None, Some("s1"), 0), "agent", agent);
        answers.set(
            "m2",
            "start",
            Ok(json!({ "chat": made, "warning": "既定のモデルが使えません。" })),
        );
        let page = page(&host, &[("new", "1")]);
        let tree = page.render();
        assert!(has_text(&tree, "laptop で動きます ·"));
        press(&page, &format!("{name} でチャットを始める"));
        // While it starts, nothing else does.
        let tree = page.render();
        let starting = button(&tree, "起動しています…");
        assert!(starting.busy && starting.disabled);
        host.run_tasks();

        let started = calls(&host, "start");
        let asked: Vec<Value> = started
            .iter()
            .map(|c| serde_json::from_str(&c.params).unwrap())
            .collect();
        let expected = match agent {
            "claude" => json!({ "agent": "claude", "model": "opus" }),
            _ => json!({ "agent": agent }),
        };
        assert_eq!(asked, [expected]);
        assert_eq!(started[0].machine, "m2");
        assert_eq!(started[0].options.summary.as_deref(), Some("チャットを始める"));
        let link = [("machine", "m2"), ("chat", "a")];
        assert_eq!(opened(&page), [params_of(&link)]);

        // It is there at once, and its session is waited for.
        page.change(|c| c.params = params_of(&link));
        let tree = page.render();
        assert!(has_text(&tree, "セッションを待っています…"));
        assert!(has_text(&tree, "既定のモデルが使えません。"));
        host.run_tasks();
        assert!(calls(&host, "reopen").is_empty());
        list_sessions(&host, &[session("m2", "s1", "旅行の計画", 0)]);
        assert_eq!(talks_with(&page.render()), Some(("m2", "s1")));
        drop(page);
        host.run_tasks();
    }
}

#[test]
fn a_chat_that_could_not_be_started_says_why_and_opens_nothing() {
    let (host, answers) = new_host(&[studio()]);
    answers.set("m1", "start", Err(PluginError::user("claude が見つかりません。")));
    let page = page(&host, &[("new", "1")]);
    press(&page, "Claude でチャットを始める");
    host.run_tasks();
    let tree = page.render();
    assert!(has_text(&tree, "claude が見つかりません。"));
    assert_eq!(can_press(&tree).len(), 3);
    assert!(opened(&page).is_empty());
    assert!(has_text(&tree, "チャットはまだありません。"));
}

#[test]
fn a_chat_that_started_after_the_person_went_elsewhere_does_not_take_the_screen() {
    let (host, answers) = new_host(&[studio()]);
    answers.chats("m1", &[chat("b", Some("献立"), None, HOUR)]);
    answers.set("m1", "start", Ok(json!({ "chat": chat("a", None, Some("s1"), 0) })));
    let page = page(&host, &[("new", "1")]);
    press(&page, "Claude でチャットを始める");
    page.change(|c| c.params = params_of(&[("machine", "m1"), ("chat", "b")]));
    page.render();
    host.run_tasks();
    assert!(opened(&page).is_empty());
    assert_eq!(listed(&page.render())[0].1, ["新しいチャット", "献立"]);
}

#[test]
fn an_agent_the_working_server_cannot_start_says_why_and_cannot_be_pressed() {
    let mut some = studio();
    some.agents = vec![
        agent("claude", "available"),
        agent("codex", "loginRequired"),
        agent("antigravity", "available"),
    ];
    some.agents[2].operations.clear();
    let (host, _) = new_host(&[some.clone()]);
    let new = [("new", "1")];
    let first = page(&host, &new);
    let tree = first.render();
    assert_eq!(can_press(&tree), ["Claude"]);
    let gemini = "この working server の gasho-daemon は、このエージェントのチャットに対応していません。";
    assert!(has_text(&tree, "GPT：ログインが要ります。"));
    assert!(has_text(&tree, &format!("Gemini：{gemini}")));
    assert_eq!(
        button(&tree, "Gemini でチャットを始める").tooltip.as_deref(),
        Some(gemini)
    );

    let says = |change: &dyn Fn(&mut gasho_plugin::daemons::WorkingServer), can: &[&str], why: &str| {
        let mut changed = some.clone();
        change(&mut changed);
        host.working_servers(&[changed]);
        let tree = first.render();
        assert_eq!(can_press(&tree), can);
        assert!(has_text(&tree, why), "{why}");
    };
    says(
        &|s| s.agents = vec![agent("claude", "available")],
        &["Claude"],
        "GPT：この working server に入っていません。",
    );
    says(
        &|s| s.agents[0].can_launch = false,
        &[],
        "Claude：この working server では起動できません。",
    );
    says(
        &|s| s.agents.clear(),
        &["Claude"],
        "GPT：この working server の gasho-daemon は、このエージェントを起動できません。",
    );
    says(&|s| s.online = false, &[], "studio はオフラインです。");
    says(
        &|s| s.plugin_version = None,
        &[],
        "studio で Just Chat の daemon の部分が動いていません。",
    );

    let mut old = some.clone();
    old.profiles.clear();
    host.working_servers(&[old]);
    let tree = first.render();
    let none = "チャットを起動できる working server がありません。チャットに対応した gasho-daemon に更新してください。";
    assert!(has_text(&tree, none) && !has_button(&tree, "Claude でチャットを始める"));
}

#[test]
fn it_waits_without_a_reason_until_the_choice_is_known_and_links_to_the_settings() {
    let (host, _) = new_host(&[studio()]);
    let page: Page = host.view(context("page", &[("new", "1")]));
    let tree = page.render();
    assert!(can_press(&tree).is_empty());
    assert!(has_text(&tree, "読み込み中…"));
    settle(&host, &page);
    let tree = page.render();
    assert_eq!(can_press(&tree).len(), 3);
    let link = tree.nodes.iter().find_map(|n| match &n.part {
        gasho_plugin::tree::Part::Link(l) if l.label == "設定で変える" => Some(l.press.clone()),
        _ => None,
    });
    assert!(matches!(link, Some(Press::Open(Target::Gasho(g))) if format!("{g:?}").contains("settings")));
}
