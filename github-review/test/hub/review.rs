// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The review page on a fake host: what it asks of the daemon part of each working server, and when.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::daemons::{DaemonCall, WorkingServer};
use gasho_plugin::hub::HubPlugin;
use gasho_plugin::testing::{FakeHost, FakeView};
use gasho_plugin::tree::{EventValue, FieldValue, UiEvent, WitTree, action};
use gasho_plugin::view::{MachineInfo, ScreenAction, Session, ViewContext};
use gasho_plugin_github_review::hub::{Hub, Views};
use serde_json::{Value, json};

use crate::drawn::all;
use crate::page::pr;

const UPPER: &str = "レビューを頼まれた Pull request と自分の Pull request";

fn server(id: &str, online: bool, runs: bool) -> WorkingServer {
    WorkingServer {
        machine: MachineInfo {
            id: id.into(),
            name: format!("{id} の名前"),
        },
        online,
        plugin_version: runs.then(|| "1.44.0".into()),
        ..WorkingServer::default()
    }
}

/// The answers of `list`, each with the id of its working server.
type Lists = Rc<RefCell<Vec<(String, Result<Value, String>)>>>;

/// Why the daemon part does not run, by the id of the working server: what the Gasho server answers to any call there.
type NotRunning = Rc<RefCell<BTreeMap<String, String>>>;

struct Open {
    host: FakeHost,
    view: FakeView<Views>,
    /// What `list` answers, by working server: another may be put in its place.
    lists: Lists,
    not_running: NotRunning,
}

fn context(params: &[(&str, &str)]) -> ViewContext {
    ViewContext {
        slot: "page".into(),
        id: "review".into(),
        params: params.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect(),
        ..ViewContext::default()
    }
}

fn open_with(servers: &[WorkingServer], context: ViewContext) -> Open {
    open_where(servers, context, &[])
}

/// `not_running`: the ids of working servers where the daemon part does not run, each with why.
fn open_where(servers: &[WorkingServer], context: ViewContext, not_running: &[(&str, &str)]) -> Open {
    let host = FakeHost::new();
    host.now(1_795_143_600_000).working_servers(servers);
    let lists: Lists = Rc::default();
    let whys = not_running.iter().map(|(id, why)| ((*id).into(), (*why).into()));
    let not_running: NotRunning = Rc::new(RefCell::new(whys.collect()));
    let (answers, whys) = (Rc::clone(&lists), Rc::clone(&not_running));
    host.on_daemon_call(move |call| {
        if let Some(why) = whys.borrow().get(&call.machine) {
            return Err(PluginError::user(why));
        }
        let list = answers.borrow().iter().find(|l| l.0 == call.machine).map(|l| l.1.clone());
        match (call.method.as_str(), list) {
            ("list", Some(Ok(list))) => Ok(list.to_string()),
            ("list", Some(Err(why))) => Err(PluginError::user(why)),
            ("list", None) => Ok(json!({ "watched": ["/work/app"], "requested": [pr("4rtofl/app", 7)] }).to_string()),
            ("watched", _) => Ok(json!(["/work/app"]).to_string()),
            ("options", _) => Ok(json!([{ "path": "/work/app", "github": "4rtofl/app" }, { "path": "/work/api", "github": "4rtofl/api" }]).to_string()),
            ("watch", _) => Ok(serde_json::from_str::<Value>(&call.params).unwrap()["paths"].to_string()),
            (other, _) => panic!("{other}"),
        }
    });
    let view = host.view(context);
    host.run_tasks();
    Open {
        host,
        view,
        lists,
        not_running,
    }
}

fn open() -> Open {
    open_with(&[server("m1", true, true)], context(&[]))
}

impl Open {
    fn draw(&self) -> WitTree {
        self.view.render()
    }

    fn calls(&self, method: &str) -> Vec<(String, Value)> {
        let calls = self
            .host
            .daemon_calls()
            .into_iter()
            .filter(|c: &DaemonCall| c.method == method);
        calls
            .map(|c| (c.machine, serde_json::from_str(&c.params).unwrap()))
            .collect()
    }

    fn answer(&self, machine: &str, list: Result<Value, &str>) {
        self.lists
            .borrow_mut()
            .insert(0, (machine.into(), list.map_err(Into::into)));
    }

    fn press(&self, name: &str) {
        self.view.handle(action(name)).unwrap();
        self.host.run_tasks();
    }

    fn search(&self, words: &str) {
        let fields = vec![("q".to_owned(), FieldValue::Text(words.into()))];
        self.view
            .handle(UiEvent {
                value: EventValue::Form(fields),
                ..action("search")
            })
            .unwrap();
    }

    fn pass(&self, seconds: u64) {
        self.host.advance(Duration::from_secs(seconds));
    }
}

