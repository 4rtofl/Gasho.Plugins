// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The panels of a session on a fake host: the runs, the projects and the packages of its repository, and one of each.

mod drawn;

use std::time::Duration;

use drawn::{button, goes_to, meta, nodes, place_of, rows, says, texts, tone_of};
use gasho_plugin::ExecError;
use gasho_plugin::daemon::{DaemonPlugin, github};
use gasho_plugin::testing::{FakeHost, FakeView, GithubCall};
use gasho_plugin::tree::{
    BoardColumn, Button, Disclosure, EventValue, Part, Row, Select, Tone, UiEvent, WitTree, action, to_json,
};
use gasho_plugin::view::{GithubRepo, ScreenAction, Session, SessionRepo, ViewContext, Worktree};
use gasho_plugin_github::GitHub;
use serde_json::{Value, json};

type Panel = FakeView<<GitHub as DaemonPlugin>::View>;
type Params<'a> = &'a [(&'a str, &'a str)];

fn github(name: &str) -> GithubRepo {
    GithubRepo {
        owner: "4rtofl".into(),
        name: name.into(),
    }
}

/// A session in the repository 4rtofl/app, on the branch feat/1-x.
fn in_app() -> Session {
    Session {
        id: "s1".into(),
        machine: "m1".into(),
        cwd: "/work/app".into(),
        github: Some(github("app")),
        branch: Some("feat/1-x".into()),
        ..Session::default()
    }
}

/// A session in a folder of repositories: `true` for those on GitHub.
fn in_folder(repos: &[(&str, bool)]) -> Session {
    let repo = |(path, on_github): &(&str, bool)| SessionRepo {
        path: (*path).into(),
        dir: format!("/work/{path}"),
        github: on_github.then(|| github(path)),
        branch: Some(format!("feat/{path}")),
    };
    Session {
        cwd: "/work".into(),
        github: None,
        branch: None,
        repos: repos.iter().map(repo).collect(),
        ..in_app()
    }
}

/// The panel `id`, once what it reads was read.
fn panel(host: &FakeHost, session: Session, id: &str, params: Params) -> Panel {
    let view = host.view(ViewContext {
        slot: "session-panel".into(),
        id: id.into(),
        params: owned(params),
        session: Some(session),
        ..ViewContext::default()
    });
    host.run_tasks();
    view
}

fn owned(params: Params) -> Vec<(String, String)> {
    params.iter().map(|(n, v)| ((*n).into(), (*v).into())).collect()
}

fn says_json(json: &Value) -> Result<github::Output, ExecError> {
    Ok(github::Output {
        stdout: json.to_string(),
        stderr: String::new(),
    })
}

/// What gh answers from now on: by the words of its arguments.
fn answers(host: &FakeHost, answer: impl Fn(&str) -> Value + 'static) {
    host.on_github(move |c| says_json(&answer(&c.args.join(" "))));
}

fn fails(host: &FakeHost, why: &'static str) {
    host.on_github(move |_| Err(ExecError::exited(1, "", why)));
}

/// `more` in place of what `base` has.
fn with(mut base: Value, more: Value) -> Value {
    let fields = more.as_object().unwrap().clone();
    base.as_object_mut().unwrap().extend(fields);
    base
}

fn calls(host: &FakeHost, of: &str) -> Vec<String> {
    let all = host.github_calls().into_iter();
    all.map(|c: GithubCall| c.args.join(" "))
        .filter(|a| a.starts_with(of))
        .collect()
}

fn title(tree: &WitTree) -> (&str, Option<&str>) {
    let head = tree.header.as_ref().unwrap();
    (&head.title, head.subtitle.as_deref())
}

fn root(tree: &WitTree) -> &str {
    tree.nodes.last().unwrap().key.as_deref().unwrap()
}

/// Where the button back of the head goes.
fn back(tree: &WitTree) -> (String, Vec<(&str, &str)>) {
    place_of(tree.header.as_ref().unwrap().back.as_ref().unwrap())
}

fn select<'t>(tree: &'t WitTree, label: &str) -> Option<&'t Select> {
    nodes(tree).into_iter().find_map(|n| match &n.part {
        Part::Select(s) if s.label == label => Some(s),
        _ => None,
    })
}

fn options(select: &Select) -> Vec<(&str, &str)> {
    let all = select.options.iter();
    all.map(|o| (o.value.as_str(), o.label.as_str())).collect()
}

fn folds(tree: &WitTree) -> Vec<&Disclosure> {
    let all = nodes(tree).into_iter();
    all.filter_map(|n| match &n.part {
        Part::Disclosure(d) => Some(d),
        _ => None,
    })
    .collect()
}

fn icon(row: &Row) -> (&str, Tone, Option<&str>) {
    let icon = row.icon.as_ref().unwrap();
    (&icon.name, icon.tone, icon.label.as_deref())
}

fn picks(view: &Panel, action: &str, value: &str) -> ScreenAction {
    view.handle(UiEvent {
        action: action.into(),
        key: None,
        value: EventValue::Text(value.into()),
    })
    .unwrap();
    view.screen_actions().pop().unwrap()
}

fn replaced(panel: &str, params: Params) -> ScreenAction {
    ScreenAction::ReplacePanel {
        panel: panel.into(),
        params: owned(params),
    }
}

const RELOAD: &str = "再読み込み";
const NO_REPO: &str = "このセッションのフォルダーには、GitHub のリポジトリがありません。";

// ---- what every panel has ----

#[test]
fn a_session_with_a_repository_on_github_has_the_three_buttons_which_stay_pressed_for_one_of_their_list() {
    let manifest: Value = serde_json::from_str(include_str!("../gasho-plugin.json")).unwrap();
    assert_eq!(
        manifest["wasm"]["contributes"]["sessionPanel"],
        json!([
            {
                "id": "actions", "label": "Actions", "icon": "circle-play",
                "title": "このリポジトリの GitHub Actions の実行を開く", "when": "github", "order": 310, "opens": "run",
                "group": "github",
            },
            {
                "id": "projects", "label": "Projects", "icon": "square-kanban", "title": "このリポジトリの Project を開く",
                "when": "github", "order": 320, "opens": "project",
                "group": "github",
            },
            {
                "id": "packages", "label": "Packages", "icon": "box", "title": "このリポジトリのパッケージを開く",
                "when": "github", "order": 330, "opens": "package",
                "group": "github",
            },
            { "id": "run" },
            { "id": "project" },
            { "id": "package" },
        ])
    );
}

/// A group is shared by the plugins that name it, and either of the two may be there alone.
#[test]
fn the_three_buttons_are_in_the_group_github_declared_as_git_declares_it() {
    let github: Value = serde_json::from_str(include_str!("../gasho-plugin.json")).unwrap();
    let git: Value = serde_json::from_str(include_str!("../../git/gasho-plugin.json")).unwrap();
    assert_eq!((&github["api"], &github["wasm"]["api"]), (&json!("2.3"), &json!("2.3")));
    let groups = &github["wasm"]["contributes"]["sessionPanelGroups"];
    assert_eq!(
        *groups,
        json!([{ "id": "github", "label": "GitHub", "icon": "github", "title": "GitHub のパネルを開く", "order": 300 }])
    );
    assert_eq!(*groups, git["wasm"]["contributes"]["sessionPanelGroups"]);
}

/// Answers of gh for every panel, each with one thing.
fn github_of_one(args: &str) -> Value {
    if args.starts_with("workflow") {
        json!([])
    } else if args.starts_with("run list") {
        json!([run(json!({}))])
    } else if args.starts_with("run view") {
        with(run(json!({})), json!({ "jobs": [] }))
    } else if args.contains("projectV2(number") {
        board(json!([]), false)
    } else if args.contains("projectsV2") {
        projects(json!([project(3, "ロードマップ", false)]), json!([]), json!([]))
    } else if args.contains("viewer") {
        owner()
    } else if args.contains("/versions") {
        json!([version(1, "1.2.0")])
    } else if args.contains("package_type=npm") {
        json!([package("npm", "app")])
    } else if args.contains("package_type=") {
        json!([])
    } else {
        package("npm", "app")
    }
}

const LISTS: [&str; 3] = ["actions", "projects", "packages"];
/// One of each list, in its panel and in the one of the links people kept.
const ONES: [(&str, &str, Params); 3] = [
    ("actions", "run", &[("id", "11")]),
    ("projects", "project", &[("number", "3")]),
    ("packages", "package", &[("type", "npm"), ("name", "app")]),
];

