// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The panels of a session on a fake host: the list of the open issues or pull requests, and one of them.

mod drawn;

use std::time::Duration;

use drawn::{button, goes_to, meta, nodes, place_of, rows, says, texts, tone_of};
use gasho_plugin::ExecError;
use gasho_plugin::daemon::{DaemonPlugin, github};
use gasho_plugin::testing::{FakeHost, FakeView, GithubCall};
use gasho_plugin::tree::{EventValue, Part, Tone, UiEvent, WitTree, action, to_json};
use gasho_plugin::view::{GithubRepo, ScreenAction, Session, SessionRepo, ViewContext};
use gasho_plugin_git::Git;
use serde_json::{Value, json};

type Panel = FakeView<<Git as DaemonPlugin>::View>;

fn github(name: &str) -> GithubRepo {
    GithubRepo {
        owner: "4rtofl".into(),
        name: name.into(),
    }
}

/// A session in the repository 4rtofl/app.
fn in_app() -> Session {
    Session {
        id: "s1".into(),
        machine: "m1".into(),
        cwd: "/work/app".into(),
        github: Some(github("app")),
        ..Session::default()
    }
}

/// A session in a folder of repositories: `true` for those on GitHub.
fn in_folder(repos: &[(&str, bool)]) -> Session {
    let repo = |(path, on_github): &(&str, bool)| SessionRepo {
        path: (*path).into(),
        dir: format!("/work/{path}"),
        github: on_github.then(|| github(path)),
        branch: None,
    };
    Session {
        cwd: "/work".into(),
        github: None,
        repos: repos.iter().map(repo).collect(),
        ..in_app()
    }
}

/// The panel `id`, once what it reads was read.
fn panel(host: &FakeHost, session: Session, id: &str, params: &[(&str, &str)]) -> Panel {
    let view = host.view(ViewContext {
        slot: "session-panel".into(),
        id: id.into(),
        params: params.iter().map(|(n, v)| ((*n).into(), (*v).into())).collect(),
        session: Some(session),
        ..ViewContext::default()
    });
    host.run_tasks();
    view
}

/// What gh answers from now on, to any read.
fn answers(host: &FakeHost, answer: Result<Value, &'static str>) {
    host.on_github(move |_| match &answer {
        Ok(json) => Ok(github::Output {
            stdout: json.to_string(),
            stderr: String::new(),
        }),
        Err(why) => Err(ExecError::exited(1, "", *why)),
    });
}

fn issue(number: u32, title: &str) -> Value {
    json!({
        "number": number,
        "title": title,
        "url": format!("https://github.com/4rtofl/app/issues/{number}"),
        "author": { "login": "ama" },
        "createdAt": "2026-11-17T10:00:00Z",
        "updatedAt": "2026-11-18T10:00:00Z",
        "labels": [],
    })
}

/// `more` in place of what `base` has.
fn with(mut base: Value, more: Value) -> Value {
    let fields = more.as_object().unwrap().clone();
    base.as_object_mut().unwrap().extend(fields);
    base
}

fn repo_of(call: &GithubCall) -> &str {
    let at = call.args.iter().position(|a| a == "--repo").unwrap();
    &call.args[at + 1]
}

fn title(tree: &WitTree) -> (&str, Option<&str>) {
    let head = tree.header.as_ref().unwrap();
    (&head.title, head.subtitle.as_deref())
}

const RELOAD: &str = "再読み込み";

fn manifest() -> Value {
    serde_json::from_str(include_str!("../gasho-plugin.json")).unwrap()
}

// ---- the list ----

#[test]
fn a_session_with_a_repository_on_github_has_the_two_buttons_where_they_were() {
    let panels = &manifest()["wasm"]["contributes"]["sessionPanel"];
    let buttons: Vec<&Value> = panels
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p.get("label").is_some())
        .collect();
    assert_eq!(
        json!(buttons),
        json!([
            {
                "id": "issues", "label": "Issues", "icon": "circle-dot", "title": "このリポジトリの Issue を開く",
                "when": "github", "order": 300, "group": "github",
            },
            {
                "id": "pulls", "label": "Pull requests", "icon": "git-pull-request",
                "title": "このリポジトリの Pull request を開く", "when": "github", "order": 300, "group": "github",
            },
        ])
    );
}