#[test]
fn it_searches_with_the_words_typed_which_the_link_and_the_app_keep() {
    let s = open();
    assert_eq!(s.calls("list"), [("m1".to_owned(), json!({ "query": "is:open" }))]);
    assert_eq!(all(&s.draw()).field("q"), Some("is:open"));
    s.search("  is:open label:bug  ");
    let to = "is:open label:bug".to_owned();
    let went = [
        ScreenAction::Keep {
            name: "query".into(),
            value: Some(to.clone()),
        },
        ScreenAction::ReplacePage {
            page: "review".into(),
            params: vec![("q".into(), to.clone())],
        },
    ];
    assert_eq!(s.view.screen_actions(), went);
    s.view.change(|c| c.params = vec![("q".into(), to.clone())]);
    s.host.run_tasks();
    assert_eq!(s.calls("list")[1].1, json!({ "query": to }));
    assert_eq!(all(&s.draw()).field("q"), Some(to.as_str()));
    // The same words again go nowhere; 200 characters are read at most.
    s.search(&to);
    assert_eq!(s.view.screen_actions().len(), 2);
    s.search(&"あ".repeat(300));
    let ScreenAction::Keep { value, .. } = &s.view.screen_actions()[2] else {
        panic!()
    };
    assert_eq!(value.as_ref().unwrap().chars().count(), 200);
}

#[test]
fn a_link_opens_it_with_its_words_and_without_them_it_has_those_searched_for_last() {
    let one = [server("m1", true, true)];
    let words = |context| {
        let s = open_with(&one, context);
        s.calls("list")[0].1["query"].as_str().unwrap().to_owned()
    };
    let kept = |params| {
        let mut c = context(params);
        c.app.kept = [("query", "label:kept")].into();
        c
    };
    assert_eq!(words(context(&[("q", "label:link")])), "label:link");
    assert_eq!(words(kept(&[])), "label:kept");
    assert_eq!(words(kept(&[("q", "label:other")])), "label:other");
    // No words at all are words too: every pull request.
    assert_eq!(words(kept(&[("q", "")])), "");
}

#[test]
fn it_reads_only_from_the_working_servers_that_are_there_and_run_it() {
    let s = open_with(
        &[
            server("m1", true, true),
            server("m2", false, true),
            server("m3", true, false),
        ],
        context(&[]),
    );
    assert_eq!(s.calls("list").len(), 1);
    assert!(!all(&s.draw()).says("使える working server がありません"));
    assert_eq!(all(&s.draw()).section(UPPER).rows().len(), 1);

    // One that comes later is read as it comes.
    s.host
        .working_servers(&[server("m1", true, true), server("m2", true, true)]);
    Hub::changed("machines".into(), None);
    s.host.run_tasks();
    let asked: Vec<String> = s.calls("list").into_iter().map(|c| c.0).collect();
    assert_eq!(asked, ["m1", "m2"]);
}

#[test]
fn a_connected_working_server_whose_daemon_part_does_not_run_says_why_as_the_gasho_server_tells() {
    let old = "この working server の gasho-daemon は古いため、wasm のプラグインを動かせません。gasho-daemon を更新してください。";
    let s = open_where(
        &[server("m1", true, false), server("m2", false, true)],
        context(&[]),
        &[("m1", old)],
    );
    let says = |why: &str| all(&s.draw()).says(&format!("m1 の名前：{why}"));
    assert!(says(old));
    assert!(all(&s.draw()).says("m2 の名前：working server がオフラインです。"));
    assert!(s.host.daemon_calls().iter().all(|c| c.machine == "m1"));

    // It was updated since, and fails: the page says so by itself.
    let failed = "GitHub Review は、この working server で動かせませんでした：メモリが足りません";
    s.not_running.borrow_mut().insert("m1".into(), failed.into());
    let before = s.host.invalidated().len();
    s.pass(10);
    assert!(s.host.invalidated().len() > before);
    assert!(says(failed));

    // It runs: its list shows, and why it did not is asked no more.
    s.not_running.borrow_mut().clear();
    s.host.working_servers(&[server("m1", true, true)]);
    Hub::changed("machines".into(), None);
    s.host.run_tasks();
    assert!(!all(&s.draw()).says("使える working server がありません"));
    assert_eq!(all(&s.draw()).section(UPPER).rows().len(), 1);
    let asked = s.host.daemon_calls().len();
    s.pass(50);
    assert_eq!(s.host.daemon_calls().len(), asked);
}

#[test]
fn why_a_daemon_part_does_not_run_is_asked_only_while_a_screen_is_seen_and_none_can_read() {
    let s = open_where(&[server("m1", true, false)], context(&[]), &[("m1", "古い")]);
    let asked = || s.calls("watched").len();
    assert_eq!(asked(), 1);
    s.pass(9);
    assert_eq!(asked(), 2);
    // Nobody sees the page.
    s.view.change(|c| c.app.visible = false);
    s.pass(600);
    assert_eq!(asked(), 2);
    s.view.change(|c| c.app.visible = true);
    s.host.run_tasks();
    assert_eq!(asked(), 3);
    // Another working server can read, though this one still does not run it.
    s.host
        .working_servers(&[server("m1", true, false), server("m2", true, true)]);
    Hub::changed("machines".into(), None);
    s.host.run_tasks();
    s.pass(600);
    assert_eq!(asked(), 3);
    assert!(s.calls("list").iter().all(|c| c.0 == "m2"));
}