#[test]
fn every_panel_says_its_repository_and_when_it_read_and_opens_github() {
    let list = |id: &'static str, title: &'static str, url: &'static str| (id, [].as_slice(), title, url);
    for (id, params, name, url) in [
        list("actions", "Actions", "https://github.com/4rtofl/app/actions"),
        list("projects", "Projects", "https://github.com/4rtofl/app/projects"),
        list("packages", "Packages", "https://github.com/4rtofl/app/packages"),
        (
            "run",
            ONES[0].2,
            "CI #7",
            "https://github.com/4rtofl/app/actions/runs/11",
        ),
        (
            "project",
            ONES[1].2,
            "ロードマップ",
            "https://github.com/orgs/4rtofl/projects/3",
        ),
        (
            "package",
            ONES[2].2,
            "app",
            "https://github.com/4rtofl/app/pkgs/npm/app",
        ),
    ] {
        let host = FakeHost::new();
        answers(&host, github_of_one);
        let view = panel(&host, in_app(), id, params);
        let tree = view.render();
        assert_eq!(title(&tree), (name, Some("4rtofl/app")), "{id}");
        assert_eq!(goes_to(&button(&tree, "GitHub").unwrap().press).0, url, "{id}");
        assert!(says(&tree, "に読み込み"), "{id}: {:?}", texts(&tree));
    }
}

#[test]
fn a_panel_goes_to_one_of_its_list_and_back_and_each_has_a_place_of_its_own_to_scroll() {
    for (id, one, params) in ONES {
        let host = FakeHost::new();
        answers(&host, github_of_one);
        let view = panel(&host, in_app(), id, &[]);
        let list = view.render();
        let (to, with) = goes_to(rows(&list)[0].press.as_ref().unwrap());
        assert_eq!((to.as_str(), with.as_slice()), (id, params));

        view.change(|c| c.params = owned(params));
        host.run_tasks();
        let shown = view.render();
        assert_ne!(root(&shown), root(&list), "{id}");
        assert_eq!(back(&shown), (id.into(), vec![]));
        // The panel of the links people kept shows the same, and goes back to the list too.
        let kept = panel(&host, in_app(), one, params).render();
        assert_eq!((title(&kept), root(&kept)), (title(&shown), root(&shown)));
        assert_eq!(back(&kept), (id.into(), vec![]));

        view.change(|c| c.params.clear());
        let again = view.render();
        assert_eq!((root(&again), rows(&again).len()), (root(&list), 1), "{id}");
    }
}

#[test]
fn reads_nothing_for_a_folder_without_a_repository_on_github_and_says_so() {
    for id in LISTS {
        for session in [
            Session {
                github: None,
                ..in_app()
            },
            in_folder(&[("notes", false)]),
        ] {
            let host = FakeHost::new();
            let cwd = session.cwd.clone();
            let view = panel(&host, session, id, &[]);
            let tree = view.render();
            assert!(says(&tree, NO_REPO), "{id}");
            assert_eq!(title(&tree).1, Some(cwd.as_str()));
            assert!(button(&tree, RELOAD).unwrap().disabled);
            assert!(button(&tree, "GitHub").is_none());
            assert_eq!(host.github_calls().len(), 0);
        }
    }
}

#[test]
fn in_a_folder_of_several_repositories_reads_the_one_of_the_tab_chosen_and_opens_one_of_its_list_with_it() {
    for (id, _, params) in ONES {
        let host = FakeHost::new();
        answers(&host, github_of_one);
        // Only the repositories on GitHub get a tab.
        let folder = in_folder(&[("api", true), ("web", true), ("notes", false)]);
        let view = panel(&host, folder, id, &[("repo", "web")]);
        let tree = view.render();
        let tabs = nodes(&tree).into_iter().find_map(|n| match &n.part {
            Part::Tabs(t) => Some((t.selected.clone(), t.tabs.iter().map(|t| t.label.clone()).collect())),
            _ => None,
        });
        assert_eq!(tabs, Some(("web".into(), vec!["api".to_owned(), "web".to_owned()])));
        assert_eq!(title(&tree).1, Some("4rtofl/web"));
        let call = &host.github_calls()[0].args.join(" ");
        assert!(call.contains("4rtofl/web") || call.contains("name=web"), "{call}");
        assert_eq!(picks(&view, "repo", "api"), replaced(id, &[("repo", "api")]));
        if let Some(row) = rows(&tree).first() {
            let with = [&[("repo", "web")], params].concat();
            assert_eq!(goes_to(row.press.as_ref().unwrap()), (id.into(), with));
        }
    }
}

#[test]
fn reload_has_gh_read_github_again_and_what_was_read_stays_when_it_cannot() {
    for (id, params) in LISTS
        .map(|id| (id, [].as_slice()))
        .into_iter()
        .chain(ONES.map(|o| (o.1, o.2)))
    {
        let host = FakeHost::new();
        answers(&host, github_of_one);
        let view = panel(&host, in_app(), id, params);
        let first = host.github_calls();
        assert!(first.iter().all(|c| c.max_age_seconds != Some(0)), "{id}");
        let before = view.render();
        fails(&host, "HTTP 502: Bad Gateway");
        view.handle(action("reload")).unwrap();
        host.run_tasks();
        let again = &host.github_calls()[first.len()..];
        assert!(
            !again.is_empty() && again.iter().all(|c| c.max_age_seconds == Some(0)),
            "{id}"
        );
        let after = view.render();
        assert!(
            texts(&after)
                .iter()
                .any(|t| t.contains("再読み込みできませんでした：GitHub から読み込めませんでした")),
            "{id}: {:?}",
            texts(&after)
        );
        // The rows and the title are those of before.
        assert_eq!(rows(&after).len(), rows(&before).len(), "{id}");
        assert_eq!(title(&after), title(&before), "{id}");
        assert!(says(&after, "に読み込み"), "{id}");
    }
}

#[test]
fn reads_nothing_for_params_that_name_nothing_and_says_they_are_wrong() {
    let run = "実行の番号が正しくありません。";
    let project = "Project の番号が正しくありません。";
    let package = "パッケージの指定が正しくありません。";
    let long = "a".repeat(201);
    let cases: [(&str, Params, &str); 10] = [
        ("run", &[("id", "11;rm")], run),
        ("run", &[], run),
        ("actions", &[("id", "12345678901234567")], run),
        ("project", &[("number", "3x")], project),
        ("projects", &[("number", "1234567890")], project),
        ("project", &[], project),
        ("package", &[("type", "pypi"), ("name", "app")], package),
        ("package", &[("type", "npm")], package),
        ("packages", &[("name", "app")], package),
        ("packages", &[("type", "npm"), ("name", &long)], package),
    ];
    for (id, params, why) in cases {
        let host = FakeHost::new();
        let view = panel(&host, in_app(), id, params);
        let tree = view.render();
        assert!(says(&tree, why), "{id} {params:?}");
        assert!(button(&tree, RELOAD).unwrap().disabled);
        assert_eq!(host.github_calls().len(), 0);
    }
}

#[test]
fn a_run_a_project_and_a_package_that_are_not_there_are_said_so() {
    for (id, params, answer, why) in [
        (
            "run",
            ONES[0].2,
            "failed to get run: HTTP 404: Not Found",
            "この実行（ID 11）は見つかりません。",
        ),
        ("project", ONES[1].2, "", "4rtofl の Project #3 は見つかりません。"),
        (
            "package",
            ONES[2].2,
            "gh: Package not found. (HTTP 404)",
            "このリポジトリのパッケージ app は見つかりません。",
        ),
    ] {
        let host = FakeHost::new();
        host.on_github(move |c| match answer {
            _ if c.args.join(" ").contains("viewer") => says_json(&owner()),
            "" => says_json(&json!({ "data": {} })),
            why => Err(ExecError::exited(1, "", why)),
        });
        let tree = panel(&host, in_app(), id, params).render();
        assert!(says(&tree, why), "{:?}", texts(&tree));
        assert_eq!(tone_of(&tree, why), Some(Tone::Danger));
    }
}

#[test]
fn an_answer_of_gh_of_another_shape_is_said_as_an_empty_one_is() {
    let shapes = [
        json!([]),
        json!("text"),
        json!(1),
        json!(null),
        json!({ "data": [] }),
        json!({ "data": "text" }),
        json!({ "data": { "repository": [] } }),
    ];
    // The packages are read of the repository's owner, whom such an answer does not name.
    let refused = "GitHub で読めませんでした。gh でログインしているアカウントに権限がないか、見つかりません。";
    let none = [
        ("actions", [].as_slice(), "まだ実行がありません。"),
        ("projects", &[], "このリポジトリにつながった Project はありません。"),
        ("project", ONES[1].2, "4rtofl の Project #3 は見つかりません。"),
        (
            "run",
            ONES[0].2,
            "GitHub から読み込めませんでした：gh returned no run 11",
        ),
        ("packages", &[], refused),
        ("package", ONES[2].2, refused),
    ];
    for (id, params, why) in none {
        for shape in &shapes {
            let host = FakeHost::new();
            let answer = shape.clone();
            answers(&host, move |_| answer.clone());
            let tree = panel(&host, in_app(), id, params).render();
            assert!(says(&tree, why), "{id} of {shape}: {:?}", texts(&tree));
        }
    }
}