/// GitHub (github/) declares the same one: its test compares the two.
#[test]
fn the_two_buttons_are_in_the_group_github_which_plugin_api_2_3_brought() {
    let m = manifest();
    assert_eq!((&m["api"], &m["wasm"]["api"]), (&json!("2.3"), &json!("2.3")));
    assert_eq!(
        m["wasm"]["contributes"]["sessionPanelGroups"],
        json!([{ "id": "github", "label": "GitHub", "icon": "github", "title": "GitHub のパネルを開く", "order": 300 }])
    );
}

#[test]
fn each_button_and_each_link_with_a_kind_opens_its_own_list() {
    for (id, params, command, name) in [
        ("issues", vec![], "issue", "Issues"),
        ("pulls", vec![], "pr", "Pull requests"),
        ("list", vec![("kind", "issues")], "issue", "Issues"),
        ("list", vec![("kind", "pulls")], "pr", "Pull requests"),
        ("list", vec![], "issue", "Issues"),
    ] {
        let host = FakeHost::new();
        answers(&host, Ok(json!([])));
        let view = panel(&host, in_app(), id, &params);
        let calls = host.github_calls();
        assert_eq!(
            (calls.len(), calls[0].args[0].as_str()),
            (1, command),
            "{id} {params:?}"
        );
        assert_eq!(title(&view.render()), (name, Some("4rtofl/app")), "{id} {params:?}");
    }
}

#[test]
fn a_row_says_how_it_stands_its_number_author_time_draft_review_branches_and_labels() {
    let host = FakeHost::new();
    let labels = json!([{ "name": "bug", "color": "d73a4a" }]);
    let draft = json!({ "isDraft": true, "headRefName": "feat/x", "baseRefName": "main", "labels": labels });
    let asked = json!({ "headRefName": "fix/y", "baseRefName": "main", "reviewDecision": "CHANGES_REQUESTED" });
    let pulls = json!([
        with(issue(12, "画面を直す"), draft),
        with(issue(9, "版を上げる"), asked)
    ]);
    answers(&host, Ok(pulls));
    let view = panel(&host, in_app(), "list", &[("kind", "pulls")]);
    let tree = view.render();
    let rows = rows(&tree);
    let told: Vec<_> = rows
        .iter()
        .map(|r| {
            let icon = r.icon.as_ref().unwrap();
            (
                r.title.as_str(),
                icon.name.as_str(),
                icon.label.as_deref().unwrap(),
                meta(&tree, r),
            )
        })
        .collect();
    assert_eq!(
        told,
        [
            (
                "画面を直す",
                "git-pull-request-draft",
                "下書きの Pull request",
                vec!["#12", "ama", "更新", "<time>", "下書き", "feat/x → main", "bug"],
            ),
            (
                "版を上げる",
                "git-pull-request",
                "Pull request",
                vec!["#9", "ama", "更新", "<time>", "修正の依頼あり", "fix/y → main"],
            ),
        ]
    );
    let color = nodes(&tree).into_iter().find_map(|n| match &n.part {
        Part::Badge(b) if b.label == "bug" => b.color.as_deref(),
        _ => None,
    });
    assert_eq!(color, Some("#d73a4a"));
    // When it was read, and the way to GitHub.
    assert!(says(&tree, "に読み込み"));
    let link = button(&tree, "GitHub").unwrap();
    assert_eq!(goes_to(&link.press).0, "https://github.com/4rtofl/app/pulls");
}

#[test]
fn an_issue_of_the_list_is_marked_as_one() {
    let host = FakeHost::new();
    answers(&host, Ok(json!([issue(12, "画面を直す")])));
    let view = panel(&host, in_app(), "list", &[("kind", "issues")]);
    let tree = view.render();
    let icon = rows(&tree)[0].icon.clone().unwrap();
    assert_eq!(
        (icon.name.as_str(), icon.label.as_deref()),
        ("circle-dot", Some("Issue"))
    );
}

#[test]
fn a_list_cut_at_50_says_so() {
    for (open, shown, told) in [(50, 50, false), (51, 50, true)] {
        let host = FakeHost::new();
        let all: Vec<Value> = (1..=open).map(|n| issue(n, "題")).collect();
        answers(&host, Ok(all.into()));
        let view = panel(&host, in_app(), "list", &[("kind", "issues")]);
        let tree = view.render();
        let note = "新しいものから 50 件を表示しています。すべては GitHub で見られます。";
        assert_eq!((rows(&tree).len(), says(&tree, note)), (shown, told));
    }
}

