// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The panel of a pull request, on a fake host: what it shows of it, where it reads it, and that it reads GitHub again once
// the work in its worktree ends.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::daemons::WorkingServer;
use gasho_plugin::hub::HubPlugin;
use gasho_plugin::testing::{FakeHost, FakeView};
use gasho_plugin::tree::{Part, Press, Target, WitTree, action, to_json};
use gasho_plugin::view::{MachineInfo, Session, ViewContext};
use gasho_plugin_github_review::hub::{Hub, Views};
use serde_json::{Value, json};

use crate::drawn::{Shown, all, press_of};

const URL: &str = "https://github.com/4rtofl/app/pull/7";
const HEAD: &str = "0123456789abcdef0123456789abcdef01234567";
const NO_REVIEW: &str = "Agent のレビュー結果はまだありません";
const MERGING: &str = "マージしてもらっています";

fn merged(mut a: Value, b: Value) -> Value {
    a.as_object_mut().unwrap().extend(b.as_object().unwrap().clone());
    a
}

fn pr(over: Value) -> Value {
    let pr = json!({
        "repo": "4rtofl/app", "number": 7, "title": "ログインを直す", "url": URL, "state": "open", "author": "octocat",
        "createdAt": "2026-11-17T12:00:00Z", "branch": "fix/7-login", "head": HEAD, "place": { "primary": "/work/app" },
    });
    merged(pr, over)
}

/// Its review says it can be merged, in its review worktree.
fn reviewed(over: Value) -> Value {
    let place = json!({
        "primary": "/work/app",
        "worktree": { "path": "/work/review-7", "branch": "pr-7", "review": true },
        "cleanup": { "kind": "merge", "sha": HEAD },
    });
    let mark = json!({ "verdict": "mergeable", "sha": HEAD, "url": format!("{URL}#issuecomment-1") });
    pr(merged(json!({ "mark": mark, "place": place }), over))
}

fn comment(n: u32, body: &str) -> Value {
    json!({ "author": "octocat", "body": body, "at": "2026-11-18T12:00:00Z", "url": format!("{URL}#issuecomment-{n}") })
}

fn detail(over: Value) -> Value {
    merged(
        json!({ "pr": pr(json!({})), "body": "", "comments": [], "commentsMore": 0, "checks": [] }),
        over,
    )
}

#[derive(Default)]
struct Answers {
    /// Of `list`: those above, by working server.
    lists: Vec<(String, Vec<Value>)>,
    detail: Option<Result<Value, String>>,
    images: Value,
}

struct Open {
    host: FakeHost,
    view: FakeView<Views>,
    answers: Rc<RefCell<Answers>>,
}

fn server(id: &str) -> WorkingServer {
    WorkingServer {
        machine: MachineInfo {
            id: id.into(),
            name: format!("{id} の名前"),
        },
        online: true,
        plugin_version: Some("1.45.0".into()),
        ..WorkingServer::default()
    }
}

fn panel(repo: &str, number: &str) -> ViewContext {
    ViewContext {
        slot: "page-panel".into(),
        id: "pr".into(),
        params: vec![("repo".into(), repo.into()), ("number".into(), number.into())],
        ..ViewContext::default()
    }
}

fn open_at(servers: &[&str], context: ViewContext, answers: Answers) -> Open {
    let host = FakeHost::new();
    let servers: Vec<WorkingServer> = servers.iter().map(|s| server(s)).collect();
    host.now(1_795_143_600_000).working_servers(&servers);
    let answers = Rc::new(RefCell::new(answers));
    let given = Rc::clone(&answers);
    host.on_daemon_call(move |call| {
        let a = given.borrow();
        match call.method.as_str() {
            "list" => {
                let listed = a.lists.iter().find(|l| l.0 == call.machine);
                Ok(
                    json!({ "watched": [], "requested": listed.map(|l| &l.1).cloned().unwrap_or_default() })
                        .to_string(),
                )
            }
            "detail" => match a.detail.clone().unwrap_or_else(|| Ok(detail(json!({})))) {
                Ok(detail) => Ok(detail.to_string()),
                Err(why) => Err(PluginError::user(why)),
            },
            "attachments" => Ok(a.images.to_string()),
            other => panic!("{other}"),
        }
    });
    let view = host.view(context);
    host.run_tasks();
    Open { host, view, answers }
}