#[test]
fn why_a_daemon_part_does_not_run_is_asked_no_more_once_its_page_is_closed() {
    let Open { host, view, .. } = open_where(&[server("m1", true, false)], context(&[]), &[("m1", "古い")]);
    drop(view);
    let asked = host.daemon_calls().len();
    host.advance(Duration::from_secs(600));
    assert_eq!(host.daemon_calls().len(), asked);
}

#[test]
fn it_is_read_again_once_a_minute_while_it_is_seen() {
    let s = open();
    s.pass(59);
    assert_eq!(s.calls("list").len(), 1);
    s.pass(2);
    assert_eq!(s.calls("list").len(), 2);
    s.view.change(|c| c.app.visible = false);
    s.pass(600);
    assert_eq!(s.calls("list").len(), 2);
    s.view.change(|c| c.app.visible = true);
    s.host.run_tasks();
    assert_eq!(s.calls("list").len(), 3);
    assert!(s.calls("list").iter().all(|c| c.1 == json!({ "query": "is:open" })));
}

#[test]
fn two_screens_share_one_reading() {
    let s = open();
    let other: FakeView<Views> = s.host.view(context(&[]));
    s.host.run_tasks();
    s.pass(61);
    assert_eq!(s.calls("list").len(), 2);
    assert_eq!(all(&other.render()).section(UPPER).rows().len(), 1);
}

#[test]
fn it_asks_github_again_when_pressed_and_shows_that_it_failed_beside_the_list_from_before() {
    let s = open();
    s.answer("m1", Err("API rate limit exceeded"));
    s.press("refresh");
    assert_eq!(s.calls("list")[1].1, json!({ "query": "is:open", "fresh": true }));
    let tree = s.draw();
    assert!(all(&tree).says("読めなかったものがあります"));
    assert!(all(&tree).says("API rate limit exceeded"));
    assert_eq!(all(&tree).section(UPPER).rows().len(), 1);
    // With other words it is another list.
    s.answer("m1", Ok(json!({ "watched": ["/work/app"] })));
    s.view.change(|c| c.params = vec![("q".into(), "draft:false".into())]);
    s.host.run_tasks();
    assert!(!all(&s.draw()).says("API rate limit exceeded"));
}

#[test]
fn what_is_watched_is_read_on_its_own_when_the_list_could_not_be() {
    let s = open();
    s.answer("m1", Err("gh がありません"));
    s.view.change(|c| c.params = vec![("q".into(), "a".into())]);
    s.host.run_tasks();
    assert_eq!(s.calls("watched").len(), 1);
    assert!(all(&s.draw()).section("app").says("/work/app"));
}

#[test]
fn a_session_at_work_in_a_worktree_shows_at_once() {
    let mut row = pr("4rtofl/app", 7);
    row["place"] = json!({ "primary": "/work/app", "worktree": { "path": "/work/review-7", "review": true } });
    let s = open();
    s.answer("m1", Ok(json!({ "watched": ["/work/app"], "requested": [row] })));
    s.press("refresh");
    assert!(!all(&s.draw()).says("レビュー中"));
    let at_work = Session {
        machine: "m1".into(),
        cwd: "/work/review-7".into(),
        status: "busy".into(),
        ..Session::default()
    };
    s.host.sessions(&[at_work]);
    let before = s.host.invalidated().len();
    Hub::changed("sessions".into(), None);
    assert!(s.host.invalidated().len() > before);
    assert!(all(&s.draw()).says("レビュー中"));
}

#[test]
fn the_repositories_are_chosen_in_a_dialog_and_the_list_is_read_again_once_saved() {
    let s = open();
    assert!(all(&s.draw()).dialog("対象リポジトリ").is_none());
    s.press("repos");
    let tree = s.draw();
    let dialog = all(&tree).dialog("対象リポジトリ").unwrap();
    assert_eq!(dialog.boxes().len(), 2);
    let tick = UiEvent {
        key: Some("m1 /work/api".into()),
        value: EventValue::Flag(true),
        ..action("repos-tick")
    };
    s.view.handle(tick).unwrap();
    s.press("repos-save");
    assert_eq!(
        s.calls("watch"),
        [("m1".to_owned(), json!({ "paths": ["/work/app", "/work/api"] }))]
    );
    assert_eq!(s.calls("list").len(), 2);
    assert!(all(&s.draw()).dialog("対象リポジトリ").is_none());

    // Closed without saving, it starts from what is watched the next time.
    s.press("repos");
    s.press("repos-close");
    assert!(all(&s.draw()).dialog("対象リポジトリ").is_none());
    assert_eq!(s.calls("watch").len(), 1);
}