#[test]
fn an_item_opens_in_place_of_the_list_in_the_same_panel_with_the_repository_it_came_from() {
    let host = FakeHost::new();
    answers(&host, Ok(json!([issue(5, "版を上げる")])));
    let view = panel(&host, in_folder(&[("lib", true)]), "pulls", &[]);
    let tree = view.render();
    let press = rows(&tree)[0].press.clone().unwrap();
    assert_eq!(
        goes_to(&press),
        ("pulls".into(), vec![("number", "5"), ("repo", "lib")])
    );
}

#[test]
fn the_panel_goes_to_one_of_the_list_and_back_and_each_has_a_place_of_its_own_to_scroll() {
    let host = FakeHost::new();
    host.on_github(|c| {
        let answer = match c.args[1].as_str() {
            "list" => json!([issue(12, "画面を直す")]),
            _ => pull(json!({})),
        };
        Ok(github::Output {
            stdout: answer.to_string(),
            stderr: String::new(),
        })
    });
    let view = panel(&host, in_app(), "issues", &[]);
    let root = |tree: &WitTree| tree.nodes.last().unwrap().key.clone().unwrap();
    let list = view.render();
    view.change(|c| c.params = vec![("number".into(), "12".into())]);
    host.run_tasks();
    let item = view.render();
    assert_eq!(title(&item).0, "Issue #12");
    assert!(says(&item, "本文です"));
    // Only what shows is read, and gh is asked again whenever it comes back.
    assert_eq!(host.github_calls().len(), 2);
    view.change(|c| c.params.clear());
    let back = view.render();
    assert_eq!(rows(&back)[0].title, "画面を直す");
    assert_eq!(root(&back), root(&list));
    assert_ne!(root(&item), root(&list));
    host.run_tasks();
    assert_eq!(host.github_calls().len(), 3);
}

fn tabs(tree: &WitTree) -> Option<(String, Vec<String>)> {
    nodes(tree).into_iter().find_map(|n| match &n.part {
        Part::Tabs(t) => Some((t.selected.clone(), t.tabs.iter().map(|t| t.label.clone()).collect())),
        _ => None,
    })
}

#[test]
fn in_a_folder_of_several_repositories_shows_those_on_github_as_tabs_and_reads_the_first_one() {
    let host = FakeHost::new();
    answers(&host, Ok(json!([])));
    let folder = in_folder(&[("app", true), ("notes", false), ("lib", true)]);
    let view = panel(&host, folder, "issues", &[]);
    let both = vec!["app".to_owned(), "lib".to_owned()];
    assert_eq!(tabs(&view.render()), Some(("app".into(), both.clone())));
    assert_eq!(repo_of(&host.github_calls()[0]), "4rtofl/app");

    view.handle(UiEvent {
        action: "repo".into(),
        key: None,
        value: EventValue::Text("lib".into()),
    })
    .unwrap();
    let params: Vec<(String, String)> = vec![("repo".into(), "lib".into())];
    let replaced = ScreenAction::ReplacePanel {
        panel: "issues".into(),
        params: params.clone(),
    };
    assert_eq!(view.screen_actions(), [replaced]);
    // The app goes there: the same view has the new params.
    view.change(|c| c.params = params);
    host.run_tasks();
    let tree = view.render();
    assert_eq!(
        (tabs(&tree), title(&tree).1),
        (Some(("lib".into(), both)), Some("4rtofl/lib"))
    );
    assert_eq!(repo_of(host.github_calls().last().unwrap()), "4rtofl/lib");
}

#[test]
fn one_repository_alone_has_no_tabs() {
    let host = FakeHost::new();
    answers(&host, Ok(json!([])));
    let view = panel(&host, in_folder(&[("app", true), ("notes", false)]), "list", &[]);
    assert_eq!(tabs(&view.render()), None);
}

#[test]
fn reads_nothing_in_a_folder_whose_repositories_are_none_on_github_and_says_so() {
    let host = FakeHost::new();
    let view = panel(&host, in_folder(&[("notes", false)]), "list", &[("kind", "pulls")]);
    let tree = view.render();
    assert!(says(
        &tree,
        "このセッションのフォルダーには、GitHub のリポジトリがありません。"
    ));
    assert_eq!(
        (title(&tree), host.github_calls().len()),
        (("Pull requests", Some("/work")), 0)
    );
    assert!(button(&tree, RELOAD).unwrap().disabled);
    assert!(button(&tree, "GitHub").is_none());
}