/// On one working server, which lists `listed` and reads `detail`.
fn open(listed: Vec<Value>, detail: Value) -> Open {
    let answers = Answers {
        lists: vec![("m1".into(), listed)],
        detail: Some(Ok(detail)),
        images: json!({}),
    };
    open_at(&["m1"], panel("4rtofl/app", "7"), answers)
}

impl Open {
    fn draw(&self) -> WitTree {
        let tree = self.view.render();
        // What drawing it found that it is to read.
        self.host.run_tasks();
        tree
    }

    fn calls(&self, method: &str) -> Vec<(String, Value)> {
        let calls = self.host.daemon_calls().into_iter().filter(|c| c.method == method);
        calls
            .map(|c| (c.machine, serde_json::from_str(&c.params).unwrap()))
            .collect()
    }

    fn sessions(&self, sessions: &[Session]) {
        self.host.sessions(sessions);
        Hub::changed("sessions".into(), None);
    }
}

fn at_work() -> Session {
    Session {
        id: "s1".into(),
        machine: "m1".into(),
        cwd: "/work/review-7".into(),
        status: "busy".into(),
        ..Session::default()
    }
}

/// The links, and what a press of a button or a row opens on the web.
fn links(shown: Shown) -> Vec<(String, String)> {
    let url = |p: &Press| match p {
        Press::Open(Target::Url(url)) => Some(url.clone()),
        _ => None,
    };
    let of = |n: Shown| match n.part() {
        Part::Link(l) => Some((l.label.clone(), url(&l.press)?)),
        Part::Button(b) => Some((b.label.clone(), url(&b.press)?)),
        Part::Row(r) => Some((r.title.clone(), url(r.press.as_ref()?)?)),
        _ => None,
    };
    shown.nodes().into_iter().filter_map(of).collect()
}

fn texts_in(tree: &WitTree) -> Vec<String> {
    let of = |n: Shown| match n.part() {
        Part::Markdown(m) => Some(m.text.clone()),
        _ => None,
    };
    all(tree).nodes().into_iter().filter_map(of).collect()
}

#[test]
fn it_shows_where_the_review_is_its_comment_the_checks_the_body_and_the_comments() {
    let checks = json!([
        { "name": "test", "state": "failure", "url": "https://ci.example/1", "description": "2 件失敗" },
        { "name": "lint", "state": "failure", "startedAt": 1 },
        { "name": "lint", "state": "success", "startedAt": 2 },
        { "name": "old", "state": "cancelled", "startedAt": 0 },
    ]);
    let mark = format!(
        "## 🤖 Agent によるレビュー\n直すところはありません。\n<!-- gasho-review verdict=mergeable sha={HEAD} -->"
    );
    let read = detail(json!({
        "pr": reviewed(json!({})), "body": "ログインの**不具合**", "checks": checks,
        "comments": [comment(1, &mark), comment(2, "ありがとうございます")], "commentsMore": 3,
    }));
    let tree = open(vec![reviewed(json!({}))], read).draw();
    let header = tree.header.as_ref().unwrap();
    assert_eq!(
        (header.title.as_str(), header.subtitle.as_deref()),
        ("ログインを直す", Some("4rtofl/app #7"))
    );
    let shown = all(&tree);
    assert!(shown.says("Open · octocat が 3 日前に開いた ·") && shown.says("fix/7-login"));
    assert!(shown.says("マージ可能") && shown.says("今の head をレビューして、マージしてよいと判定しました"));

    let texts = [
        "## 🤖 Agent によるレビュー\n直すところはありません。",
        "ログインの**不具合**",
        "ありがとうございます",
    ];
    assert_eq!(texts_in(&tree), texts);
    let review = shown.section("レビューの結果");
    assert!(
        review
            .nodes()
            .iter()
            .any(|n| matches!(n.part(), Part::Markdown(m) if m.text == texts[0]))
    );

    let checks = shown.section("チェック");
    assert!(checks.says("3 件・失敗 1 件"));
    let names: Vec<&str> = checks.rows().into_iter().map(|r| r.0).collect();
    // Of a name, the last run alone: neither the list nor the number has the one before it.
    assert_eq!(names, ["test", "lint", "old"]);
    for hint in ["失敗", "成功", "取り消し"] {
        assert!(checks.hints().contains(&hint), "{hint}");
    }
    assert_eq!(
        press_of(checks.rows()[0].1),
        Some(&Press::Open(Target::Url("https://ci.example/1".into())))
    );

    assert!(shown.section("コメント").says("4 件"));
    let links = links(shown);
    for (label, to) in [
        ("GitHub", URL),
        ("それより前の 3 件は GitHub で見る", URL),
        ("変更されたファイル・commit・レビューのコメントは GitHub で見る", URL),
    ] {
        assert!(links.contains(&(label.into(), to.into())), "{label}");
    }
}