// ---- Actions ----

fn run(more: Value) -> Value {
    let base = json!({
        "databaseId": 11,
        "number": 7,
        "workflowName": "CI",
        "displayTitle": "テストを足す",
        "headBranch": "feat/1-x",
        "event": "push",
        "status": "completed",
        "conclusion": "success",
        "attempt": 1,
        "createdAt": "2026-11-18T11:50:00Z",
        "startedAt": "2026-11-18T11:50:00Z",
        "updatedAt": "2026-11-18T11:55:23Z",
        "url": "https://github.com/4rtofl/app/actions/runs/11",
    });
    with(base, more)
}

/// gh's answers of the runs: `list`, and the workflows CI and the disabled Old.
fn runs(host: &FakeHost, list: Value) {
    answers(host, move |args| {
        if args.starts_with("workflow") {
            json!([
                { "id": 1, "name": "CI", "path": ".github/workflows/ci.yml", "state": "active" },
                { "id": 2, "name": "Old", "path": ".github/workflows/old.yml", "state": "disabled_manually" },
            ])
        } else {
            list.clone()
        }
    });
}

#[test]
fn a_run_says_its_state_title_workflow_number_branch_event_time_taken_when_and_attempt() {
    let host = FakeHost::new();
    host.now(1_793_534_400_000);
    let fork = json!({ "databaseId": 13, "conclusion": "action_required", "event": "pull_request" });
    let wrong = json!({
        "databaseId": 14, "conclusion": "startup_failure", "workflowName": "", "name": "", "displayTitle": "",
        "headBranch": "", "event": "workflow_dispatch",
    });
    runs(
        &host,
        json!([
            run(json!({ "attempt": 2 })),
            run(json!({ "databaseId": 12, "conclusion": "failure", "event": "schedule" })),
            run(fork),
            run(wrong),
        ]),
    );
    let view = panel(&host, in_app(), "actions", &[]);
    let tree = view.render();
    let rows = rows(&tree);
    let told: Vec<_> = rows
        .iter()
        .map(|r| (r.title.as_str(), icon(r), meta(&tree, r)))
        .collect();
    assert_eq!(
        told,
        [
            (
                "テストを足す",
                ("circle-check", Tone::Success, Some("成功")),
                vec!["CI #7", "feat/1-x", "push", "成功", "5分23秒", "<time>", "2 回目"],
            ),
            (
                "テストを足す",
                ("circle-x", Tone::Danger, Some("失敗")),
                vec!["CI #7", "feat/1-x", "定期", "失敗", "5分23秒", "<time>"],
            ),
            // What has not run at all says no time taken.
            (
                "テストを足す",
                ("circle-alert", Tone::Warning, Some("承認が必要")),
                vec!["CI #7", "feat/1-x", "Pull request", "承認が必要", "<time>"],
            ),
            (
                "ワークフロー",
                ("circle-x", Tone::Danger, Some("失敗")),
                vec!["ワークフロー #7", "手動", "始められなかった", "<time>"],
            ),
        ]
    );
}

#[test]
fn a_run_going_says_the_time_since_it_started() {
    for (seconds, took) in [
        (45, "45秒"),
        (60, "1分"),
        (83, "1分23秒"),
        (7_200, "2時間"),
        (7_500, "2時間5分"),
    ] {
        let host = FakeHost::new();
        host.now(1_795_002_600_000 + seconds * 1_000);
        let going = json!({ "status": "in_progress", "conclusion": "", "startedAt": "2026-11-18T11:50:00Z" });
        runs(&host, json!([run(going)]));
        let view = panel(&host, in_app(), "actions", &[]);
        let tree = view.render();
        assert!(says(&tree, took), "{took}: {:?}", texts(&tree));
        assert_eq!(tone_of(&tree, "実行中"), Some(Tone::Warning));
    }
}

#[test]
fn a_list_cut_at_50_says_so() {
    for (there, shown, told) in [(50, 50, false), (51, 50, true)] {
        let host = FakeHost::new();
        let all: Vec<Value> = (1..=there).map(|n| run(json!({ "databaseId": n }))).collect();
        runs(&host, all.into());
        let view = panel(&host, in_app(), "actions", &[]);
        let tree = view.render();
        let note = "新しいものから 50 件を表示しています。すべては GitHub で見られます。";
        assert_eq!((rows(&tree).len(), says(&tree, note)), (shown, told));
    }
}

#[test]
fn the_workflow_and_the_branch_chosen_stay_in_the_params_and_filter_what_is_read() {
    let host = FakeHost::new();
    runs(
        &host,
        json!([run(json!({ "headBranch": "main" })), run(json!({ "databaseId": 12 }))]),
    );
    let view = panel(&host, in_app(), "actions", &[]);
    let tree = view.render();
    let workflows = select(&tree, "ワークフロー").unwrap();
    assert_eq!(
        (workflows.value.as_str(), options(workflows)),
        (
            "",
            vec![("", "すべてのワークフロー"), ("1", "CI"), ("2", "Old（無効）")]
        )
    );
    let branches = select(&tree, "ブランチ").unwrap();
    // The session's comes first, once.
    assert_eq!(
        options(branches),
        [("", "すべてのブランチ"), ("feat/1-x", "feat/1-x"), ("main", "main")]
    );
    assert_eq!(picks(&view, "workflow", "1"), replaced("actions", &[("workflow", "1")]));
    view.change(|c| c.params = owned(&[("workflow", "1")]));
    assert_eq!(
        picks(&view, "branch", "main"),
        replaced("actions", &[("workflow", "1"), ("branch", "main")])
    );

    // Opened with them, it reads and shows just those.
    let host = FakeHost::new();
    runs(&host, json!([]));
    let view = panel(&host, in_app(), "actions", &[("workflow", "1"), ("branch", "old")]);
    let read = calls(&host, "run list");
    assert!(
        read.iter().any(|a| a.ends_with("--workflow 1 --branch old")),
        "{read:?}"
    );
    let tree = view.render();
    let chosen = |label: &str| select(&tree, label).unwrap().value.clone();
    assert_eq!((chosen("ワークフロー"), chosen("ブランチ")), ("1".into(), "old".into()));
    // A branch without a run of late can still be seen to be the one chosen.
    assert!(options(select(&tree, "ブランチ").unwrap()).contains(&("old", "old")));
    assert!(says(&tree, "この条件の実行はありません。"));
    assert_eq!(picks(&view, "workflow", ""), replaced("actions", &[("branch", "old")]));
}

#[test]
fn filters_chosen_one_after_the_other_before_the_params_come_are_all_kept() {
    let host = FakeHost::new();
    runs(&host, json!([run(json!({ "headBranch": "main" }))]));
    let view = panel(&host, in_app(), "actions", &[]);
    let (first, both) = ([("workflow", "1")], [("workflow", "1"), ("branch", "main")]);
    assert_eq!(picks(&view, "workflow", "1"), replaced("actions", &first));
    // Something else of the view changed meanwhile.
    view.change(|c| c.app.narrow = true);
    assert_eq!(picks(&view, "branch", "main"), replaced("actions", &both));
    // The params of the first choice come, and those of the second are still on their way.
    view.change(|c| c.params = owned(&first));
    assert_eq!(picks(&view, "workflow", "2"), {
        replaced("actions", &[("workflow", "2"), ("branch", "main")])
    });
    // Others than were asked for (the browser's back button): the next choice is made from these.
    view.change(|c| c.params = owned(&[("branch", "old")]));
    assert_eq!(
        picks(&view, "workflow", "1"),
        replaced("actions", &[("workflow", "1"), ("branch", "old")])
    );
    // Back at what shows: nothing comes, and nothing is kept.
    assert_eq!(picks(&view, "workflow", ""), replaced("actions", &[("branch", "old")]));
    view.change(|c| c.params = owned(&first));
    assert_eq!(picks(&view, "branch", "main"), replaced("actions", &both));
}