#[test]
fn an_empty_list_and_a_repository_without_issues_say_which_they_are() {
    let nothing = "GraphQL: the 'o/app' repository has disabled issues";
    for (kind, answer, text) in [
        ("issues", Ok(json!([])), "開いている Issue はありません。"),
        ("pulls", Ok(json!([])), "開いている Pull request はありません。"),
        (
            "issues",
            Err(nothing),
            "このリポジトリでは Issue が無効になっています。",
        ),
    ] {
        let host = FakeHost::new();
        answers(&host, answer);
        let view = panel(&host, in_app(), "list", &[("kind", kind)]);
        assert!(says(&view.render(), text), "{text}");
    }
}

#[test]
fn what_was_read_stays_with_why_it_could_not_be_read_again() {
    let host = FakeHost::new();
    host.answers_after(Duration::from_secs(1));
    answers(&host, Ok(json!([issue(12, "画面を直す")])));
    let view = panel(&host, in_app(), "list", &[("kind", "issues")]);
    assert!(says(&view.render(), "読み込み中…"));
    host.advance(Duration::from_secs(1));
    assert_eq!(host.github_calls()[0].max_age_seconds, Some(30));

    answers(&host, Err("HTTP 500: oops"));
    view.handle(action("reload")).unwrap();
    host.run_tasks();
    assert!(button(&view.render(), RELOAD).unwrap().busy);
    host.advance(Duration::from_secs(1));
    // gh was asked, not what gasho-daemon kept of it.
    assert_eq!(host.github_calls()[1].max_age_seconds, Some(0));
    let tree = view.render();
    assert_eq!(rows(&tree)[0].title, "画面を直す");
    let why = texts(&tree)
        .into_iter()
        .find(|t| t.starts_with("再読み込みできませんでした："));
    assert_eq!(tone_of(&tree, why.expect("why it failed")), Some(Tone::Danger));

    answers(&host, Ok(json!([issue(13, "新しい題")])));
    view.handle(action("reload")).unwrap();
    host.advance(Duration::from_secs(1));
    let tree = view.render();
    assert_eq!(rows(&tree)[0].title, "新しい題");
    assert!(!texts(&tree).iter().any(|t| t.contains("できませんでした")));
}

// ---- one of them ----

/// gh's answer for a pull request, with nothing in it but `more`.
fn pull(more: Value) -> Value {
    let base = json!({ "state": "OPEN", "body": "本文です", "comments": [], "assignees": [], "reviews": [] });
    with(with(issue(12, "画面を直す"), base), more)
}

fn item(host: &FakeHost, answer: Value, kind: &str) -> Panel {
    answers(host, Ok(answer));
    panel(host, in_app(), "item", &[("kind", kind), ("number", "12")])
}

#[test]
fn an_issue_says_how_it_stands_who_made_it_who_has_it_its_labels_and_its_text() {
    let host = FakeHost::new();
    let more = json!({
        "assignees": [{ "login": "ama" }, { "login": "toto" }],
        "labels": [{ "name": "bug", "color": "d73a4a" }],
    });
    let view = item(&host, pull(more), "issues");
    let tree = view.render();
    assert_eq!(title(&tree), ("Issue #12", Some("4rtofl/app")));
    assert_eq!(
        texts(&tree),
        [
            "GitHub",
            "",
            "画面を直す",
            "Open",
            "ama が",
            "<time>",
            "に作成",
            "更新",
            "<time>",
            "担当：ama、toto",
            "bug",
            "ama",
            "<time>",
            "本文です",
            "コメントはまだありません。",
        ]
    );
    let link = button(&tree, "GitHub").unwrap();
    assert_eq!(goes_to(&link.press).0, "https://github.com/4rtofl/app/issues/12");
    let back = tree.header.as_ref().unwrap().back.as_ref().unwrap();
    assert_eq!(place_of(back), ("issues".into(), vec![]));
}