#[test]
fn it_says_what_there_is_not() {
    let tree = open(vec![pr(json!({}))], detail(json!({}))).draw();
    let shown = all(&tree);
    for text in [
        NO_REVIEW,
        "Agent のレビュー結果のコメントはまだありません。",
        "チェックはありません。",
        "説明はありません。",
        "ほかのコメントはありません。",
    ] {
        assert!(shown.says(text), "{text}");
    }
    assert!(!shown.mentions("Agent に頼めません"));
}

#[test]
fn a_closed_one_from_a_fork_says_so() {
    let closed = json!({ "state": "closed", "fork": true, "headOwner": "octocat" });
    let tree = open(vec![], detail(json!({ "pr": pr(closed) }))).draw();
    let shown = all(&tree);
    assert!(shown.says("閉じられています") && shown.says("octocat:fix/7-login") && shown.says("· fork から"));
}

#[test]
fn it_links_to_the_reviews_comment_when_it_is_older_than_those_read() {
    let read = detail(json!({ "comments": [comment(2, "ありがとうございます")] }));
    let tree = open(vec![reviewed(json!({}))], read).draw();
    let to = (
        "GitHub でレビュー結果のコメントを見る".to_owned(),
        format!("{URL}#issuecomment-1"),
    );
    assert!(links(all(&tree)).contains(&to));
    assert_eq!(texts_in(&tree), ["ありがとうございます"]);
}

#[test]
fn it_is_read_on_the_working_server_that_lists_it_and_else_on_the_first() {
    let on = |listed: &str| {
        let answers = Answers {
            lists: vec![(listed.into(), vec![pr(json!({}))])],
            ..Answers::default()
        };
        let s = open_at(&["m1", "m2"], panel("4RTOFL/App", "7"), answers);
        s.draw();
        s.draw();
        s
    };
    let s = on("m2");
    let read = json!({ "repo": "4RTOFL/App", "number": 7 });
    assert_eq!(s.calls("detail").last(), Some(&("m2".to_owned(), read)));
    assert_eq!(s.calls("list")[0].1, json!({ "query": "is:open" }));
    let s = on("none");
    assert!(s.calls("detail").iter().all(|c| c.0 == "m1"));
    assert!(all(&s.draw()).says(NO_REVIEW));
}

#[test]
fn arguments_that_are_not_right_and_no_working_server_that_can_read_it_say_why() {
    for (repo, number) in [
        ("app", "7"),
        ("4rtofl/app/x", "7"),
        ("4rtofl/a pp", "7"),
        ("4rtofl/app", "0"),
        ("4rtofl/app", "x"),
    ] {
        let s = open_at(&["m1"], panel(repo, number), Answers::default());
        assert!(
            all(&s.draw()).says("Pull request の指定が正しくありません。"),
            "{repo} {number}"
        );
        assert!(s.host.daemon_calls().iter().all(|c| c.method == "list"));
    }
    let s = open_at(&[], panel("4rtofl/app", "7"), Answers::default());
    assert!(
        all(&s.draw())
            .says("github-review の daemon の部分が動く working server がつながると、Pull request を読みます。")
    );
    // It comes: it is read at once.
    s.host.working_servers(&[server("m1")]);
    Hub::changed("machines".into(), None);
    s.draw();
    assert!(all(&s.draw()).says(NO_REVIEW));
}

const OLD: &str = "この working server の gasho-daemon は古いため、wasm のプラグインを動かせません。gasho-daemon を更新してください。";

/// A host whose only working server does not run the daemon part, for this reason.
fn not_running(why: &'static str) -> FakeHost {
    let host = FakeHost::new();
    host.working_servers(&[WorkingServer {
        plugin_version: None,
        ..server("m1")
    }]);
    host.on_daemon_call(move |_| Err(PluginError::user(why)));
    host
}

#[test]
fn a_working_server_whose_daemon_part_does_not_run_says_why_as_the_gasho_server_tells() {
    let host = not_running(OLD);
    let view: FakeView<Views> = host.view(panel("4rtofl/app", "7"));
    host.run_tasks();
    assert!(all(&view.render()).says(&format!("m1 の名前：{OLD}")));
}

