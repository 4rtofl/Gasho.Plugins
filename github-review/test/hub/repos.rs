// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The dialog that chooses the repositories of the lower part of the page.

use std::rc::Rc;

use gasho_plugin::PluginError;
use gasho_plugin::testing::FakeHost;
use gasho_plugin::tree::{Tree, WitTree};
use gasho_plugin_github_review::hub::repos::{Repos, key_of};
use gasho_plugin_github_review::hub::servers::Server;
use serde_json::{Value, json};

use crate::drawn::all;

fn server(id: &str, name: &str) -> Server {
    Server {
        can_launch: true,
        id: id.into(),
        name: name.into(),
    }
}

/// The dialog, open on `servers`, whose daemon parts answer `answer(machine, method)`.
struct Open {
    host: FakeHost,
    repos: Rc<Repos>,
    servers: Vec<Server>,
}

type Answer = Result<Value, &'static str>;

fn options() -> Answer {
    Ok(json!([
        { "path": "/work/app", "github": "4rtofl/app" },
        { "path": "/work/api", "github": "4rtofl/api" },
        { "path": "/work/notes" },
    ]))
}

fn open(servers: Vec<Server>, answer: impl Fn(&str, &str) -> Answer + 'static) -> Open {
    let host = FakeHost::new();
    host.on_daemon_call(move |call| match answer(&call.machine, &call.method) {
        Ok(v) if call.method == "watch" => {
            let _ = v;
            let params: Value = serde_json::from_str(&call.params).unwrap();
            Ok(params["paths"].to_string())
        }
        Ok(v) => Ok(v.to_string()),
        Err(why) => Err(PluginError::user(why)),
    });
    let repos = Rc::new(Repos::default());
    repos.ask(&servers, || {});
    host.run_tasks();
    Open { host, repos, servers }
}

/// The one working server "mac" that watches `watched`.
fn mac(watched: &'static [&'static str]) -> Open {
    open(vec![server("m1", "mac")], move |_, method| match method {
        "options" => options(),
        _ => Ok(json!(watched)),
    })
}

impl Open {
    fn draw(&self) -> WitTree {
        let t = Tree::new();
        t.finish(self.repos.draw(&t, &self.servers))
    }

    /// The labels and paths of the checkboxes, with whether each is checked and can be changed.
    fn boxes(&self) -> Vec<(String, String, bool, bool)> {
        let tree = self.draw();
        let own = |(label, path, on, can): (&str, &str, bool, bool)| (label.to_owned(), path.to_owned(), on, can);
        all(&tree).boxes().into_iter().map(own).collect()
    }

    fn save(&self) -> bool {
        self.host.run_until(self.repos.save(&self.servers, || {}))
    }

    /// The working servers and the paths "保存" sent, in order.
    fn saved(&self) -> Vec<(String, String)> {
        let calls = self.host.daemon_calls().into_iter().filter(|c| c.method == "watch");
        calls.map(|c| (c.machine, c.params)).collect()
    }
}

fn row(label: &str, path: &str, on: bool, can: bool) -> (String, String, bool, bool) {
    (label.into(), path.into(), on, can)
}

#[test]
fn it_starts_from_what_each_working_server_watches_and_saves_only_those_whose_choice_changed() {
    let open = open(
        vec![server("m1", "mac"), server("m2", "linux")],
        |_, method| match method {
            "options" => options(),
            _ => Ok(json!(["/work/app"])),
        },
    );
    let both = [
        row("4rtofl/app", "/work/app", true, true),
        row("4rtofl/api", "/work/api", false, true),
    ];
    assert_eq!(open.boxes(), [both.clone(), both].concat());
    open.repos.tick(&key_of("m1", "/work/api"), true);
    let tree = open.draw();
    assert!(all(&tree).section("mac").says("2 / 30 を選択中"));
    assert!(all(&tree).says("3 個のリポジトリを選択中"));
    assert!(open.save());
    let paths = json!({ "paths": ["/work/app", "/work/api"] }).to_string();
    assert_eq!(open.saved(), [("m1".to_owned(), paths)]);
    assert_eq!(open.host.operations(), ["レビューの対象リポジトリを 2 個にする"]);
}

#[test]
fn nothing_is_saved_when_nothing_changed() {
    let open = mac(&["/work/app"]);
    assert!(open.save());
    assert!(open.saved().is_empty());
}