#[test]
fn a_filter_of_the_repository_left_is_not_taken_to_the_one_chosen() {
    let host = FakeHost::new();
    runs(&host, json!([run(json!({}))]));
    let folder = in_folder(&[("a", true), ("b", true)]);
    let view = panel(&host, folder, "actions", &[]);
    assert_eq!(picks(&view, "repo", "b"), replaced("actions", &[("repo", "b")]));
    // From the tree of "a", before that of "b" shows.
    assert_eq!(picks(&view, "workflow", "1"), replaced("actions", &[("repo", "b")]));
    assert_eq!(view.screen_actions().len(), 1);
    view.change(|c| c.params = owned(&[("repo", "b")]));
    assert_eq!(
        picks(&view, "workflow", "1"),
        replaced("actions", &[("repo", "b"), ("workflow", "1")])
    );
}

#[test]
fn a_repository_without_a_run_says_so() {
    let host = FakeHost::new();
    runs(&host, json!([]));
    let view = panel(&host, in_app(), "actions", &[]);
    assert!(says(&view.render(), "まだ実行がありません。"));
}

fn this_branch(tree: &WitTree) -> Option<&Button> {
    button(tree, "このブランチ")
}

#[test]
fn filters_by_the_sessions_branch_with_one_press_and_a_second_press_shows_every_branch_again() {
    let host = FakeHost::new();
    runs(&host, json!([run(json!({}))]));
    let view = panel(&host, in_app(), "actions", &[("workflow", "1")]);
    let tree = view.render();
    let here = this_branch(&tree).unwrap();
    assert_eq!(
        (here.pressed, here.tooltip.as_deref()),
        (
            Some(false),
            Some("このセッションのブランチ（feat/1-x）の実行だけにする")
        )
    );
    view.handle(action("this-branch")).unwrap();
    let only = [("workflow", "1"), ("branch", "feat/1-x")];
    assert_eq!(view.screen_actions(), [replaced("actions", &only)]);

    view.change(|c| c.params = owned(&only));
    host.run_tasks();
    assert!(
        calls(&host, "run list")
            .iter()
            .any(|a| a.ends_with("--branch feat/1-x"))
    );
    assert_eq!(this_branch(&view.render()).unwrap().pressed, Some(true));
    view.handle(action("this-branch")).unwrap();
    assert_eq!(
        view.screen_actions().last(),
        Some(&replaced("actions", &[("workflow", "1")]))
    );
}

#[test]
fn the_sessions_branch_is_that_of_the_repository_shown_and_none_at_a_detached_head() {
    let host = FakeHost::new();
    runs(&host, json!([]));
    let folder = in_folder(&[("api", true), ("web", true)]);
    let view = panel(&host, folder, "actions", &[("repo", "web")]);
    view.handle(action("this-branch")).unwrap();
    let of_web = replaced("actions", &[("repo", "web"), ("branch", "feat/web")]);
    assert_eq!(view.screen_actions(), [of_web]);

    // In a worktree, it is the one that this is on, which the session's transcript may not have yet.
    let worktree = |branch: Option<&str>, sessions: &[&str]| Worktree {
        machine: "m1".into(),
        path: "/work/app".into(),
        branch: branch.map(Into::into),
        repo: Some("/work/app".into()),
        github: Some(github("app")),
        sessions: sessions.iter().map(|id| (*id).into()).collect(),
    };
    host.worktrees(&[
        worktree(Some("other"), &["s2"]),
        worktree(Some("feat/2-y"), &["s3", "s1"]),
    ]);
    let view = panel(&host, in_app(), "actions", &[]);
    view.handle(action("this-branch")).unwrap();
    assert_eq!(view.screen_actions(), [replaced("actions", &[("branch", "feat/2-y")])]);
    host.worktrees(&[worktree(None, &["s1"])]);
    assert!(this_branch(&view.render()).is_none());

    host.worktrees(&[]);
    let detached = Session {
        branch: Some("HEAD".into()),
        ..in_app()
    };
    let view = panel(&host, detached, "actions", &[]);
    let tree = view.render();
    assert!(this_branch(&tree).is_none());
    assert_eq!(options(select(&tree, "ブランチ").unwrap()), [("", "すべてのブランチ")]);
}

#[test]
fn opens_a_run_keeping_the_filters_so_that_its_back_button_returns_to_them() {
    let host = FakeHost::new();
    answers(&host, github_of_one);
    let filters = [("workflow", "1"), ("branch", "feat/1-x")];
    let view = panel(&host, in_app(), "actions", &filters);
    let tree = view.render();
    let with = [&[("id", "11")], filters.as_slice()].concat();
    assert_eq!(
        goes_to(rows(&tree)[0].press.as_ref().unwrap()),
        ("actions".into(), with.clone())
    );
    view.change(|c| c.params = owned(&with));
    host.run_tasks();
    assert_eq!(back(&view.render()), ("actions".into(), filters.to_vec()));
}

/// How many times gh read a list or a run `after` a while, read again by itself.
fn read_after(host: &FakeHost, seconds: u64) -> usize {
    let before = calls(host, "run").len();
    host.advance(Duration::from_secs(seconds));
    host.run_tasks();
    calls(host, "run").len() - before
}

#[test]
fn reads_again_every_15_seconds_while_a_run_is_going_and_shown_and_stops_once_none_is() {
    let note = "実行中のものがあるあいだ、15 秒ごとに読み直します。";
    for status in ["in_progress", "queued", "waiting"] {
        let host = FakeHost::new();
        runs(&host, json!([run(json!({ "status": status, "conclusion": "" }))]));
        let view = panel(&host, in_app(), "actions", &[]);
        assert!(says(&view.render(), note));
        assert_eq!((read_after(&host, 14), read_after(&host, 1)), (0, 1), "{status}");
        assert_eq!(read_after(&host, 15), 1);
        runs(&host, json!([run(json!({}))]));
        assert_eq!(read_after(&host, 15), 1);
        assert!(!says(&view.render(), note));
        assert_eq!(read_after(&host, 60), 0);
    }
    // Nor is anything read while the person does not see it; once they do again, it is at once.
    let host = FakeHost::new();
    let going = json!({ "databaseId": 12, "status": "in_progress", "conclusion": "" });
    runs(&host, json!([run(going)]));
    let seen = Session {
        github: Some(github("seen")),
        ..in_app()
    };
    let view = panel(&host, seen, "actions", &[]);
    view.change(|c| c.app.visible = false);
    assert_eq!(read_after(&host, 60), 0);
    view.change(|c| c.app.visible = true);
    assert_eq!(read_after(&host, 0), 1);
    assert_eq!((read_after(&host, 14), read_after(&host, 1)), (0, 1));
    drop(view);
    // Nor once no panel shows it.
    let host = FakeHost::new();
    runs(
        &host,
        json!([run(json!({ "status": "in_progress", "conclusion": "" }))]),
    );
    drop(panel(&host, in_app(), "actions", &[]));
    assert_eq!(read_after(&host, 60), 0);
}

#[test]
fn a_run_that_waits_for_approval_on_github_is_not_read_again() {
    let host = FakeHost::new();
    runs(&host, json!([run(json!({ "conclusion": "action_required" }))]));
    let _view = panel(&host, in_app(), "actions", &[]);
    assert_eq!(read_after(&host, 60), 0);
}

// ---- one run ----

fn step(number: u32, name: &str, conclusion: &str) -> Value {
    json!({
        "number": number, "name": name, "status": "completed", "conclusion": conclusion,
        "startedAt": "2026-11-18T11:50:00Z", "completedAt": "2026-11-18T11:50:08Z",
    })
}

fn job(id: u32, name: &str, more: Value) -> Value {
    let base = json!({
        "databaseId": id, "name": name, "status": "completed", "conclusion": "success", "steps": [],
        "startedAt": "2026-11-18T11:50:00Z", "completedAt": "2026-11-18T11:51:23Z",
        "url": format!("https://github.com/4rtofl/app/actions/runs/11/job/{id}"),
    });
    with(base, more)
}

/// gh's answers of a run and of the logs of its jobs.
fn one_run(host: &FakeHost, run: Value) {
    host.on_github(move |c| {
        if c.args[0] == "api" {
            let line = |text: &str| format!("2026-11-18T11:50:01.0000000Z {text}\n");
            return Ok(github::Output {
                stdout: line("npm test") + &line("##[error]1 failing"),
                stderr: String::new(),
            });
        }
        says_json(&run)
    });
}