#[test]
fn an_item_says_how_it_ended() {
    for (kind, more, label) in [
        ("issues", json!({ "state": "OPEN" }), "Open"),
        (
            "issues",
            json!({ "state": "CLOSED", "stateReason": "COMPLETED" }),
            "Closed",
        ),
        (
            "issues",
            json!({ "state": "CLOSED", "stateReason": "NOT_PLANNED" }),
            "Closed（対応しない）",
        ),
        ("pulls", json!({ "state": "OPEN" }), "Open"),
        ("pulls", json!({ "state": "OPEN", "isDraft": true }), "Draft"),
        ("pulls", json!({ "state": "MERGED" }), "Merged"),
        ("pulls", json!({ "state": "CLOSED" }), "Closed"),
    ] {
        let host = FakeHost::new();
        let view = item(&host, pull(more), kind);
        assert!(says(&view.render(), label), "{kind} {label}");
    }
}

#[test]
fn a_pull_request_has_its_branches_size_and_review() {
    let host = FakeHost::new();
    let commits: Vec<Value> = (0..3).map(|n| json!({ "oid": n.to_string() })).collect();
    let more = json!({
        "headRefName": "feat/x", "baseRefName": "main", "additions": 1234, "deletions": 5, "changedFiles": 7,
        "commits": commits, "reviewDecision": "APPROVED", "body": "",
    });
    let view = item(&host, pull(more), "pulls");
    let tree = view.render();
    for text in [
        "feat/x → main",
        "+1,234",
        "−5",
        "7 ファイル",
        "3 コミット",
        "承認済み",
        "説明はありません。",
    ] {
        assert!(says(&tree, text), "{text}: {:?}", texts(&tree));
    }
    assert_eq!(title(&tree).0, "Pull request #12");
}

#[test]
fn counts_a_pull_requests_checks_by_how_they_went_and_lists_them() {
    let host = FakeHost::new();
    let check = |name: &str, status: &str, conclusion: &str| {
        json!({
            "name": name, "status": status, "conclusion": conclusion, "detailsUrl": format!("https://ci.example/{name}"),
            "startedAt": "2026-11-17T10:00:00Z",
        })
    };
    let checks = json!([
        check("lint", "COMPLETED", "SUCCESS"),
        check("test", "COMPLETED", "FAILURE"),
        check("build", "IN_PROGRESS", ""),
        check("e2e", "COMPLETED", "SUCCESS"),
        check("deploy", "COMPLETED", "SKIPPED"),
    ]);
    let view = item(&host, pull(json!({ "statusCheckRollup": checks })), "pulls");
    let tree = view.render();
    for text in ["チェック：", "失敗 1", "実行中 1", "成功 2", "その他 1"] {
        assert!(says(&tree, text), "{text}: {:?}", texts(&tree));
    }
    let rows = rows(&tree);
    let test = rows.iter().find(|r| r.title == "test").unwrap();
    assert_eq!(rows.len(), 5);
    assert_eq!(goes_to(test.press.as_ref().unwrap()).0, "https://ci.example/test");
}

#[test]
fn puts_comments_and_reviews_in_one_conversation_oldest_first() {
    let host = FakeHost::new();
    let more = json!({
        "comments": [
            { "author": { "login": "ama" }, "createdAt": "2026-11-18T09:00:00Z", "body": "三つ目" },
            { "author": { "login": "ama" }, "createdAt": "2026-11-17T09:00:00Z", "body": "一つ目" },
        ],
        "reviews": [{
            "author": { "login": "toto" }, "submittedAt": "2026-11-17T12:00:00Z", "state": "CHANGES_REQUESTED",
            "body": "二つ目",
        }],
    });
    let view = item(&host, pull(more), "pulls");
    let tree = view.render();
    let said: Vec<&str> = texts(&tree)
        .into_iter()
        .filter(|t| ["一つ目", "二つ目", "三つ目", "修正を依頼"].contains(t))
        .collect();
    assert_eq!(said, ["一つ目", "修正を依頼", "二つ目", "三つ目"]);
}

#[test]
fn does_not_show_the_body_of_a_comment_hidden_on_github() {
    let host = FakeHost::new();
    let spam = json!({
        "author": { "login": "spam" }, "createdAt": "2026-11-18T09:00:00Z", "body": "宣伝です", "isMinimized": true,
    });
    let view = item(&host, pull(json!({ "comments": [spam] })), "pulls");
    let tree = view.render();
    assert!(says(&tree, "GitHub で非表示にされたコメントです。"));
    assert!(!says(&tree, "宣伝です"));
}