#[test]
fn it_stays_open_with_the_working_servers_reason_and_the_choice_when_saving_fails() {
    let open = open(
        vec![server("m1", "mac"), server("m2", "linux")],
        |machine, method| match (machine, method) {
            (_, "options") => options(),
            ("m1", "watch") => Err("the folder is gone"),
            _ => Ok(json!(["/work/app"])),
        },
    );
    for machine in ["m1", "m2"] {
        open.repos.tick(&key_of(machine, "/work/app"), false);
    }
    assert!(!open.save());
    assert!(all(&open.draw()).says("mac：the folder is gone"));
    assert!(open.boxes().iter().all(|b| !b.2));
    // What was saved is not saved again; what was not is.
    let before = open.saved().len();
    assert!(!open.save());
    let again: Vec<_> = open.saved()[before..].iter().map(|s| s.0.clone()).collect();
    assert_eq!(again, ["m1"]);
}

#[test]
fn no_more_than_thirty_repositories_can_be_ticked_on_a_working_server() {
    let path = |i: usize| format!("/work/r{i}");
    let open = open(vec![server("m1", "mac")], move |_, method| match method {
        "options" => Ok((0..31)
            .map(|i| json!({ "path": path(i), "github": format!("4rtofl/r{i}") }))
            .collect()),
        _ => Ok((0..30).map(path).collect()),
    });
    assert_eq!(open.boxes()[30], row("4rtofl/r30", "/work/r30", false, false));
    // Pressed all the same (another device ticked the 30th meanwhile), it is not taken.
    open.repos.tick(&key_of("m1", "/work/r30"), true);
    assert!(!open.boxes()[30].2);
    open.repos.tick(&key_of("m1", "/work/r0"), false);
    assert_eq!(open.boxes()[30], row("4rtofl/r30", "/work/r30", false, true));
}

#[test]
fn those_chosen_before_that_cannot_be_chosen_now_come_first_to_be_taken_off() {
    let open = mac(&["/work/gone", "/work/notes"]);
    let first = [
        row("見つからない repo", "/work/gone", true, true),
        row("GitHub にない repo", "/work/notes", true, true),
    ];
    assert_eq!(open.boxes()[..2], first);
    open.repos.tick(&key_of("m1", "/work/gone"), false);
    assert!(open.save());
    assert_eq!(open.saved()[0].1, json!({ "paths": ["/work/notes"] }).to_string());
}

#[test]
fn nothing_can_be_chosen_where_the_choice_could_not_be_read_as_saving_would_take_off_what_is_watched() {
    let open = open(vec![server("m1", "mac")], |_, method| match method {
        "options" => options(),
        _ => Err("the daemon part did not answer"),
    });
    assert!(all(&open.draw()).says("選んでいるリポジトリを読めませんでした：the daemon part did not answer"));
    assert!(open.boxes().is_empty());
    open.repos.tick(&key_of("m1", "/work/app"), true);
    assert!(open.save());
    assert!(open.saved().is_empty());
}

#[test]
fn the_words_typed_narrow_the_repositories_and_those_not_on_github_are_listed_apart() {
    let open = mac(&[]);
    let tree = open.draw();
    assert!(all(&tree).says("GitHub にない repo（1）"));
    assert!(all(&tree).says("origin が GitHub にないので、選べません。"));
    assert!(all(&tree).says("/work/notes"));
    open.repos.narrow(" API ".into());
    assert_eq!(open.boxes(), [row("4rtofl/api", "/work/api", false, true)]);
    open.repos.narrow("zzz".into());
    assert!(all(&open.draw()).says("一致する repo がありません。"));
}

#[test]
fn it_says_that_it_reads_until_both_answers_came_and_why_the_repositories_could_not_be_read() {
    let host = FakeHost::new();
    host.on_daemon_call(|_| Err(PluginError::user("gh がありません")));
    let servers = vec![server("m1", "mac")];
    let repos = Rc::new(Repos::default());
    repos.ask(&servers, || {});
    let open = Open { host, repos, servers };
    assert!(all(&open.draw()).says("読み込み中…"));

    let open = self::open(vec![server("m1", "mac")], |_, method| match method {
        "options" => Err("git がありません"),
        _ => Ok(json!([])),
    });
    assert!(all(&open.draw()).says("git がありません"));
}