#[test]
fn opens_a_failed_job_by_itself_with_the_end_of_its_log_and_leaves_the_others_closed() {
    let host = FakeHost::new();
    let steps = json!([
        step(1, "checkout", "success"),
        step(2, "npm test", "failure"),
        step(3, "deploy", "skipped")
    ]);
    let jobs = json!([
        job(1, "lint", json!({})),
        job(2, "test", json!({ "conclusion": "failure", "steps": steps })),
        job(
            3,
            "build",
            json!({ "status": "in_progress", "conclusion": "", "completedAt": "0001-01-01T00:00:00Z" })
        ),
    ]);
    one_run(&host, run(json!({ "conclusion": "failure", "jobs": jobs })));
    let view = panel(&host, in_app(), "run", &[("id", "11")]);
    let tree = view.render();
    let open: Vec<_> = folds(&tree).iter().map(|d| (d.summary.as_str(), d.open)).collect();
    assert_eq!(open, [("lint", false), ("test", true), ("build", true)]);
    let icons: Vec<_> = folds(&tree)
        .iter()
        .map(|d| d.icon.as_ref().unwrap().label.clone().unwrap())
        .collect();
    assert_eq!(icons, ["成功", "失敗", "実行中"]);
    assert!(says(&tree, "1分23秒"));
    // What the run is, as in the list; then the steps with the time each took, but for one that was skipped.
    let all = rows(&tree);
    let told = ["CI #7", "feat/1-x", "push", "失敗", "5分23秒", "<time>"];
    assert_eq!(
        (all[0].title.as_str(), meta(&tree, all[0])),
        ("テストを足す", told.to_vec())
    );
    assert!(all[0].press.is_none());
    let steps: Vec<_> = all[1..]
        .iter()
        .map(|r| (r.title.as_str(), icon(r).2.unwrap(), r.trailing.len()))
        .collect();
    assert_eq!(
        steps,
        [
            ("checkout", "成功", 1),
            ("npm test", "失敗", 1),
            ("deploy", "スキップ", 0)
        ]
    );
    assert!(says(&tree, "失敗したステップのログ（末尾 2 行）"), "{:?}", texts(&tree));
    // A long name shows whole.
    assert!(all[1..].iter().all(|r| r.wrap));
    // The log shows from its end.
    let log = nodes(&tree).into_iter().find_map(|n| match &n.part {
        Part::Scroll(s) => Some((s.follow_end, &tree.nodes[s.child as usize].part)),
        _ => None,
    });
    let Some((true, Part::Code(code))) = log else {
        panic!("no log at its end: {log:?}");
    };
    assert!(code.text.contains("1 failing"));
    assert!(to_json(&tree).to_string().contains("GitHub でログ全体を見る"));
}

#[test]
fn a_run_without_jobs_says_why() {
    // Each of a run of its own: what was read of one stays for the next host.
    for (id, (state, why)) in (21..).zip([
        (
            json!({ "conclusion": "startup_failure" }),
            "実行を始められませんでした。理由は GitHub で見られます。",
        ),
        (
            json!({ "conclusion": "action_required" }),
            "GitHub で承認されると、ジョブが始まります。",
        ),
        (
            json!({ "conclusion": "cancelled" }),
            "ジョブが始まる前に取り消されました。",
        ),
        (
            json!({ "status": "queued", "conclusion": "" }),
            "ジョブはまだありません。",
        ),
        (json!({}), "ジョブはありません。"),
    ]) {
        let id = id.to_string();
        let host = FakeHost::new();
        one_run(&host, with(run(json!({ "jobs": [] })), state));
        let view = panel(&host, in_app(), "run", &[("id", &id)]);
        let tree = view.render();
        assert!(says(&tree, why), "{why}: {:?}", texts(&tree));
    }
}

#[test]
fn a_run_is_read_again_every_15_seconds_while_it_is_going() {
    let note = "実行が終わるまで、15 秒ごとに読み直します。";
    let host = FakeHost::new();
    let going = json!({ "status": "in_progress", "conclusion": "" });
    one_run(&host, run(with(going, json!({ "jobs": [] }))));
    let view = panel(&host, in_app(), "run", &[("id", "11")]);
    assert!(says(&view.render(), note));
    assert_eq!((read_after(&host, 14), read_after(&host, 1)), (0, 1));
    one_run(&host, run(json!({ "jobs": [] })));
    assert_eq!(read_after(&host, 15), 1);
    assert!(!says(&view.render(), note));
    assert_eq!(read_after(&host, 60), 0);
}

#[test]
fn an_earlier_attempt_chosen_is_read_and_stays_in_the_params() {
    let host = FakeHost::new();
    answers(&host, |args| {
        let (attempt, name) = if args.contains("--attempt 1") {
            (1, "first")
        } else {
            (3, "third")
        };
        run(json!({ "attempt": attempt, "jobs": [job(attempt, name, json!({}))] }))
    });
    for (id, params) in [
        ("run", [("id", "11"), ("branch", "main")]),
        ("actions", [("id", "11"), ("branch", "main")]),
    ] {
        let view = panel(&host, in_app(), id, &params);
        let tree = view.render();
        let chosen = select(&tree, "実行した回").unwrap();
        assert_eq!(
            (chosen.value.as_str(), options(chosen)),
            ("3", vec![("3", "3 回目（最新）"), ("2", "2 回目"), ("1", "1 回目")])
        );
        assert_eq!(folds(&tree)[0].summary, "third");
        let first = [("id", "11"), ("attempt", "1"), ("branch", "main")];
        assert_eq!(picks(&view, "attempt", "1"), replaced(id, &first));

        view.change(|c| c.params = owned(&first));
        host.run_tasks();
        let tree = view.render();
        assert_eq!(folds(&tree)[0].summary, "first");
        assert_eq!(select(&tree, "実行した回").unwrap().value, "1");
        // The latest one is that of a link without it.
        assert_eq!(picks(&view, "attempt", "3"), replaced(id, &params));
    }
}

#[test]
fn a_run_that_was_run_once_has_no_attempts_to_choose() {
    let host = FakeHost::new();
    one_run(&host, run(json!({ "jobs": [] })));
    let view = panel(&host, in_app(), "run", &[("id", "11")]);
    assert!(select(&view.render(), "実行した回").is_none());
}

/// How large a tree may be (WIT 2.2).
fn fits(tree: &WitTree) {
    let (nodes, bytes) = (tree.nodes.len(), to_json(tree).to_string().len());
    assert!(
        nodes <= 10_000 && bytes <= 4 * 1024 * 1024,
        "{nodes} nodes, {bytes} bytes"
    );
}

#[test]
fn a_job_that_was_opened_keeps_its_steps_when_the_run_grows_past_what_a_tree_has_room_for() {
    let host = FakeHost::new();
    let steps = |many: u32| -> Vec<Value> { (1..=many).map(|n| step(n, &format!("step {n}"), "success")).collect() };
    let grown = |many: u32| {
        let last = job(200, "last", json!({ "steps": steps(2) }));
        let jobs = (1..200).map(|n| job(n, &format!("job {n}"), json!({ "steps": steps(many) })));
        let jobs: Vec<Value> = jobs.chain([last]).collect();
        run(json!({ "databaseId": 31, "status": "in_progress", "conclusion": "", "jobs": jobs }))
    };
    one_run(&host, grown(1));
    let view = panel(&host, in_app(), "run", &[("id", "31")]);
    let last = |tree: &WitTree| {
        let last = nodes(tree).into_iter().find_map(|n| match &n.part {
            Part::Disclosure(d) if d.summary == "last" => Some((n.key.clone(), d.clone())),
            _ => None,
        });
        last.unwrap()
    };
    let has_steps = |tree: &WitTree| {
        let inside = last(tree).1.children;
        matches!(&tree.nodes[inside[0] as usize].part, Part::Rows(rows) if rows.len() == 2)
    };
    let tree = view.render();
    assert!(has_steps(&tree));
    let (key, fold) = last(&tree);
    // Every job has room now, and what is opened is told all the same.
    view.handle(UiEvent {
        action: fold.on_toggle.unwrap(),
        key,
        value: EventValue::Flag(true),
    })
    .unwrap();
    one_run(&host, grown(60));
    assert_eq!(read_after(&host, 15), 1);
    let tree = view.render();
    fits(&tree);
    assert!(says(&tree, "読み込み中…"), "not all of them have room");
    assert!(has_steps(&tree));
}