#[test]
fn beside_the_review_page_why_none_can_read_is_asked_once_for_both() {
    let host = not_running(OLD);
    let page: FakeView<Views> = host.view(ViewContext {
        slot: "page".into(),
        id: "review".into(),
        ..ViewContext::default()
    });
    let beside: FakeView<Views> = host.view(panel("4rtofl/app", "7"));
    host.run_tasks();
    assert_eq!(host.daemon_calls().len(), 1);
    host.advance(Duration::from_secs(9));
    assert_eq!(host.daemon_calls().len(), 2);
    for view in [&page, &beside] {
        assert!(all(&view.render()).says(&format!("m1 の名前：{OLD}")));
    }
}

#[test]
fn one_that_cannot_be_read_says_why_and_what_was_read_before_stays() {
    let s = open(vec![], detail(json!({ "body": "本文です" })));
    s.answers.borrow_mut().detail = Some(Err("API rate limit exceeded".into()));
    s.host.advance(Duration::from_secs(61));
    let tree = s.draw();
    assert!(all(&tree).says("API rate limit exceeded"));
    assert_eq!(texts_in(&tree), ["本文です"]);

    let never = Answers {
        detail: Some(Err("この Pull request は見つかりません。".into())),
        ..Answers::default()
    };
    let tree = open_at(&["m1"], panel("4rtofl/app", "8"), never).draw();
    assert!(all(&tree).says("この Pull request は見つかりません。"));
    assert_eq!(tree.header.unwrap().title, "#8");
}

#[test]
fn it_asks_github_again_when_pressed() {
    let s = open(vec![pr(json!({}))], detail(json!({})));
    let busy = |tree: &WitTree| {
        let head = tree.header.as_ref().unwrap().actions[0];
        matches!(&tree.nodes[head as usize].part, Part::Button(b) if b.busy)
    };
    assert!(!busy(&s.draw()));
    s.view.handle(action("refresh")).unwrap();
    assert!(busy(&s.view.render()));
    s.host.run_tasks();
    assert!(!busy(&s.draw()));
    let fresh = json!({ "repo": "4rtofl/app", "number": 7, "fresh": true });
    assert_eq!(s.calls("detail").last().unwrap().1, fresh);
    assert_eq!(s.calls("detail").len(), 2);
}

#[test]
fn images_of_a_private_repository_show_from_what_the_working_server_that_read_them_gave() {
    let image = |n: u32| format!("https://github.com/user-attachments/assets/0000000{n}-0000-4000-8000-00000000abcd");
    let read = detail(json!({
        "body": format!("<img src=\"{}\">", image(1)),
        "comments": [comment(2, &format!("![画面]({})\n![取れない]({})", image(2), image(3)))],
    }));
    let s = open(vec![pr(json!({}))], read);
    s.answers.borrow_mut().images = json!({ image(1): "gasho-asset:m1/1", image(2): "gasho-asset:m1/2" });
    s.draw();
    let tree = s.draw();
    let swaps = |n: Shown| match n.part() {
        Part::Markdown(m) => Some(m.images.clone()),
        _ => None,
    };
    let images: Vec<_> = all(&tree).nodes().into_iter().filter_map(swaps).collect();
    assert_eq!(
        images,
        [
            vec![(image(1), "gasho-asset:m1/1".to_owned())],
            vec![(image(2), "gasho-asset:m1/2".to_owned())]
        ]
    );
    let asked = json!({ "urls": [image(1), image(2), image(3)] });
    assert_eq!(s.calls("attachments"), [("m1".to_owned(), asked)]);
}

#[test]
fn a_long_body_and_thirty_long_comments_fit_in_what_an_app_takes_with_links_to_the_rest() {
    // The most GitHub takes, of characters of three bytes each.
    let long = "あ".repeat(65_536);
    let comments: Vec<Value> = (1..=30)
        .map(|n| comment(n, if n == 30 { "短い" } else { &long }))
        .collect();
    let read = detail(json!({ "body": long, "comments": comments }));
    let tree = open(vec![pr(json!({}))], read).draw();
    assert!(to_json(&tree).to_string().len() < 4 << 20);
    let texts = texts_in(&tree);
    assert_eq!(texts.len(), 31);
    assert_eq!(texts[30], "短い");
    assert!(texts[..30].iter().all(|t| t.len() > 90_000 && t.len() < long.len()));
    let rest = |tree: &WitTree| {
        let links = links(all(tree));
        let label = "長いので、ここから先は GitHub で見る";
        links
            .into_iter()
            .filter(|l| l.0 == label)
            .map(|l| l.1)
            .collect::<Vec<_>>()
    };
    assert_eq!(rest(&tree).len(), 30);
    assert_eq!(rest(&tree)[..2], [URL.to_owned(), format!("{URL}#issuecomment-1")]);
}