#[test]
fn lists_the_changed_files_and_says_how_many_more_a_large_pull_request_changes_than_gh_sent() {
    let host = FakeHost::new();
    let files = json!([{ "path": "src/a.ts", "additions": 1, "deletions": 0 }]);
    let view = item(&host, pull(json!({ "changedFiles": 120, "files": files })), "pulls");
    let tree = view.render();
    let shown = texts(&tree);
    let at = shown.iter().position(|t| *t == "変更したファイル（120）").unwrap();
    assert_eq!(
        shown[at..],
        [
            "変更したファイル（120）",
            "src/a.ts",
            "+1",
            "−0",
            "ほかに 119 ファイルあります。GitHub で見られます。"
        ]
    );
}

#[test]
fn a_link_with_the_kind_the_number_and_the_repository_opens_that_one() {
    let host = FakeHost::new();
    answers(&host, Ok(pull(json!({}))));
    let folder = in_folder(&[("app", true), ("lib", true)]);
    let params = [("kind", "pulls"), ("number", "12"), ("repo", "lib")];
    // A link of before, and one of now.
    let _now = panel(&host, folder.clone(), "pulls", &params[1..]);
    let view = panel(&host, folder, "item", &params);
    let calls = host.github_calls();
    assert_eq!(calls[0].args, calls[1].args);
    assert_eq!(
        (&calls[0].args[..3], repo_of(&calls[0])),
        (&["pr", "view", "12"].map(String::from)[..], "4rtofl/lib")
    );
    let tree = view.render();
    assert_eq!(title(&tree), ("Pull request #12", Some("4rtofl/lib")));
    let back = tree.header.as_ref().unwrap().back.as_ref().unwrap();
    assert_eq!(place_of(back), ("pulls".into(), vec![("repo", "lib")]));
}

#[test]
fn reads_nothing_for_a_number_that_is_not_one_and_says_it_is_wrong() {
    for number in ["0", "1.5", "x", "", "9999999999"] {
        let host = FakeHost::new();
        let view = panel(&host, in_app(), "item", &[("kind", "issues"), ("number", number)]);
        let tree = view.render();
        assert_eq!(
            tone_of(&tree, "番号が正しくありません。"),
            Some(Tone::Danger),
            "{number}"
        );
        assert_eq!((title(&tree).0, host.github_calls().len()), ("Issue", 0));
        assert!(button(&tree, RELOAD).unwrap().disabled);
    }
}

#[test]
fn reads_nothing_for_a_repository_that_is_not_there_and_says_so() {
    let folder = in_folder(&[("app", true), ("notes", false)]);
    let not_on_github = "このリポジトリは GitHub にありません（origin が GitHub のリポジトリではありません）。";
    for (repo, why) in [("gone", "このリポジトリは見つかりません。"), ("notes", not_on_github)] {
        let host = FakeHost::new();
        let params = [("kind", "issues"), ("number", "12"), ("repo", repo)];
        let view = panel(&host, folder.clone(), "item", &params);
        assert!(says(&view.render(), why), "{why}");
        assert_eq!(host.github_calls().len(), 0);
    }
}

/// How large an app gets it, and what it may be at most.
fn assert_fits(tree: &WitTree) {
    let size = to_json(tree).to_string().len();
    assert!(size <= 4 * 1024 * 1024, "{size} bytes");
    assert!(tree.nodes.len() <= 10_000, "{} nodes", tree.nodes.len());
}

/// The numbers of the comments that show ("17 …").
fn shown(tree: &WitTree) -> Vec<usize> {
    let number = |t: &str| t.split_once(' ')?.0.parse().ok();
    let markdown = nodes(tree).into_iter().filter_map(|n| match &n.part {
        Part::Markdown(m) => Some(m.text.as_str()),
        _ => None,
    });
    markdown.filter_map(number).collect()
}

fn commented(n: usize, body: &str) -> Value {
    let at = format!("2026-11-17T{:02}:{:02}:00Z", n / 60, n % 60);
    let url = format!("https://github.com/4rtofl/app/issues/12#issuecomment-{n}");
    json!({ "author": { "login": "ama" }, "createdAt": at, "body": format!("{n} {body}"), "url": url })
}