#[test]
fn a_run_of_more_steps_than_a_tree_has_room_for_shows_those_of_the_jobs_that_are_opened() {
    let host = FakeHost::new();
    let steps: Vec<Value> = (1..=60).map(|n| step(n, &format!("step {n}"), "success")).collect();
    let job = |n: u32| {
        let conclusion = if n == 256 { "failure" } else { "success" };
        job(
            n,
            &format!("job {n}"),
            json!({ "steps": steps, "conclusion": conclusion }),
        )
    };
    let jobs: Vec<Value> = (1..=256).map(job).collect();
    one_run(&host, run(json!({ "conclusion": "failure", "jobs": jobs })));
    let view = panel(&host, in_app(), "run", &[("id", "11")]);
    let steps_of = |tree: &WitTree, name: &str| {
        let fold = folds(tree).into_iter().find(|d| d.summary == name).unwrap().clone();
        let inside = fold.children.iter().map(|c| &tree.nodes[*c as usize].part);
        let rows = inside.filter_map(|p| match p {
            Part::Rows(rows) => Some(rows.len()),
            _ => None,
        });
        (fold.open, rows.sum::<usize>())
    };
    let tree = view.render();
    fits(&tree);
    assert_eq!(folds(&tree).len(), 256);
    // The one that failed has them, though it is the last.
    assert_eq!(steps_of(&tree, "job 256"), (true, 60));
    assert_eq!(steps_of(&tree, "job 255"), (false, 0));
    view.handle(UiEvent {
        action: "fold".into(),
        key: Some("255".into()),
        value: EventValue::Flag(true),
    })
    .unwrap();
    let tree = view.render();
    fits(&tree);
    assert_eq!(steps_of(&tree, "job 255").1, 60);
    assert_eq!(steps_of(&tree, "job 256").1, 60);
}

// ---- Projects ----

fn project(number: u32, title: &str, closed: bool) -> Value {
    json!({
        "number": number, "title": title, "closed": closed, "shortDescription": "これからやること",
        "url": format!("https://github.com/orgs/4rtofl/projects/{number}"),
        "updatedAt": "2026-11-18T11:50:00Z", "items": { "totalCount": 12 },
    })
}

/// gh's answer of the projects: the open and the closed ones linked, and the open ones of the owner.
fn projects(open: Value, closed: Value, owner: Value) -> Value {
    let of = |nodes: Value| json!({ "totalCount": nodes.as_array().unwrap().len(), "nodes": nodes });
    json!({ "data": { "repository": {
        "open": of(open), "closed": of(closed),
        "owner": { "login": "4rtofl", "open": of(owner), "closed": of(json!([])) },
    } } })
}

#[test]
fn lists_the_repositorys_projects_and_its_owners_others_the_closed_ones_last() {
    let host = FakeHost::new();
    answers(&host, |_| {
        projects(
            json!([project(3, "ロードマップ", false)]),
            json!([project(2, "前の計画", true)]),
            json!([project(3, "ロードマップ", false), project(9, "全体", false)]),
        )
    });
    let view = panel(&host, in_app(), "projects", &[]);
    let tree = view.render();
    assert_eq!(sections(&tree), ["このリポジトリの Project", "4rtofl のほかの Project"]);
    let told: Vec<_> = rows(&tree)
        .iter()
        .map(|r| {
            (
                r.title.clone(),
                icon(r).1,
                r.subtitle.clone().unwrap(),
                meta(&tree, r).join(" "),
            )
        })
        .collect();
    let row = |title: &str, tone: Tone, about: &str| {
        (title.to_owned(), tone, "これからやること".to_owned(), about.to_owned())
    };
    assert_eq!(
        told,
        [
            row("ロードマップ", Tone::Success, "#3 12 件 更新 <time>"),
            row("前の計画", Tone::Neutral, "#2 12 件 閉じている 更新 <time>"),
            // Those of the repository are not listed twice.
            row("全体", Tone::Success, "#9 12 件 更新 <time>"),
        ]
    );
}

#[test]
fn says_that_there_are_no_projects_and_that_there_are_more_than_were_read() {
    let host = FakeHost::new();
    answers(&host, |_| projects(json!([]), json!([]), json!([])));
    let tree = panel(&host, in_app(), "projects", &[]).render();
    assert!(says(&tree, "このリポジトリにつながった Project はありません。"));
    assert!(says(&tree, "ほかの Project はありません。"));

    let host = FakeHost::new();
    answers(&host, |_| {
        let mut read = projects(json!([project(3, "ロードマップ", false)]), json!([]), json!([]));
        read["data"]["repository"]["open"]["totalCount"] = 51.into();
        read
    });
    let tree = panel(&host, in_app(), "projects", &[]).render();
    let more = "開いているものと閉じたものを、それぞれ新しく更新したものから 50 件まで表示しています。すべては GitHub で見られます。";
    assert_eq!(texts(&tree).iter().filter(|t| **t == more).count(), 1);
}