#[test]
fn one_long_body_is_left_whole() {
    let long = "あ".repeat(65_536);
    let tree = open(vec![], detail(json!({ "body": long }))).draw();
    assert_eq!(texts_in(&tree), [long]);
}

#[test]
fn it_says_that_the_agent_cannot_be_asked_without_a_worktree_or_why_not() {
    let without = json!({ "place": { "primary": "/work/app" } });
    let tree = open(vec![reviewed(without)], detail(json!({}))).draw();
    assert!(all(&tree).says("この Pull request の worktree が無いので、Agent に頼めません。"));
}

#[test]
fn github_is_read_again_once_the_work_asked_for_ends_and_it_says_so_until_then() {
    // No list holds it: the panel goes by what it read alone.
    let s = open(vec![], detail(json!({ "pr": reviewed(json!({})) })));
    assert!(!all(&s.draw()).says(MERGING));
    s.sessions(&[at_work()]);
    assert!(all(&s.draw()).says(MERGING));
    assert_eq!(s.calls("detail").len(), 1);

    s.answers.borrow_mut().detail = Some(Ok(detail(json!({ "pr": reviewed(json!({ "state": "merged" })) }))));
    s.sessions(&[]);
    let tree = s.view.render();
    assert!(all(&tree).says(MERGING));
    assert!(
        all(&tree)
            .hints()
            .iter()
            .any(|h| h.contains("GitHub から読み直しています"))
    );
    s.host.run_tasks();
    let fresh = json!({ "repo": "4rtofl/app", "number": 7, "fresh": true });
    assert_eq!(s.calls("detail").last().unwrap().1, fresh);
    assert_eq!(s.calls("list").last().unwrap().1["fresh"], json!(true));
    let tree = s.draw();
    assert!(!all(&tree).says(MERGING) && all(&tree).says("閉じられています"));
    // Once, however often it is drawn.
    s.draw();
    assert_eq!(s.calls("detail").len(), 2);
}

#[test]
fn two_panels_read_github_once_for_one_end_and_one_opened_later_does_not() {
    let s = open(vec![reviewed(json!({}))], detail(json!({ "pr": reviewed(json!({})) })));
    let other: FakeView<Views> = s.host.view(panel("4rtofl/app", "7"));
    s.sessions(&[at_work()]);
    s.draw();
    other.render();
    s.sessions(&[]);
    s.view.render();
    other.render();
    s.host.run_tasks();
    assert_eq!(s.calls("detail").len(), 2);
    let later: FakeView<Views> = s.host.view(panel("4rtofl/app", "7"));
    later.render();
    s.host.run_tasks();
    assert_eq!(s.calls("detail").len(), 2);
    // GitHub was read and still says it is open: what was asked did not get done, and nothing hides that.
    assert!(!all(&later.render()).says(MERGING));
}

/// The panel is beside the page, which is told of the sessions first.
#[test]
fn what_the_panel_shows_is_read_again_too_when_the_page_sees_the_end_first() {
    let s = open(vec![reviewed(json!({}))], detail(json!({ "pr": reviewed(json!({})) })));
    let page: FakeView<Views> = s.host.view(ViewContext {
        slot: "page".into(),
        id: "review".into(),
        ..ViewContext::default()
    });
    s.host.run_tasks();
    s.sessions(&[at_work()]);
    page.render();
    s.draw();
    assert_eq!(s.calls("detail").len(), 1);

    s.answers.borrow_mut().detail = Some(Ok(detail(json!({ "body": "直しました。" }))));
    s.sessions(&[]);
    page.render();
    s.host.run_tasks();
    let fresh = json!({ "repo": "4rtofl/app", "number": 7, "fresh": true });
    let read = s.calls("detail");
    assert_eq!((read.len(), &read[read.len() - 1].1), (2, &fresh));
    assert_eq!(texts_in(&s.draw()), ["直しました。"]);
}

#[test]
fn a_session_at_work_on_something_else_shows_where_there_would_be_a_button() {
    let plain = json!({ "primary": "/work/app", "worktree": { "path": "/work/review-7" } });
    let s = open(vec![reviewed(json!({ "place": plain }))], detail(json!({})));
    s.sessions(&[at_work()]);
    assert!(all(&s.draw()).says("セッションが作業しています"));
}