#[test]
fn a_long_issue_shows_its_newest_comments_and_the_others_when_asked() {
    let host = FakeHost::new();
    // Of three bytes a letter: 12 MB in all.
    let body = "長".repeat(20_000);
    let comments: Vec<Value> = (0..200).map(|n| commented(n, &body)).collect();
    let text = "本".repeat(60_000);
    let view = item(&host, pull(json!({ "comments": comments, "body": text })), "issues");
    let mut tree = view.render();
    assert_fits(&tree);
    let mut seen = shown(&tree);
    assert!(
        seen.len() > 1 && seen.is_sorted() && seen.last() == Some(&199),
        "{seen:?}"
    );
    assert!(button(&tree, "新しいコメントを出す").is_none());

    let mut oldest = seen[0];
    while button(&tree, "古いコメントを出す").is_some() {
        view.handle(action("older")).unwrap();
        assert_eq!(host.invalidated().last().map(String::as_str), Some(view.instance()));
        tree = view.render();
        assert_fits(&tree);
        let now = shown(&tree);
        assert!(now[0] < oldest && now.contains(&oldest), "{now:?} after {oldest}");
        oldest = now[0];
        seen.extend(now);
    }
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen, (0..200).collect::<Vec<_>>());
    // And back to the newest.
    while button(&tree, "新しいコメントを出す").is_some() {
        view.handle(action("newer")).unwrap();
        tree = view.render();
    }
    assert_eq!(shown(&tree).last(), Some(&199));
}

#[test]
fn two_hundred_short_comments_all_show_at_once() {
    let host = FakeHost::new();
    let comments: Vec<Value> = (0..200).map(|n| commented(n, "短い")).collect();
    let view = item(&host, pull(json!({ "comments": comments })), "issues");
    let tree = view.render();
    assert_fits(&tree);
    assert_eq!(shown(&tree), (0..200).collect::<Vec<_>>());
    assert!(button(&tree, "古いコメントを出す").is_none());
}

#[test]
fn says_how_many_comments_were_not_read() {
    let host = FakeHost::new();
    let comments: Vec<Value> = (0..203).map(|n| commented(n, "短い")).collect();
    let view = item(&host, pull(json!({ "comments": comments })), "issues");
    assert!(says(
        &view.render(),
        "古いコメント 3 件は省いています。GitHub で読めます。"
    ));
}

#[test]
fn an_item_that_could_not_be_read_again_stays_with_why() {
    let host = FakeHost::new();
    let view = item(&host, pull(json!({})), "pulls");
    answers(&host, Err("HTTP 500: oops"));
    view.handle(action("reload")).unwrap();
    host.run_tasks();
    let tree = view.render();
    assert!(says(&tree, "本文です"));
    assert!(
        texts(&tree)
            .iter()
            .any(|t| t.starts_with("再読み込みできませんでした："))
    );
}

// ---- what the hub part asks for ----

#[test]
fn the_hub_part_reads_the_list_of_a_session_it_names_and_an_app_does_not() {
    let host = FakeHost::new();
    host.sessions(&[in_folder(&[("app", true)])]);
    answers(&host, Ok(json!([issue(12, "画面を直す")])));
    let ask = |caller: &str, params: Value| {
        let call = gasho_plugin::daemon::Call {
            caller: caller.into(),
            ..Default::default()
        };
        host.run_until(Git::call("list".into(), params.to_string(), call))
    };
    let params = json!({ "kind": "issues", "session": "s1", "repo": "app" });
    let answer: Value = serde_json::from_str(&ask("hub", params.clone()).unwrap()).unwrap();
    assert_eq!(answer["items"].as_array().unwrap().len(), 1);
    // Only what the session's folder has.
    for wrong in [
        json!({ "session": "s1", "repo": "other" }),
        json!({ "session": "gone" }),
    ] {
        assert!(ask("hub", with(wrong, json!({ "kind": "issues" }))).is_err());
    }
    assert!(ask("app", params).is_err());
    assert_eq!(host.github_calls().len(), 1);
}

#[test]
fn the_panels_of_the_links_people_kept_are_there_without_a_button() {
    let panels = &manifest()["wasm"]["contributes"]["sessionPanel"];
    for id in ["list", "item"] {
        assert!(panels.as_array().unwrap().contains(&json!({ "id": id })), "{id}");
    }
}

#[test]
fn there_is_no_javascript_and_only_github_is_read() {
    let m = manifest();
    assert_eq!(
        (&m["web"], &m["daemon"], &m["permissions"]),
        (&Value::Null, &Value::Null, &Value::Null)
    );
    assert_eq!(m["wasm"]["permissions"], json!(["github.read"]));
}