/// gh's login lacks a scope: the panel says which, and copies the command that adds it.
fn lacks(id: &str, params: Params, what: &str, scope: &'static str) {
    let host = FakeHost::new();
    host.machine("m1", "mac");
    host.on_github(move |c| {
        if c.args.join(" ").contains("viewer") {
            return says_json(&owner());
        }
        Err(ExecError::exited(
            1,
            "",
            format!("your token needs the '{scope}' scope [{scope}]"),
        ))
    });
    let tree = panel(&host, in_app(), id, params).render();
    let why = format!(
        "{what}を読むには、mac の gh のログインに {scope} の権限が要ります。mac で次のコマンドを実行し、ブラウザーで許可してから読み直してください。"
    );
    let callouts: Vec<_> = nodes(&tree)
        .into_iter()
        .filter_map(|n| match &n.part {
            Part::Callout(c) => Some((c.tone, c.body.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(callouts, [(Tone::Warning, Some(why))], "{id}");
    let command = format!("gh auth refresh -h github.com -s {scope}");
    assert_eq!(code_blocks(&tree), [format!("```sh\n{command}\n```")]);
    // And nothing that looks as if it had been read.
    assert!(rows(&tree).is_empty());
    for not in [
        "このリポジトリの Project",
        "このリポジトリのパッケージはありません。",
        "この Project には項目がありません。",
    ] {
        assert!(!to_json(&tree).to_string().contains(not), "{id}: {not}");
    }
}

#[test]
fn says_which_scope_ghs_login_lacks_and_copies_the_command_that_adds_it() {
    lacks("projects", &[], "Projects", "read:project");
    lacks("project", ONES[1].2, "Projects", "read:project");
    lacks("packages", &[], "Packages", "read:packages");
    lacks("package", ONES[2].2, "Packages", "read:packages");
}

// ---- a board ----

/// An item of the project, with the options chosen in its fields.
fn item(number: u32, title: &str, values: Params) -> Value {
    let value = |(field, option): &(&str, &str)| {
        json!({
            "__typename": "ProjectV2ItemFieldSingleSelectValue", "optionId": option, "field": { "id": field },
        })
    };
    json!({
        "id": format!("i{number}"),
        "content": {
            "__typename": "Issue", "number": number, "title": title, "state": "OPEN",
            "url": format!("https://github.com/4rtofl/app/issues/{number}"),
            "repository": { "nameWithOwner": "4rtofl/app" }, "assignees": { "nodes": [] },
        },
        "fieldValues": { "nodes": values.iter().map(value).collect::<Vec<_>>() },
    })
}

/// gh's answer of the project 3, whose board view makes its columns of Status.
fn board(items: Value, more: bool) -> Value {
    let select = |id: &str, name: &str, options: Value| json!({ "__typename": "ProjectV2SingleSelectField", "id": id, "name": name, "options": options });
    let colors = ["GRAY", "BLUE", "GREEN", "YELLOW", "ORANGE", "RED", "PINK", "PURPLE"];
    let colors: Vec<Value> = colors
        .iter()
        .map(|c| json!({ "id": c, "name": c, "color": c }))
        .collect();
    let iteration = json!({
        "__typename": "ProjectV2IterationField", "id": "sprint", "name": "Sprint",
        "configuration": {
            "iterations": [{ "id": "s3", "title": "Sprint 3", "startDate": "2026-11-16" }],
            "completedIterations": [
                { "id": "s2", "title": "Sprint 2", "startDate": "2026-11-02" },
                { "id": "s1", "title": "Sprint 1", "startDate": "2026-10-19" },
            ],
        },
    });
    json!({ "data": { "repository": { "nameWithOwner": "4rtofl/app", "owner": { "projectV2": {
        "number": 3, "title": "ロードマップ", "url": "https://github.com/orgs/4rtofl/projects/3", "closed": false,
        "shortDescription": "これからやること",
        "fields": { "nodes": [
            select("priority", "Priority", json!([{ "id": "high", "name": "High", "color": "RED" }])),
            select("status", "Status", json!([
                { "id": "todo", "name": "Todo", "color": "GRAY" },
                { "id": "done", "name": "Done", "color": "GREEN" },
            ])),
            select("color", "Color", colors.into()),
            iteration,
        ] },
        "views": { "nodes": [
            { "layout": "BOARD_LAYOUT", "verticalGroupByFields": { "nodes": [{ "id": "status" }] } },
        ] },
        "items": { "pageInfo": { "hasNextPage": more, "endCursor": "next" }, "nodes": items },
    } } } } })
}

fn columns(tree: &WitTree) -> Vec<BoardColumn> {
    let all = nodes(tree).into_iter();
    all.filter_map(|n| match &n.part {
        Part::Board(b) => Some(b.columns.clone()),
        _ => None,
    })
    .flatten()
    .collect()
}

/// The columns by their titles, with the titles of their cards.
fn cards(tree: &WitTree) -> Vec<(String, Vec<String>)> {
    let title = |card: &u32| match &tree.nodes[*card as usize].part {
        Part::Row(r) => r.title.clone(),
        other => panic!("not a card: {other:?}"),
    };
    let all = columns(tree).into_iter();
    all.map(|c| (c.title.clone(), c.cards.iter().map(title).collect()))
        .collect()
}

fn a_board(items: Value, params: Params) -> (FakeHost, Panel) {
    let host = FakeHost::new();
    answers(&host, move |_| board(items.clone(), false));
    let view = panel(&host, in_app(), "project", params);
    (host, view)
}

fn column(title: &str, cards: &[&str]) -> (String, Vec<String>) {
    (title.into(), cards.iter().map(|c| (*c).into()).collect())
}

#[test]
fn makes_columns_of_the_board_views_field_with_the_items_of_none_of_its_options_in_a_column_of_their_own() {
    let items = json!([
        item(1, "設計", &[("status", "todo")]),
        item(2, "実装", &[("status", "done")]),
        item(3, "調査", &[("priority", "high")]),
    ]);
    let (_host, view) = a_board(items, &[("number", "3")]);
    let tree = view.render();
    assert_eq!(
        cards(&tree),
        [
            column("Todo", &["設計"]),
            column("Done", &["実装"]),
            column("Status なし", &["調査"])
        ]
    );
    let icons: Vec<_> = columns(&tree)
        .iter()
        .map(|c| c.icon.as_ref().map(|i| (i.name.clone(), i.tone)).unwrap())
        .collect();
    assert_eq!(
        icons,
        [
            ("dot".into(), Tone::Neutral),
            ("dot".into(), Tone::Success),
            ("circle-dashed".into(), Tone::Neutral)
        ]
    );
    assert!(says(&tree, "これからやること") && says(&tree, "3 件"));
}

#[test]
fn makes_columns_of_the_field_chosen_without_a_column_of_items_lacking_it_when_every_item_has_it() {
    let items = json!([
        item(1, "設計", &[("status", "todo"), ("priority", "high")]),
        item(2, "実装", &[("priority", "high")]),
    ]);
    let (_host, view) = a_board(items, &[("number", "3"), ("field", "priority")]);
    let tree = view.render();
    assert_eq!(cards(&tree), [column("High", &["設計", "実装"])]);
    assert!(says(&tree, "列"));
    let field = select(&tree, "列").unwrap();
    let names = [
        ("priority", "Priority"),
        ("status", "Status"),
        ("color", "Color"),
        ("sprint", "Sprint"),
    ];
    assert_eq!((field.value.as_str(), options(field)), ("priority", names.to_vec()));
    let chosen = [("number", "3"), ("field", "status")];
    assert_eq!(picks(&view, "field", "status"), replaced("project", &chosen));
}

#[test]
fn a_column_has_the_nearest_tone_to_the_color_of_its_option() {
    let (_host, view) = a_board(
        json!([item(1, "設計", &[("color", "RED")])]),
        &[("number", "3"), ("field", "color")],
    );
    let tones: Vec<_> = columns(&view.render())
        .iter()
        .map(|c| c.icon.as_ref().unwrap().tone)
        .collect();
    let expected = [
        Tone::Neutral,
        Tone::Accent,
        Tone::Success,
        Tone::Warning,
        Tone::Warning,
        Tone::Danger,
        Tone::Merged,
        Tone::Merged,
    ];
    assert_eq!(tones, expected);
}

#[test]
fn an_iteration_that_ended_has_a_column_only_when_it_has_items() {
    let mut old = item(1, "設計", &[]);
    old["fieldValues"]["nodes"] = json!([{
        "__typename": "ProjectV2ItemFieldIterationValue", "iterationId": "s2", "field": { "id": "sprint" },
    }]);
    let (_host, view) = a_board(json!([old]), &[("number", "3"), ("field", "sprint")]);
    let tree = view.render();
    assert_eq!(cards(&tree), [column("Sprint 2", &["設計"]), column("Sprint 3", &[])]);
    assert_eq!(columns(&tree)[0].hint.as_deref(), Some("Sprint 2（2026-11-02 から）"));
}

#[test]
fn a_card_says_what_it_is_its_number_and_who_has_it_and_opens_on_github() {
    let content = |id: &str, content: Value| json!({ "id": id, "content": content, "fieldValues": { "nodes": [] } });
    let issue = |id: &str, reason: &str| {
        let closed =
            json!({ "__typename": "Issue", "title": id, "number": 1, "state": "CLOSED", "stateReason": reason });
        content(id, closed)
    };
    let pull = |id: &str, state: &str, draft: bool| {
        content(
            id,
            json!({
                "__typename": "PullRequest", "title": id, "number": 5, "state": state, "isDraft": draft,
                "url": "https://github.com/4rtofl/web/pull/5", "repository": { "nameWithOwner": "4rtofl/web" },
                "assignees": { "nodes": [{ "login": "ama" }, { "login": "kai" }] },
            }),
        )
    };
    let items = json!([
        item(1, "open", &[]),
        issue("done", "COMPLETED"),
        issue("not planned", "NOT_PLANNED"),
        issue("twice", "DUPLICATE"),
        pull("pull", "OPEN", false),
        pull("draft pull", "OPEN", true),
        pull("closed pull", "CLOSED", false),
        pull("merged pull", "MERGED", false),
        content("draft", json!({ "__typename": "DraftIssue", "title": "" })),
        content("hidden", json!(null)),
    ]);
    let (_host, view) = a_board(items, &[("number", "3")]);
    let tree = view.render();
    let told: Vec<_> = rows(&tree)
        .iter()
        .map(|r| (r.title.as_str(), icon(r).0, icon(r).1, icon(r).2.unwrap()))
        .collect();
    assert_eq!(
        told,
        [
            ("open", "circle-dot", Tone::Success, "Issue"),
            ("done", "circle-check", Tone::Merged, "閉じた Issue"),
            ("not planned", "circle-slash", Tone::Neutral, "対応しない Issue"),
            ("twice", "circle-slash", Tone::Neutral, "重複として閉じた Issue"),
            ("pull", "git-pull-request", Tone::Success, "Pull request"),
            (
                "draft pull",
                "git-pull-request-draft",
                Tone::Neutral,
                "下書きの Pull request"
            ),
            (
                "closed pull",
                "git-pull-request-closed",
                Tone::Danger,
                "閉じた Pull request"
            ),
            ("merged pull", "git-merge", Tone::Merged, "マージ済みの Pull request"),
            ("（無題）", "file-text", Tone::Neutral, "下書き"),
            ("（読めない項目）", "lock", Tone::Neutral, "読めない項目"),
        ]
    );
    let all = rows(&tree);
    // The repository is named when it is another one.
    assert_eq!(meta(&tree, all[0]), ["#1"]);
    assert_eq!(meta(&tree, all[4]), ["4rtofl/web#5", "ama、kai"]);
    assert_eq!(
        goes_to(all[4].press.as_ref().unwrap()).0,
        "https://github.com/4rtofl/web/pull/5"
    );
    assert!(all[9].press.is_none());
}

#[test]
fn a_board_of_500_items_fits_in_a_tree_and_one_of_more_says_so() {
    let host = FakeHost::new();
    answers(&host, |args| {
        let page = calls_page(args);
        let items: Vec<Value> = (0..100)
            .map(|n| {
                let number = page * 100 + n + 1;
                let title = format!("{number} {}", "長い題の項目".repeat(20));
                let mut item = item(number, &title, &[("status", if n % 2 == 0 { "todo" } else { "done" })]);
                item["content"]["assignees"]["nodes"] = json!([{ "login": "ama" }, { "login": "kai" }]);
                item
            })
            .collect();
        let mut answer = board(items.into(), true);
        let cursor = format!("p{}", page + 1);
        answer["data"]["repository"]["owner"]["projectV2"]["items"]["pageInfo"]["endCursor"] = cursor.into();
        answer
    });
    let view = panel(&host, in_app(), "project", &[("number", "3")]);
    let tree = view.render();
    fits(&tree);
    let shown: Vec<usize> = columns(&tree).iter().map(|c| c.cards.len()).collect();
    assert_eq!(shown, [250, 250]);
    let more = "項目が多いので、先頭から 500 件だけ並べています。すべては GitHub で見られます。";
    assert!(says(&tree, more));
}

/// The page of the items asked for: 0 without a cursor.
fn calls_page(args: &str) -> u32 {
    let cursor = args.rsplit_once("cursor=p").map(|(_, page)| page);
    cursor.map_or(0, |page| page.trim().parse().unwrap())
}

#[test]
fn a_project_without_items_says_so() {
    let (_host, view) = a_board(json!([]), &[("number", "3")]);
    let tree = view.render();
    assert!(says(&tree, "この Project には項目がありません。") && columns(&tree).is_empty());
}

// ---- Packages ----

fn owner() -> Value {
    json!({ "data": {
        "repository": { "nameWithOwner": "4rtofl/app", "owner": { "__typename": "Organization", "login": "4rtofl" } },
        "viewer": { "login": "ama" },
    } })
}

fn package(kind: &str, name: &str) -> Value {
    json!({
        "package_type": kind, "name": name, "visibility": "private", "version_count": 4,
        "html_url": format!("https://github.com/4rtofl/app/pkgs/{kind}/{name}"),
        "repository": { "full_name": "4rtofl/app" },
    })
}

fn version(id: u32, name: &str) -> Value {
    json!({ "id": id, "name": name, "created_at": "2026-11-18T11:50:00Z" })
}

/// gh's answers of the packages: those of each kind; a kind of none could not be read.
fn packages(host: &FakeHost, of: impl Fn(&str) -> Option<Value> + 'static) {
    host.on_github(move |c| {
        let args = c.args.join(" ");
        if args.contains("viewer") {
            return says_json(&owner());
        }
        if args.contains("/versions") {
            return says_json(&json!([version(1, "1.2.0")]));
        }
        let kind = args.split_once("package_type=").unwrap().1.split('&').next().unwrap();
        of(kind).map_or_else(
            || Err(ExecError::exited(1, "", "HTTP 500: Server Error")),
            |list| says_json(&list),
        )
    });
}

#[test]
fn lists_the_packages_read_says_which_kinds_could_not_be_and_opens_a_package_by_its_kind_and_name() {
    let host = FakeHost::new();
    packages(&host, |kind| match kind {
        "npm" => Some(json!([package("npm", "app")])),
        "docker" => Some(json!([with(
            package("docker", "image"),
            json!({ "visibility": "public" })
        )])),
        "container" => None,
        _ => Some(json!([])),
    });
    let view = panel(&host, in_app(), "packages", &[]);
    let tree = view.render();
    let told: Vec<_> = rows(&tree)
        .iter()
        .map(|r| (r.title.as_str(), icon(r).0, meta(&tree, r).join(" ")))
        .collect();
    assert_eq!(
        told,
        [
            ("app", "box", "npm 非公開 4 版 更新 <time>".into()),
            ("image", "container", "Docker 公開 4 版 更新 <time>".into()),
        ]
    );
    assert!(says(&tree, "コンテナー のパッケージは読めませんでした。"));
    assert_eq!(
        goes_to(rows(&tree)[0].press.as_ref().unwrap()),
        ("packages".into(), vec![("type", "npm"), ("name", "app")])
    );
}

#[test]
fn says_there_are_no_packages_only_when_every_kind_could_be_read() {
    let none = "このリポジトリのパッケージはありません。";
    let host = FakeHost::new();
    packages(&host, |_| None);
    let view = panel(&host, in_app(), "packages", &[]);
    let tree = view.render();
    let all = "npm、コンテナー、Maven、RubyGems、NuGet、Docker のパッケージは読めませんでした。";
    assert!(says(&tree, all) && !says(&tree, none), "{:?}", texts(&tree));
    packages(&host, |_| Some(json!([])));
    view.handle(action("reload")).unwrap();
    host.run_tasks();
    assert!(says(&view.render(), none));
}

#[test]
fn says_how_many_packages_have_no_time() {
    let host = FakeHost::new();
    packages(&host, |kind| {
        let all: Vec<Value> = (0..32).map(|n| package("npm", &format!("app{n}"))).collect();
        Some(if kind == "npm" { all.into() } else { json!([]) })
    });
    let tree = panel(&host, in_app(), "packages", &[]).render();
    let some = "更新の時刻を読めたのは 30 件です。ほかの 2 件は時刻を出さず、後ろに並べています。";
    assert!(says(&tree, some), "{:?}", texts(&tree));
}

/// The panel of the package `kind`/app with `versions`.
fn a_package(kind: &'static str, versions: Value) -> WitTree {
    let host = FakeHost::new();
    answers(&host, move |args| {
        if args.contains("viewer") {
            owner()
        } else if args.contains("/versions") {
            versions.clone()
        } else {
            package(kind, "app")
        }
    });
    panel(&host, in_app(), "package", &[("type", kind), ("name", "app")]).render()
}

/// The blocks of code, which have a button of the app's that copies what is in them.
fn code_blocks(tree: &WitTree) -> Vec<&str> {
    let all = nodes(tree).into_iter();
    all.filter_map(|n| match &n.part {
        Part::Markdown(m) => Some(m.text.as_str()),
        _ => None,
    })
    .collect()
}

fn sections(tree: &WitTree) -> Vec<String> {
    let all = nodes(tree).into_iter();
    all.filter_map(|n| match &n.part {
        Part::Section(s) => Some(s.title.clone()),
        _ => None,
    })
    .collect()
}

#[test]
fn shows_a_containers_versions_by_their_tags_an_image_without_tags_as_such_and_its_digest_cut_short() {
    let image = |id: u32, name: &str, tags: Value| {
        with(
            version(id, name),
            json!({ "metadata": { "container": { "tags": tags } } }),
        )
    };
    let tree = a_package(
        "container",
        json!([
            image(1, "sha256:0123456789abcdef0123456789abcdef", json!(["latest", "v1"])),
            image(2, "sha256:fedcba9876543210fedcba9876543210", json!([])),
        ]),
    );
    assert_eq!(sections(&tree), ["新しい版を入れる", "版（タグ）"]);
    let told: Vec<_> = rows(&tree)
        .iter()
        .map(|r| (r.title.as_str(), r.subtitle.as_deref().unwrap(), r.trailing.len()))
        .collect();
    assert_eq!(
        told,
        [
            ("latest、v1", "sha256:0123456789ab…", 1),
            ("タグなし", "sha256:fedcba987654…", 1)
        ]
    );
    assert_eq!(
        code_blocks(&tree),
        ["```sh\ndocker pull ghcr.io/4rtofl/app:latest\n```"]
    );
}

#[test]
fn a_command_with_backticks_stays_in_its_block() {
    for (version_of, fence) in [("1`2``3", "```"), ("1```2", "````"), ("`````", "``````")] {
        let tree = a_package("npm", json!([version(1, version_of)]));
        let command = format!("npm install @4rtofl/app@{version_of} --registry=https://npm.pkg.github.com");
        assert_eq!(code_blocks(&tree), [format!("{fence}sh\n{command}\n{fence}")]);
    }
}

#[test]
fn shows_the_command_that_installs_the_newest_npm_version_with_what_github_packages_needs_for_it() {
    let tree = a_package("npm", json!([version(1, "1.2.0")]));
    assert_eq!(
        code_blocks(&tree),
        ["```sh\nnpm install @4rtofl/app@1.2.0 --registry=https://npm.pkg.github.com\n```"]
    );
    let token = "GitHub Packages から入れるには、read:packages の権限のあるトークンを ~/.npmrc に書いておきます。";
    assert!(says(&tree, token));
    assert_eq!(sections(&tree), ["新しい版を入れる", "版"]);
    for about in ["npm", "非公開", "4 版"] {
        assert!(says(&tree, about));
    }
}

#[test]
fn a_package_whose_command_its_name_does_not_tell_shows_its_versions_alone() {
    let tree = a_package("maven", json!([]));
    assert_eq!(sections(&tree), ["版"]);
    assert!(says(&tree, "版はありません。") && code_blocks(&tree).is_empty());
}

#[test]
fn versions_cut_at_100_say_so() {
    let versions: Vec<Value> = (1..=100).map(|n| version(n, &format!("1.0.{n}"))).collect();
    let tree = a_package("npm", versions.into());
    assert!(says(
        &tree,
        "新しいものから 100 版を表示しています。すべては GitHub で見られます。"
    ));
}
