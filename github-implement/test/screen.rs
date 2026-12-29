// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The screens of the daemon part: the tabs of a worktree, and the view of one issue or pull request, on a GitHub that
//! answers each of the reads they are drawn from (4rtofl/Gasho.Plugins#493).

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use gasho_plugin::ExecError;
use gasho_plugin::daemon::DaemonPlugin;
use gasho_plugin::daemon::github::{Attachment, Output};
use gasho_plugin::testing::{FakeHost, FakeView, GithubCall};
use gasho_plugin::tree::{self, Part, Press, Target, TimeFormat, Tone, WitTree};
use gasho_plugin::view::{AppInfo, GithubRepo, ScreenAction, ViewContext, Worktree};
use gasho_plugin_github_implement::GitHubImplement;
use serde_json::{Value, json};

type ItemView = <GitHubImplement as DaemonPlugin>::View;

/// 2026-11-19T00:00:00Z
const START: u64 = 1_795_046_400_000;
const REPO: &str = "4rtofl/app";
const OTHER: &str = "4rtofl/other";

// ---- GitHub ----

/// What GitHub answers to each read, by the operation it is of.
#[derive(Clone, Default)]
struct GitHub(Rc<RefCell<BTreeMap<&'static str, Result<Value, String>>>>);

/// The operation whose read `args` is.
fn op_of(args: &[String]) -> &'static str {
    if args[0] != "api" {
        return "item";
    }
    let query = args.iter().find(|a| a.starts_with("query=")).expect("a query");
    // What each asks for, and no other before it.
    let marks = [
        ("timelineItems(", "events"),
        ("subIssues(", "sub-issues"),
        ("projectsV2(", "projects"),
        ("baseRef: ref(", "stack"),
        ("viewerDidAuthor", "comments"),
        ("losingIssuesReferences", "links"),
        ("closedByPullRequestsReferences", "links"),
        ("__typename ... on Issue { number title state", "items"),
        ("headRefName: $branch", "items"),
    ];
    let mark = marks.iter().find(|(mark, _)| query.contains(mark));
    mark.unwrap_or_else(|| panic!("what is asked by {query}?")).1
}

impl GitHub {
    fn answers(&self, op: &'static str, data: Value) -> &Self {
        self.0.borrow_mut().insert(op, Ok(data));
        self
    }

    fn fails(&self, op: &'static str, why: &str) -> &Self {
        self.0.borrow_mut().insert(op, Err(why.into()));
        self
    }

    /// What gh's `item` is: the text of `gh issue view` or `gh pr view`.
    fn item(&self, item: Value) -> &Self {
        self.answers("item", item)
    }

    /// Of the issue or pull request itself, in the answer to `op`.
    fn of_item(&self, op: &'static str, of: Value) -> &Self {
        let name = if op == "sub-issues" {
            "issue"
        } else {
            "issueOrPullRequest"
        };
        self.answers(op, json!({ "data": { "repository": { name: of } } }))
    }

    fn answer(&self, call: &GithubCall) -> Result<Output, ExecError> {
        let op = op_of(&call.args);
        let nothing = json!({ "nodes": [] });
        let answer = self.0.borrow().get(op).cloned().unwrap_or_else(|| {
            Ok(match op {
                "stack" => json!({ "data": { "repository": {
                    "defaultBranchRef": { "name": "main" },
                    "pullRequest": { "isCrossRepository": false, "createdAt": "2026-11-18T10:00:00Z" },
                    "baseRef": { "name": "main", "target": { "oid": "m" }, "compare": { "behindBy": 0 } },
                    "children": nothing, "parent": nothing,
                } } }),
                "items" => json!({ "data": { "repository": { "pulls": nothing } } }),
                _ => json!({ "data": { "repository": {
                    "issue": { "parent": null, "subIssues": nothing },
                    "issueOrPullRequest": {
                        "id": "I_1", "comments": { "pageInfo": {}, "nodes": [] }, "timelineItems": nothing,
                        "projectItems": nothing,
                    },
                } } }),
            })
        });
        match answer {
            Ok(v) => Ok(Output {
                stdout: v.to_string(),
                stderr: String::new(),
            }),
            Err(why) => Err(ExecError::exited(1, "", why)),
        }
    }
}

fn merged(mut base: Value, over: Value) -> Value {
    for (name, value) in over.as_object().unwrap() {
        base[name] = value.clone();
    }
    base
}

/// An open issue as gh gives it, with nothing on it.
fn issue(over: Value) -> Value {
    let base = json!({
        "number": 12, "title": "テストを足す", "url": "https://github.com/4rtofl/app/issues/12", "state": "OPEN",
        "author": { "login": "4rna-y" }, "createdAt": "2026-11-18T10:00:00Z", "updatedAt": "2026-11-18T11:00:00Z",
        "labels": [], "assignees": [], "body": "", "comments": [],
    });
    merged(base, over)
}

/// An open pull request.
fn pull(over: Value) -> Value {
    let base = json!({
        "url": "https://github.com/4rtofl/app/pull/12", "headRefName": "feat/12-test", "baseRefName": "main",
        "isDraft": false, "reviews": [], "reviewRequests": [], "commits": [], "statusCheckRollup": [],
        "additions": 1, "deletions": 0, "changedFiles": 1,
    });
    merged(issue(base), over)
}

fn comment(n: u32, author: &str, body: &str) -> Value {
    json!({
        "author": { "login": author }, "createdAt": format!("2026-11-18T1{n}:00:00Z"), "body": body,
        "url": format!("https://github.com/4rtofl/app/issues/12#issuecomment-{n}"), "isMinimized": false,
    })
}

/// What the conversation's read has of a comment besides its text.
fn comment_meta(n: u32, kind: &str, reactions: Value) -> Value {
    json!({
        "id": format!("IC_{n}"), "url": format!("https://github.com/4rtofl/app/issues/12#issuecomment-{n}"),
        "author": { "login": "x", "__typename": kind }, "reactionGroups": reactions,
    })
}

fn review(id: &str, author: &str, state: &str, hour: u32, body: &str) -> Value {
    json!({ "id": id, "author": { "login": author }, "submittedAt": format!("2026-11-18T{hour}:30:00Z"), "state": state, "body": body })
}

/// A comment on a line, of the review `of`.
fn on_line(n: u32, author: &str, body: &str, of: &str) -> Value {
    json!({
        "url": format!("https://github.com/4rtofl/app/pull/12#discussion_r{n}"), "body": body, "isMinimized": false,
        "createdAt": format!("2026-11-18T1{n}:00:00Z"), "author": { "login": author },
        "pullRequestReview": { "id": of, "state": "COMMENTED" },
    })
}

const HUNK: &str = "@@ -11,2 +11,2 @@\n-const a = 1;\n+const a = 2;\n export { a };";

fn thread(comments: Value, over: Value) -> Value {
    let count = comments.as_array().unwrap().len();
    let base = json!({
        "path": "src/a.ts", "line": 12, "startLine": null, "originalLine": 12, "originalStartLine": null,
        "isResolved": false, "isOutdated": false, "diffSide": "RIGHT", "startDiffSide": null,
        "hunk": { "nodes": [{ "diffHunk": HUNK }] },
        "comments": { "totalCount": count, "nodes": comments },
    });
    merged(base, over)
}

fn conversation(over: Value) -> Value {
    let base = json!({ "id": "I_1", "comments": { "pageInfo": {}, "nodes": [] }, "reactionGroups": [] });
    merged(base, over)
}

/// What the conversation's read has of the reviews, each with how many comments on lines it holds.
fn reviewed(on_lines: &[(&str, u32)], threads: Value) -> Value {
    let reviews = on_lines.iter().map(|(id, count)| {
        let url = format!("https://github.com/4rtofl/app/pull/12#{id}");
        json!({ "id": id, "url": url, "comments": { "totalCount": count }, "reactionGroups": [] })
    });
    conversation(json!({
        "reviews": { "nodes": reviews.collect::<Vec<_>>() }, "reviewThreads": { "nodes": threads },
    }))
}

// ---- the screen ----

fn worktree() -> Worktree {
    Worktree {
        machine: "m1".into(),
        path: "/work/app".into(),
        branch: Some("feat/12-x".into()),
        github: Some(GithubRepo {
            owner: "4rtofl".into(),
            name: "app".into(),
        }),
        ..Worktree::default()
    }
}

thread_local! {
    /// How many hosts a test had: each is a day after the one before, when what the part read then is too old.
    static HOSTS: Cell<u64> = const { Cell::new(0) };
}

fn host(github: &GitHub) -> FakeHost {
    let host = FakeHost::new();
    let github = github.clone();
    let days = HOSTS.replace(HOSTS.get() + 1);
    host.now(START + days * 86_400_000)
        .on_github(move |call| github.answer(call));
    host
}

fn at(params: &[(&str, &str)]) -> ViewContext {
    ViewContext {
        slot: "worktree-view".into(),
        id: "item".into(),
        params: params.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect(),
        worktree: Some(worktree()),
        app: AppInfo {
            visible: true,
            utc_offset: 540,
            ..AppInfo::default()
        },
        ..ViewContext::default()
    }
}

const ISSUE: &[(&str, &str)] = &[("kind", "issues"), ("number", "12")];
const PULL: &[(&str, &str)] = &[("kind", "pulls"), ("number", "12")];

/// The view once all it reads was read. What it reads next depends on what it drew.
fn settled(host: &FakeHost, view: &FakeView<ItemView>) -> WitTree {
    for _ in 0..4 {
        host.run_tasks();
        view.render();
    }
    view.render()
}

fn show(github: &GitHub, params: &[(&str, &str)]) -> WitTree {
    let host = host(github);
    let view = host.view(at(params));
    settled(&host, &view)
}

fn press(host: &FakeHost, view: &FakeView<ItemView>, action: &str) -> WitTree {
    view.handle(tree::action(action)).unwrap();
    settled(host, view)
}

/// The words of a part itself: those the person reads, of a button without any its tooltip.
fn own_words(part: &Part) -> Vec<String> {
    let one = |s: &String| vec![s.clone()];
    match part {
        Part::Text(t) => one(&t.text),
        Part::Markdown(m) => one(&m.text),
        Part::Code(c) => one(&c.text),
        Part::Badge(b) => one(&b.label),
        Part::Button(b) if b.label.is_empty() => vec![format!("［{}］", b.tooltip.clone().unwrap_or_default())],
        Part::Button(b) => vec![format!("［{}］", b.label)],
        Part::Link(l) => one(&l.label),
        Part::Disclosure(d) => one(&d.summary),
        Part::Section(s) => one(&s.title),
        Part::Row(r) => one(&r.title),
        Part::Callout(c) => c.title.iter().chain(&c.body).cloned().collect(),
        Part::Progress(p) => p.label.iter().cloned().collect(),
        Part::Tabs(t) => vec![t.tabs.iter().map(|t| t.label.clone()).collect::<Vec<_>>().join("|")],
        Part::WorktreeTab(t) => one(&t.label),
        Part::Time(t) if t.format == TimeFormat::Relative => vec!["〈時刻〉".into()],
        _ => Vec::new(),
    }
}

fn below(tree: &WitTree, at: u32, out: &mut Vec<u32>) {
    out.push(at);
    for child in tree::children(&tree.nodes[at as usize].part) {
        below(tree, child, out);
    }
}

/// The root: what no other holds.
fn root(tree: &WitTree) -> u32 {
    tree.nodes.len() as u32 - 1
}

/// The parts from `at` down, in the order they show.
fn parts(tree: &WitTree, at: u32) -> Vec<&Part> {
    let mut all = Vec::new();
    below(tree, at, &mut all);
    all.into_iter().map(|i| &tree.nodes[i as usize].part).collect()
}

fn said_at(tree: &WitTree, at: u32) -> String {
    parts(tree, at)
        .into_iter()
        .flat_map(own_words)
        .collect::<Vec<_>>()
        .join(" ")
}

/// All it says, under its head.
fn said(tree: &WitTree) -> String {
    said_at(tree, root(tree))
}

fn all(tree: &WitTree) -> Vec<&Part> {
    parts(tree, root(tree))
}

/// The disclosure of this summary, and whether it starts open.
fn fold(tree: &WitTree, summary: &str) -> (u32, bool) {
    let mut every = Vec::new();
    below(tree, root(tree), &mut every);
    let found = every.into_iter().find_map(|i| match &tree.nodes[i as usize].part {
        Part::Disclosure(d) if d.summary == summary => Some((i, d.open)),
        _ => None,
    });
    found.unwrap_or_else(|| panic!("no {summary} in {}", said(tree)))
}

fn badge<'t>(tree: &'t WitTree, label: &str) -> &'t gasho_plugin::bindings::parts::Badge {
    let found = all(tree).into_iter().find_map(|p| match p {
        Part::Badge(b) if b.label == label => Some(b),
        _ => None,
    });
    found.unwrap_or_else(|| panic!("no {label} in {}", said(tree)))
}

/// The view a press opens, by its params.
fn opens(press: &Press) -> Vec<(&str, &str)> {
    let Press::Open(Target::WorktreeView(place)) = press else {
        panic!("it opens no view of a worktree: {press:?}");
    };
    assert_eq!(
        (&*place.worktree.machine, &*place.worktree.path, &*place.view),
        ("m1", "/work/app", "item")
    );
    place.params.iter().map(|(n, v)| (&**n, &**v)).collect()
}

/// `all` one after another in `text`.
#[track_caller]
fn assert_in_order(text: &str, all: &[&str]) {
    let mut rest = text;
    for words in all {
        let at = rest
            .find(words)
            .unwrap_or_else(|| panic!("no {words} after the others in {text}"));
        rest = &rest[at + words.len()..];
    }
}

fn header(tree: &WitTree) -> String {
    let header = tree.header.as_ref().expect("a head");
    let actions = header.actions.iter().map(|i| said_at(tree, *i));
    [header.title.clone()]
        .into_iter()
        .chain(actions)
        .collect::<Vec<_>>()
        .join(" ")
}

// ---- 1, 2: the tabs of a worktree ----

fn tab_item(kind: &str, number: u32, title: &str, state: &str, over: Value) -> Value {
    let folder = if kind == "Issue" { "issues" } else { "pull" };
    let base = json!({
        "__typename": kind, "number": number, "title": title, "state": state, "isDraft": false,
        "url": format!("https://github.com/{REPO}/{folder}/{number}"), "updatedAt": "2026-11-18T10:00:00Z",
        "isCrossRepository": false,
    });
    merged(base, over)
}

fn tabs(host: &FakeHost, of: &Worktree) -> WitTree {
    let ask = || GitHubImplement::contributions("worktree-tabs".into(), None, Some(of.clone()));
    for _ in 0..3 {
        ask();
        host.run_tasks();
    }
    ask()
}

fn worktree_tabs(tree: &WitTree) -> Vec<&gasho_plugin::bindings::parts::WorktreeTab> {
    let tabs = tree.nodes.iter().filter_map(|n| match &n.part {
        Part::WorktreeTab(t) => Some(t),
        _ => None,
    });
    tabs.collect()
}

#[test]
fn a_worktree_has_a_tab_for_the_issue_it_is_named_after_and_each_pull_request_of_its_branch() {
    let github = GitHub::default();
    github.answers(
        "items",
        json!({ "data": { "repository": {
            "n12": tab_item("Issue", 12, "タブを足す", "CLOSED", json!({ "stateReason": "NOT_PLANNED" })),
            "pulls": { "nodes": [
                tab_item("PullRequest", 36, "直す", "OPEN", json!({ "isDraft": true })),
                tab_item("PullRequest", 35, "ほかの人の", "OPEN", json!({ "isCrossRepository": true })),
                tab_item("PullRequest", 34, "足す", "CLOSED", json!({})),
                tab_item("PullRequest", 33, "前に同じ名前で", "MERGED", json!({ "headRefOid": "before" })),
            ] },
        } } }),
    );
    let host = host(&github);
    let tree = tabs(&host, &worktree());
    let shown = worktree_tabs(&tree);
    let of = |t: &gasho_plugin::bindings::parts::WorktreeTab| {
        let icon = t.icon.clone().unwrap();
        (t.label.clone(), icon.name, icon.tone, t.tooltip.clone().unwrap())
    };
    let tabs: Vec<_> = shown.iter().map(|t| of(t)).collect();
    let tab = |label: &str, icon: &str, tone, tooltip: &str| (label.into(), icon.into(), tone, tooltip.into());
    assert_eq!(
        tabs,
        [
            tab("#12", "circle-slash", Tone::Neutral, "Issue #12：タブを足す"),
            tab("#36", "git-pull-request-draft", Tone::Neutral, "Pull request #36：直す"),
            tab("#34", "git-pull-request-closed", Tone::Danger, "Pull request #34：足す"),
        ]
    );
    let params = |n: usize| shown[n].params.iter().map(|(n, v)| (&**n, &**v)).collect::<Vec<_>>();
    assert_eq!(params(0), [("kind", "issues"), ("number", "12")]);
    assert_eq!(params(1), [("kind", "pulls"), ("number", "36")]);
    assert_eq!(shown[0].view, "item");
}

#[test]
fn a_tab_counts_what_came_since_its_item_was_last_open() {
    let github = GitHub::default();
    let open = tab_item("PullRequest", 12, "直す", "OPEN", json!({}));
    let closed = tab_item("PullRequest", 11, "閉じた", "CLOSED", json!({}));
    github.answers(
        "items",
        json!({ "data": { "repository": { "pulls": { "nodes": [open, closed] } } } }),
    );
    let first = [comment(1, "amane", "前からある")];
    github.item(pull(json!({ "comments": first })));
    // What it has the first time it is met is nothing new.
    let tree = tabs(&host(&github), &worktree());
    let tab = &worktree_tabs(&tree)[0];
    assert_eq!(
        (tab.badge.as_deref(), tab.tooltip.as_deref()),
        (None, Some("Pull request #12：直す"))
    );

    let check = json!({
        "__typename": "CheckRun", "name": "test", "status": "COMPLETED", "conclusion": "SUCCESS",
        "startedAt": "2026-11-18T14:00:00Z", "completedAt": "2026-11-18T14:10:00Z",
        "detailsUrl": "https://github.com/4rtofl/app/actions/runs/1/job/2",
    });
    let since = json!({
        "comments": [first[0], comment(2, "mona", "新しい"), comment(3, "mona", "もう一つ")],
        "reviews": [review("R1", "mona", "APPROVED", 14, "")], "statusCheckRollup": [check],
    });
    github.item(pull(since));
    let host = host(&github);
    let tree = tabs(&host, &worktree());
    let shown = worktree_tabs(&tree);
    assert_eq!(shown[0].badge.as_deref(), Some("4"));
    let hint = "Pull request #12：直す（新着：コメント 2・レビュー 1・終わったチェック 1）";
    assert_eq!(shown[0].tooltip.as_deref(), Some(hint));
    // Only the open ones are read.
    assert_eq!(shown[1].badge, None);
    assert!(!host.github_calls().iter().any(|c| c.args[..3] == ["pr", "view", "11"]));
}

#[test]
fn a_worktree_that_is_not_on_github_has_no_tabs_and_asks_nothing() {
    let host = host(&GitHub::default());
    let alone = Worktree {
        github: None,
        ..worktree()
    };
    assert!(tabs(&host, &alone).nodes.is_empty());
    let other_place = GitHubImplement::contributions("session-header".into(), None, Some(worktree()));
    assert!(other_place.nodes.is_empty());
    host.run_tasks();
    assert!(host.github_calls().is_empty());
}

#[test]
fn the_lists_are_asked_for_again_only_when_the_tabs_changed() {
    let github = GitHub::default();
    let named = |title: &str| {
        let issue = tab_item("Issue", 12, title, "OPEN", json!({}));
        json!({ "data": { "repository": { "n12": issue, "pulls": { "nodes": [] } } } })
    };
    github.answers("items", named("前の題"));
    let host = host(&github);
    tabs(&host, &worktree());
    let after_first = host.refreshes();
    assert!(after_first > 0);
    tabs(&host, &worktree());
    assert_eq!(host.refreshes(), after_first);
}

// ---- 3, 4: which one, and its head ----

#[test]
fn the_head_has_the_number_the_repository_and_the_way_to_github() {
    let github = GitHub::default();
    github.item(issue(json!({})));
    let tree = show(&github, ISSUE);
    let head = header(&tree);
    assert!(head.starts_with("Issue #12 · 4rtofl/app"), "{head}");
    let link = tree.nodes.iter().find_map(|n| match &n.part {
        Part::Button(b) if b.label == "GitHub" => Some(b.press.clone()),
        _ => None,
    });
    assert!(matches!(link, Some(Press::Open(Target::Url(url))) if url == "https://github.com/4rtofl/app/issues/12"));
    assert_in_order(
        &said(&tree),
        &[
            "テストを足す",
            "Open",
            "4rna-y が",
            "〈時刻〉",
            "に作成",
            "更新",
            "〈時刻〉",
            "に読み込み",
        ],
    );
}

#[test]
fn another_repositorys_is_opened_by_its_ref() {
    let github = GitHub::default();
    github.item(issue(
        json!({ "number": 7, "url": "https://github.com/4rtofl/other/issues/7" }),
    ));
    let host = host(&github);
    let view = host.view(at(&[("kind", "issues"), ("ref", "4rtofl/other#7")]));
    let tree = settled(&host, &view);
    assert!(header(&tree).starts_with("Issue #7 · 4rtofl/other"));
    let read = &host.github_calls()[0].args;
    assert_eq!(read[..5], ["issue", "view", "7", "--repo", OTHER].map(String::from));
}

#[test]
fn a_ref_or_a_number_that_is_none_is_said_and_nothing_is_read() {
    let bad = [
        "other#7",
        "4rtofl/other#0",
        "4rtofl/other#x",
        "4rtofl/other/x#7",
        "-o/r#7",
        "4rtofl/other#1234567890",
    ];
    let refs = bad.map(|r| ("ref", r)).into_iter();
    let numbers = ["0", "x", "1.5", ""].map(|n| ("number", n));
    for params in refs.chain(numbers) {
        let host = host(&GitHub::default());
        let view = host.view(at(&[params]));
        let tree = settled(&host, &view);
        assert!(said(&tree).contains("番号が正しくありません。"), "{params:?}");
        assert!(host.github_calls().is_empty(), "{params:?}");
    }
}

#[test]
fn a_worktree_whose_repository_is_not_on_github_says_so() {
    let host = host(&GitHub::default());
    let mut context = at(ISSUE);
    context.worktree.as_mut().unwrap().github = None;
    let tree = settled(&host, &host.view(context));
    assert!(header(&tree).starts_with("Issue #12 · GitHub のリポジトリがありません"));
    assert!(said(&tree).contains("この worktree のリポジトリは GitHub にありません。"));
    assert!(host.github_calls().is_empty());
}

#[test]
fn the_screen_stays_while_the_worktree_comes_without_its_repository_for_a_moment() {
    let github = GitHub::default();
    github.item(issue(json!({})));
    let host = host(&github);
    let view = host.view(at(ISSUE));
    settled(&host, &view);
    view.change(|c| c.worktree.as_mut().unwrap().github = None);
    assert!(said(&settled(&host, &view)).contains("テストを足す"));
}

#[test]
fn a_pull_request_asked_for_as_an_issue_shows_as_one_and_says_so() {
    let github = GitHub::default();
    github.item(pull(json!({})));
    let tree = show(&github, ISSUE);
    assert!(header(&tree).starts_with("Pull request #12"));
    assert!(said(&tree).contains("#12 は Pull request なので、Pull request として出しています。"));
    // Not when its kind was not said: a #number of a text.
    let tree = show(&github, &[("number", "12")]);
    assert!(header(&tree).starts_with("Pull request #12"));
    assert!(!said(&tree).contains("として出しています"));
}

// ---- 5, 6: the conversation ----

#[test]
fn the_conversation_has_the_body_first_and_then_the_newest() {
    let github = GitHub::default();
    github.item(pull(json!({
        "body": "本文です",
        "comments": [comment(1, "amane", "一つめ"), comment(3, "totosuki", "二つめ")],
        "reviews": [review("R1", "mona", "APPROVED", 12, "よさそうです"), review("R2", "hubot", "CHANGES_REQUESTED", 14, "")],
    })));
    let event = |kind: &str, at: &str, over: Value| {
        merged(
            json!({ "__typename": kind, "createdAt": at, "actor": { "login": "4rna-y" } }),
            over,
        )
    };
    github.of_item(
        "events",
        json!({ "timelineItems": { "nodes": [
            event("LabeledEvent", "2026-11-18T10:10:00Z", json!({ "label": { "name": "bug", "color": "d73a4a" } })),
            event("AssignedEvent", "2026-11-18T10:20:00Z", json!({ "assignee": { "login": "4rna-y" } })),
            event("UnassignedEvent", "2026-11-18T10:30:00Z", json!({ "assignee": { "login": "amane" } })),
            event("ClosedEvent", "2026-11-18T15:00:00Z", json!({})),
            event("ReopenedEvent", "2026-11-18T16:00:00Z", json!({})),
            event("MergedEvent", "2026-11-18T17:00:00Z", json!({})),
        ] } }),
    );
    let tree = show(&github, PULL);
    assert_in_order(
        &said(&tree),
        &[
            "会話",
            "4rna-y が作成",
            "本文です",
            "4rna-y がマージしました",
            "4rna-y が開き直しました",
            "4rna-y が閉じました",
            "hubot がレビュー",
            "修正を依頼",
            "（本文なし）",
            "totosuki がコメント",
            "二つめ",
            "mona がレビュー",
            "承認",
            "よさそうです",
            "amane がコメント",
            "一つめ",
            "4rna-y が amane を担当から外しました",
            "4rna-y が自分を担当にしました",
            "4rna-y がラベル",
            "bug",
            "を付けました",
        ],
    );
    assert!(fold(&tree, "4rna-y が作成").1 && fold(&tree, "amane がコメント").1);
    assert_eq!(badge(&tree, "bug").color.as_deref(), Some("#d73a4a"));
}

#[test]
fn an_empty_body_a_hidden_comment_and_one_without_text_say_so() {
    let github = GitHub::default();
    let hidden = merged(comment(3, "mona", "見せない"), json!({ "isMinimized": true }));
    github.item(issue(
        json!({ "comments": [comment(1, "amane", "  "), hidden], "author": null }),
    ));
    let tree = show(&github, ISSUE);
    let words = said(&tree);
    assert_in_order(
        &words,
        &[
            "不明 が作成",
            "説明はありません。",
            "GitHub で非表示にされたコメントです。",
            "（本文なし）",
        ],
    );
    assert!(!words.contains("見せない"));
}

#[test]
fn how_an_issue_was_closed_is_said() {
    let github = GitHub::default();
    for (reason, words, state) in [
        ("COMPLETED", "4rna-y が閉じました（完了）", "Closed"),
        (
            "NOT_PLANNED",
            "4rna-y が閉じました（対応しない）",
            "Closed（対応しない）",
        ),
        ("DUPLICATE", "4rna-y が閉じました（重複）", "Closed（重複）"),
    ] {
        github.item(issue(json!({ "state": "CLOSED", "stateReason": reason })));
        github.of_item(
            "events",
            json!({ "timelineItems": { "nodes": [
                { "__typename": "ClosedEvent", "createdAt": "2026-11-18T15:00:00Z", "actor": { "login": "4rna-y" }, "stateReason": reason },
            ] } }),
        );
        assert_in_order(&said(&show(&github, ISSUE)), &[state, words]);
    }
}

#[test]
fn what_of_the_conversation_could_not_be_read_is_said_under_the_body() {
    let github = GitHub::default();
    github.item(issue(json!({ "comments": [comment(1, "amane", "一つめ")] })));
    github
        .fails("events", "通信できません")
        .fails("comments", "通信できません");
    assert_in_order(
        &said(&show(&github, ISSUE)),
        &[
            "が作成",
            "ラベル・担当・閉じた・開き直したの記録を読めませんでした：",
            "リアクションと、コメントの編集・削除・bot を隠すのに使う情報を読めませんでした：",
            "一つめ",
        ],
    );
}

#[test]
fn the_comments_of_bots_can_be_hidden_and_shown_again() {
    let github = GitHub::default();
    github.item(issue(json!({ "comments": [
        comment(1, "amane", "人の一つめ"), comment(2, "ci", "bot の一つめ"), comment(3, "deploy", "bot の二つめ"),
        comment(4, "ci", "bot の三つめ"), comment(5, "mona", "人の二つめ"),
    ] })));
    let metas = [(1, "User"), (2, "Bot"), (3, "Bot"), (4, "Bot"), (5, "User")];
    let nodes: Vec<Value> = metas
        .iter()
        .map(|(n, kind)| comment_meta(*n, kind, json!([])))
        .collect();
    github.of_item(
        "comments",
        conversation(json!({ "comments": { "pageInfo": {}, "nodes": nodes } })),
    );
    let host = host(&github);
    let view = host.view(at(ISSUE));
    let tree = settled(&host, &view);
    assert_in_order(
        &said(&tree),
        &[
            "ci がコメント",
            "〈時刻〉",
            "bot",
            "［bot のコメントを隠す］",
            "bot の三つめ",
        ],
    );

    let tree = press(&host, &view, "hide-bots");
    let words = said(&tree);
    assert_in_order(
        &words,
        &[
            "人の二つめ",
            "bot のコメント 3 件を隠しています（ci、deploy）",
            "［表示する］",
            "人の一つめ",
        ],
    );
    assert!(!words.contains("がコメント bot"), "{words}");
    // Kept in the app: another screen hides them too.
    let other = host.view(at(ISSUE));
    assert!(said(&settled(&host, &other)).contains("件を隠しています"));

    let tree = press(&host, &view, "show-bots");
    assert!(said(&tree).contains("bot の二つめ"));
}

#[test]
fn reactions_say_who_gave_them() {
    let group = |content: &str, mine: bool, count: u32, users: &[&str]| {
        let users: Vec<Value> = users.iter().map(|u| json!({ "login": u })).collect();
        json!({ "content": content, "viewerHasReacted": mine, "reactors": { "totalCount": count, "nodes": users } })
    };
    let github = GitHub::default();
    github.item(issue(json!({ "comments": [comment(1, "amane", "一つめ")] })));
    let on_comment = json!([group("HEART", false, 2, &[])]);
    github.of_item(
        "comments",
        conversation(json!({
            "reactionGroups": [group("THUMBS_UP", true, 12, &["a", "b"]), group("EYES", false, 1, &["hubot"])],
            "comments": { "pageInfo": {}, "nodes": [comment_meta(1, "User", on_comment)] },
        })),
    );
    let tree = show(&github, ISSUE);
    let up = badge(&tree, "👍 12");
    assert_eq!(up.tooltip.as_deref(), Some("a、b ほか 10 人 が 👍 を付けました"));
    assert_eq!((up.tone, badge(&tree, "👀 1").tone), (Tone::Accent, Tone::Neutral));
    assert_eq!(
        badge(&tree, "👀 1").tooltip.as_deref(),
        Some("hubot が 👀 を付けました")
    );
    assert_eq!(badge(&tree, "❤️ 2").tooltip.as_deref(), Some("2 人 が ❤️ を付けました"));
    let (comment, _) = fold(&tree, "amane がコメント");
    assert!(said_at(&tree, comment).contains("❤️ 2"));
}

#[test]
fn a_thread_on_lines_shows_its_file_lines_diff_and_replies_under_its_review() {
    let github = GitHub::default();
    github.item(pull(
        json!({ "reviews": [review("R1", "4rna-y", "COMMENTED", 11, "")] }),
    ));
    let first = [
        on_line(1, "4rna-y", "ここは 2 にしますか？", "R1"),
        on_line(3, "totosuki", "はい、2 にしました。", "R9"),
    ];
    let range = json!([on_line(2, "4rna-y", "名前を変えますか？", "R1")]);
    let old = json!([on_line(4, "4rna-y", "消してよいですか？", "R1")]);
    let file = json!([on_line(5, "4rna-y", "このファイルは？", "R1")]);
    let more = json!({ "path": "src/b.ts", "startLine": 3, "line": 5, "originalStartLine": 3, "originalLine": 5, "comments": { "totalCount": 3, "nodes": range } });
    github.of_item(
        "comments",
        reviewed(
            &[("R1", 4)],
            json!([
                thread(json!(first), json!({})),
                thread(range.clone(), more),
                thread(
                    old,
                    json!({ "path": "src/c.ts", "line": 7, "originalLine": 7, "diffSide": "LEFT" })
                ),
                thread(file, json!({ "path": "src/d.ts", "line": null, "originalLine": null })),
            ]),
        ),
    );
    let tree = show(&github, PULL);
    let (review, _) = fold(&tree, "4rna-y がレビュー");
    assert_in_order(
        &said_at(&tree, review),
        &[
            "レビューのコメント",
            "コードの行に 4 件",
            "GitHub で読む",
            "src/a.ts の12 行目",
        ],
    );
    let (a, open) = fold(&tree, "src/a.ts の12 行目");
    assert!(open);
    assert_in_order(
        &said_at(&tree, a),
        &[
            "［GitHub で開く］",
            "11",
            "− const a = 1;",
            "+ const a = 2;",
            "4rna-y",
            "ここは 2 にしますか？",
            "totosuki",
            "はい、2 にしました。",
        ],
    );
    let code = parts(&tree, a).into_iter().find_map(|p| match p {
        Part::Code(c) => Some(c),
        _ => None,
    });
    assert_eq!(code.unwrap().tones, [(0, Tone::Danger), (1, Tone::Success)]);
    let (b, _) = fold(&tree, "src/b.ts の3〜5 行目");
    let rest = "ほかの返信 2 件は [GitHub](https://github.com/4rtofl/app/pull/12#discussion_r2) で読めます。";
    assert!(said_at(&tree, b).contains(rest));
    fold(&tree, "src/c.ts の7 行目（変更前）");
    fold(&tree, "src/d.ts のファイルへのコメント");
}

#[test]
fn a_resolved_or_outdated_thread_starts_folded_and_folds_once_it_is_resolved() {
    let github = GitHub::default();
    github.item(pull(
        json!({ "reviews": [review("R1", "4rna-y", "COMMENTED", 11, "")] }),
    ));
    let threads = |resolved: bool| {
        let a = thread(
            json!([on_line(1, "4rna-y", "一つめ", "R1")]),
            json!({ "isResolved": resolved }),
        );
        let b = json!({ "path": "src/b.ts", "isOutdated": true });
        reviewed(
            &[("R1", 2)],
            json!([a, thread(json!([on_line(2, "4rna-y", "二つめ", "R1")]), b)]),
        )
    };
    github.of_item("comments", threads(false));
    let host = host(&github);
    let view = host.view(at(PULL));
    let tree = settled(&host, &view);
    assert!(fold(&tree, "src/a.ts の12 行目").1);
    let (outdated, open) = fold(&tree, "src/b.ts の12 行目");
    assert!(!open && said_at(&tree, outdated).contains("古いコード"));
    let hint = "コメントのあとで、この行のコードが変わりました（GitHub の Outdated）";
    assert_eq!(badge(&tree, "古いコード").tooltip.as_deref(), Some(hint));

    github.of_item("comments", threads(true));
    let tree = press(&host, &view, "reload");
    let (resolved, open) = fold(&tree, "src/a.ts の12 行目");
    assert!(!open && said_at(&tree, resolved).contains("解決済み"));
}

#[test]
fn a_review_of_replies_only_is_one_line_while_its_threads_show() {
    let reviews = |ids: &[&str]| {
        let of = |id: &&str| match *id {
            "R1" => review("R1", "4rna-y", "COMMENTED", 11, ""),
            id => review(id, "totosuki", "COMMENTED", 13, ""),
        };
        pull(json!({ "reviews": ids.iter().map(of).collect::<Vec<_>>() }))
    };
    let threads = json!([thread(
        json!([
            on_line(1, "4rna-y", "一つめ", "R1"),
            on_line(3, "totosuki", "返信", "R2")
        ]),
        json!({})
    )]);
    let github = GitHub::default();
    github.item(reviews(&["R1", "R2"]));
    github.of_item("comments", reviewed(&[("R1", 1), ("R2", 1)], threads.clone()));
    let words = said(&show(&github, PULL));
    assert_in_order(
        &words,
        &["totosuki が行へのコメントに返信", "src/a.ts", "GitHub で読む"],
    );
    assert!(!words.contains("totosuki がレビュー"));
    assert_eq!(words.matches("返信").count(), 2, "{words}");

    // One of its comments is in no thread read.
    github.of_item("comments", reviewed(&[("R1", 1), ("R2", 2)], threads.clone()));
    let words = said(&show(&github, PULL));
    assert_in_order(&words, &["totosuki がレビュー", "コードの行に 2 件"]);
    assert!(!words.contains("が行へのコメントに返信"));

    // The review its thread is under is not shown.
    github.item(reviews(&["R2"]));
    github.of_item("comments", reviewed(&[("R2", 1), ("R1", 1)], threads));
    assert_in_order(
        &said(&show(&github, PULL)),
        &["totosuki がレビュー", "コードの行に 1 件"],
    );
}

#[test]
fn a_review_whose_comments_on_lines_are_gone_does_not_show_and_one_not_counted_says_where_they_are() {
    let github = GitHub::default();
    github.item(pull(
        json!({ "reviews": [review("R1", "4rna-y", "COMMENTED", 11, "")] }),
    ));
    github.of_item("comments", reviewed(&[("R1", 0)], json!([])));
    assert!(!said(&show(&github, PULL)).contains("がレビュー"));
    github.of_item("comments", reviewed(&[], json!([])));
    let words = "コードの行へのコメントは [GitHub](https://github.com/4rtofl/app/pull/12/files) で読めます。";
    assert!(said(&show(&github, PULL)).contains(words));
}

// ---- 7: a long conversation ----

#[test]
fn a_long_conversation_shows_the_newest_and_the_older_ones_when_asked() {
    let github = GitHub::default();
    let long = "長い本文です。#5 と `コード`。\n\n- 一つ\n- 二つ\n".repeat(20);
    let comments: Vec<Value> = (0..230)
        .map(|n| {
            let at = format!("2026-11-{:02}T{:02}:00:00Z", 1 + n / 24, n % 24);
            json!({
                "author": { "login": "amane" }, "createdAt": at, "body": format!("コメント{n:03} {long}"),
                "url": format!("https://github.com/4rtofl/app/issues/12#issuecomment-{n}"), "isMinimized": false,
            })
        })
        .collect();
    github.item(issue(json!({ "comments": comments })));
    let host = host(&github);
    let view = host.view(at(ISSUE));
    let mut tree = settled(&host, &view);
    let words = said(&tree);
    assert_in_order(&words, &["が作成", "コメント229", "コメント180", "［古いものを出す］"]);
    assert!(!words.contains("コメント179") && !words.contains("件は省いています"));
    for _ in 0..3 {
        tree = press(&host, &view, "older");
    }
    let words = said(&tree);
    // The daemon part gives the latest 200.
    let end = "古いコメント 30 件は省いています。GitHub で読めます。";
    assert_in_order(&words, &["コメント229", "コメント179", "コメント030", end]);
    assert!(!words.contains("［古いものを出す］"));
    assert!(tree.nodes.len() < 10_000 && tree::to_json(&tree).to_string().len() < 4 * 1024 * 1024);
}

#[test]
fn what_a_tree_has_no_room_for_is_left_to_github() {
    let github = GitHub::default();
    let comments: Vec<Value> = (0..200)
        .map(|n| {
            json!({
                "author": { "login": "amane" }, "createdAt": format!("2026-11-{:02}T{:02}:00:00Z", 1 + n / 24, n % 24),
                "body": "あ".repeat(19_000), "isMinimized": false,
                "url": format!("https://github.com/4rtofl/app/issues/12#issuecomment-{n}"),
            })
        })
        .collect();
    github.item(issue(json!({ "comments": comments })));
    let host = host(&github);
    let view = host.view(at(ISSUE));
    let mut tree = settled(&host, &view);
    for _ in 0..4 {
        tree = press(&host, &view, "older");
    }
    assert!(tree::to_json(&tree).to_string().len() < 4 * 1024 * 1024);
    assert!(said(&tree).contains("これより古いものは GitHub で読めます。"));
}

// ---- 8, 9: what the texts have ----

fn markdown<'t>(tree: &'t WitTree, holds: &str) -> &'t gasho_plugin::bindings::parts::Markdown {
    let found = all(tree).into_iter().find_map(|p| match p {
        Part::Markdown(m) if m.text.contains(holds) => Some(m),
        _ => None,
    });
    found.unwrap_or_else(|| panic!("no text with {holds}"))
}

#[test]
fn a_number_in_a_text_opens_it_in_the_worktrees_screen_and_a_hash_on_github() {
    let github = GitHub::default();
    let pulls = json!([tab_item("PullRequest", 5, "タブにある", "OPEN", json!({}))]);
    github.answers(
        "items",
        json!({ "data": { "repository": { "pulls": { "nodes": pulls } } } }),
    );
    let text = "#5 と 4rtofl/other#9 と 4rtofl/App#6 と 64dda90 と `#7` を見る";
    github.item(issue(json!({ "body": text })));
    let host = host(&github);
    tabs(&host, &worktree());
    let tree = settled(&host, &host.view(at(ISSUE)));
    let body = markdown(&tree, "を見る");
    assert_eq!(
        body.text,
        "[#5](https://github.com/4rtofl/app/issues/5#ref) と [4rtofl/other#9](https://github.com/4rtofl/other/issues/9#ref) と \
         [4rtofl/App#6](https://github.com/4rtofl/App/issues/6#ref) と [64dda90](https://github.com/4rtofl/app/commit/64dda90) と `#7` を見る"
    );
    let opened: Vec<_> = body.links.iter().map(|(_, press)| opens(press)).collect();
    // The worktree's pull request: as its tab, with its kind.
    assert_eq!(opened[0], [("kind", "pulls"), ("number", "5")]);
    assert_eq!(opened[1], [("ref", "4rtofl/other#9")]);
    assert_eq!(opened[2], [("number", "6")]);
    assert_eq!(opened.len(), 3);
}

#[test]
fn a_text_full_of_numbers_opens_the_first_100_here_and_fits_in_a_tree() {
    let github = GitHub::default();
    let numbers = |from: u32, count: u32| {
        let all = (from..from + count).map(|n| format!("#{n}"));
        all.collect::<Vec<_>>().join(" ")
    };
    github.item(issue(json!({ "body": numbers(1000, 150) })));
    let tree = show(&github, ISSUE);
    let body = markdown(&tree, "#1000");
    assert_eq!(body.links.len(), 100);
    // The others go to GitHub.
    assert!(body.text.contains("[#1149](https://github.com/4rtofl/app/issues/1149)"));

    let texts: Vec<Value> = (0..50)
        .map(|n| {
            let at = format!("2026-11-18T10:{n:02}:00Z");
            let url = format!("https://github.com/4rtofl/app/issues/12#issuecomment-{n}");
            merged(
                comment(1, "x", &numbers(10_000, 10_000)),
                json!({ "createdAt": at, "url": url }),
            )
        })
        .collect();
    github.item(issue(json!({ "comments": texts })));
    let tree = show(&github, ISSUE);
    let bytes = tree::to_json(&tree).to_string().len();
    assert!(bytes < 4 * 1024 * 1024, "{bytes}");
}

#[test]
fn the_private_images_of_the_texts_show_as_gasho_daemon_reads_them() {
    let private = "https://github.com/user-attachments/assets/6ccdf6c6-91fd-4d53-86ba-ef9e6236b80e";
    let public = "https://github.com/user-attachments/assets/1b2c3d4e-0000-4000-8000-00000000abcd";
    let video = "https://github.com/user-attachments/assets/9f8e7d6c-0000-4000-8000-00000000abcd";
    let github = GitHub::default();
    let body = format!("<img width=\"600\" alt=\"ホーム\" src=\"{private}\" />\n\n[開く]({video})");
    github.item(issue(
        json!({ "body": body, "comments": [comment(1, "amane", &format!("![一覧]({public})"))] }),
    ));
    let host = host(&github);
    host.on_read_attachment(move |url| {
        Ok((url == private).then(|| Attachment {
            media_type: "image/png".into(),
            data: vec![1],
            src: "gasho-asset:1".into(),
        }))
    });
    let tree = settled(&host, &host.view(at(ISSUE)));
    let images = &markdown(&tree, "ホーム").images;
    assert_eq!(images[..], [(private.to_owned(), "gasho-asset:1".to_owned())]);
    let mut read = host.attachments_read();
    read.sort();
    assert_eq!(read, [public, private]);
}

// ---- 10: a read that fails ----

#[test]
fn what_was_read_stays_when_it_cannot_be_read_again() {
    let github = GitHub::default();
    github.item(issue(json!({ "body": "本文です" })));
    let host = host(&github);
    let view = host.view(at(ISSUE));
    settled(&host, &view);
    github.fails("item", "通信できません");
    let words = said(&press(&host, &view, "reload"));
    assert_in_order(&words, &["通信できません", "［読み直す］", "テストを足す", "本文です"]);
    github.item(issue(json!({ "title": "新しい題" })));
    let words = said(&press(&host, &view, "reload"));
    assert!(words.contains("新しい題") && !words.contains("通信できません"));
}

#[test]
fn one_that_could_not_be_read_at_all_says_why() {
    let github = GitHub::default();
    github.fails("item", "通信できません");
    let words = said(&show(&github, ISSUE));
    assert_in_order(&words, &["通信できません", "［読み直す］"]);
}

// ---- 11: the values it has ----

/// The titles of the rows in the right column, top to bottom.
fn side(tree: &WitTree) -> Option<(Vec<String>, u32)> {
    let split = all(tree).into_iter().find_map(|p| match p {
        Part::Split(s) => Some(s.side),
        _ => None,
    })?;
    let titles = parts(tree, split).into_iter().filter_map(|p| match p {
        Part::Section(s) => Some(s.title.clone()),
        _ => None,
    });
    Some((titles.collect(), split))
}

fn wide_and_narrow(github: &GitHub, params: &[(&str, &str)]) -> (WitTree, WitTree) {
    let host = host(github);
    let wide = settled(&host, &host.view(at(params)));
    let mut context = at(params);
    context.app.narrow = true;
    (wide, settled(&host, &host.view(context)))
}

#[test]
fn a_pull_request_has_its_people_labels_and_links() {
    let github = GitHub::default();
    github.item(pull(json!({
        "assignees": [{ "login": "amane" }], "labels": [{ "name": "bug", "color": "d73a4a" }],
        "milestone": { "number": 1, "title": "1.0", "dueOn": "2026-12-04T00:00:00Z" },
        "reviewRequests": [{ "__typename": "User", "login": "asked" }],
        "reviews": [review("R1", "mona", "APPROVED", 11, "")],
        "reviewDecision": "CHANGES_REQUESTED", "additions": 1234, "deletions": 5,
    })));
    let closes = |n: u32, repo: &str, title: &str| json!({ "number": n, "title": title, "state": "OPEN", "url": format!("https://github.com/{repo}/issues/{n}"), "repository": { "nameWithOwner": repo } });
    github.of_item(
        "links",
        json!({
            "manual": { "nodes": [closes(7, OTHER, "ほかの不具合")] }, "keyword": { "nodes": [closes(5, REPO, "不具合")] },
        }),
    );
    let (wide, narrow) = wide_and_narrow(&github, PULL);
    let (titles, column) = side(&wide).expect("two columns");
    assert_eq!(
        titles,
        [
            "レビュアー",
            "担当",
            "ラベル",
            "Project",
            "マイルストーン",
            "閉じる Issue"
        ]
    );
    let words = said_at(&wide, column);
    for of in [
        "asked 待ち",
        "mona 承認",
        "amane",
        "bug",
        "1.0",
        "2026/12/4 まで",
        "4rtofl/other#7 ほかの不具合",
        "#5 不具合 本文",
    ] {
        assert!(words.contains(of), "no {of} in {words}");
    }
    let by_keyword = badge(&wide, "#5 不具合 本文");
    let hint = "本文かコミットの「Closes #5」で紐づいています。外すには、そこから消してください。";
    assert_eq!(by_keyword.tooltip.as_deref(), Some(hint));
    assert_eq!(
        opens(by_keyword.press.as_ref().unwrap()),
        [("kind", "issues"), ("number", "5")]
    );
    let other = badge(&wide, "4rtofl/other#7 ほかの不具合").press.as_ref();
    assert_eq!(opens(other.unwrap()), [("kind", "issues"), ("ref", "4rtofl/other#7")]);
    assert_in_order(
        &said(&wide),
        &["ブランチ", "feat/12-test → main", "+1,234", "−5", "修正の依頼あり"],
    );

    assert!(side(&narrow).is_none());
    assert_in_order(
        &said(&narrow),
        &[
            "担当",
            "amane",
            "ラベル",
            "bug",
            "マイルストーン",
            "Project",
            "ブランチ",
            "閉じる Issue",
            "レビュアー",
            "mona 承認",
            "会話",
        ],
    );
}

#[test]
fn an_issue_has_its_parent_and_sub_issues_and_says_what_it_has_none_of() {
    let of = |n: u32, repo: &str, title: &str, state: &str| json!({ "number": n, "title": title, "state": state, "url": format!("https://github.com/{repo}/issues/{n}"), "repository": { "nameWithOwner": repo } });
    let github = GitHub::default();
    github.item(issue(json!({})));
    let children = json!([
        of(5, REPO, "小さい作業", "CLOSED"),
        of(7, OTHER, "別の作業", "OPEN"),
        of(6, REPO, "もう 1 つ", "OPEN")
    ]);
    github.of_item(
        "sub-issues",
        json!({ "parent": of(166, REPO, "親の作業", "OPEN"), "subIssues": { "nodes": children } }),
    );
    let (wide, narrow) = wide_and_narrow(&github, ISSUE);
    let (titles, column) = side(&wide).expect("two columns");
    assert_eq!(
        titles,
        ["担当", "ラベル", "Project", "マイルストーン", "閉じる Pull request"]
    );
    assert_eq!(said_at(&wide, column).matches("なし").count(), 5);
    for tree in [&wide, &narrow] {
        assert_in_order(
            &said(tree),
            &[
                "親",
                "#166 親の作業",
                "sub-issue",
                "3 件中 1 件を閉じた",
                "#5 小さい作業",
                "4rtofl/other#7 別の作業",
                "#6 もう 1 つ",
            ],
        );
    }
    let row = |title: &str| {
        let found = all(&wide).into_iter().find_map(|p| match p {
            Part::Row(r) if r.title == title => r.press.as_ref(),
            _ => None,
        });
        opens(found.unwrap())
    };
    assert_eq!(row("#166 親の作業"), [("kind", "issues"), ("number", "166")]);
    assert_eq!(
        row("4rtofl/other#7 別の作業"),
        [("kind", "issues"), ("ref", "4rtofl/other#7")]
    );
}

#[test]
fn a_parent_and_sub_issues_that_could_not_be_read_say_why() {
    let github = GitHub::default();
    github.item(issue(json!({})));
    github.fails("sub-issues", "通信できません");
    assert_in_order(
        &said(&show(&github, ISSUE)),
        &["親と sub-issue", "読めませんでした：", "通信できません"],
    );
}

#[test]
fn a_project_shows_its_fields_as_github_does() {
    let github = GitHub::default();
    github.item(issue(json!({})));
    let options = json!([{ "id": "o1", "name": "Todo", "color": "GREEN" }]);
    let fields = json!([
        { "id": "F1", "name": "Status", "dataType": "SINGLE_SELECT", "options": options },
        { "id": "F2", "name": "期限", "dataType": "DATE" }, { "id": "F3", "name": "大きさ", "dataType": "NUMBER" },
        { "id": "F4", "name": "メモ", "dataType": "TEXT" }, { "id": "F5", "name": "回", "dataType": "ITERATION" },
    ]);
    let values = json!([
        { "__typename": "ProjectV2ItemFieldSingleSelectValue", "field": { "id": "F1" }, "optionId": "o1", "name": "Todo" },
        { "__typename": "ProjectV2ItemFieldDateValue", "field": { "id": "F2" }, "date": "2026-11-20" },
        { "__typename": "ProjectV2ItemFieldNumberValue", "field": { "id": "F3" }, "number": 1234.5 },
        { "__typename": "ProjectV2ItemFieldIterationValue", "field": { "id": "F5" }, "iterationId": "i1", "title": "Sprint 1" },
    ]);
    let project = json!({
        "id": "P1", "number": 3, "title": "Board", "url": "https://github.com/orgs/4rtofl/projects/3", "closed": false,
        "viewerCanUpdate": true, "fields": { "nodes": fields },
    });
    let items = json!([{ "id": "PVTI_1", "project": project, "fieldValues": { "nodes": values } }]);
    github.of_item("projects", json!({ "id": "I_1", "projectItems": { "nodes": items } }));
    let tree = show(&github, ISSUE);
    assert_in_order(
        &said(&tree),
        &[
            "Board",
            "#3",
            "Status",
            "Todo",
            "期限",
            "2026/11/20",
            "大きさ",
            "1,234.5",
            "メモ",
            "—",
            "回",
            "Sprint 1",
        ],
    );
    assert_eq!(badge(&tree, "Todo").color.as_deref(), Some("#2da44e"));
}

#[test]
fn a_pull_request_in_a_stack_shows_its_parents_its_children_and_how_far_its_base_went() {
    let github = GitHub::default();
    github.item(pull(json!({ "headRefName": "c", "baseRefName": "b" })));
    let of = |n: u32, title: &str, state: &str, draft: bool, head: &str, base: &str, above: Value| {
        json!({
            "number": n, "title": title, "state": state, "isDraft": draft, "url": format!("https://github.com/4rtofl/app/pull/{n}"),
            "headRefName": head, "baseRefName": base, "isCrossRepository": false, "createdAt": "2026-11-17T00:00:00Z",
            "mergedAt": null, "headRefOid": format!("commit-of-{head}"),
            "baseRef": { "name": base, "target": { "oid": format!("commit-of-{base}") }, "associatedPullRequests": { "nodes": above } },
        })
    };
    let first = of(1, "一つめ", "OPEN", false, "a", "main", json!([]));
    let parent = of(2, "二つめ", "OPEN", true, "b", "a", json!([first]));
    let child = of(14, "上の", "OPEN", false, "d", "c", json!([]));
    let stack = |base: Value| {
        json!({ "data": { "repository": {
            "defaultBranchRef": { "name": "main" }, "pullRequest": { "isCrossRepository": false, "createdAt": "2026-11-18T00:00:00Z" },
            "children": { "nodes": [child] }, "parent": { "nodes": [parent] }, "baseRef": base,
        } } })
    };
    github.answers(
        "stack",
        stack(json!({ "name": "b", "target": { "oid": "commit-of-b" }, "compare": { "behindBy": 2 } })),
    );
    let (wide, narrow) = wide_and_narrow(&github, PULL);
    let row = [
        "親と子",
        "main",
        "#1 一つめ",
        "#2 二つめ",
        "#12 テストを足す",
        "#14 上の",
    ];
    assert_in_order(
        &said(&wide),
        &[&row[..], &["ブランチ", "c → b", "base より 2 commit 遅れています"]].concat(),
    );
    assert_in_order(&said(&narrow), &row);
    let parent = badge(&wide, "#2 二つめ");
    assert_eq!(parent.tooltip.as_deref(), Some("#2 二つめ（Draft）"));
    assert_eq!(
        opens(parent.press.as_ref().unwrap()),
        [("kind", "pulls"), ("number", "2")]
    );

    github.answers("stack", stack(Value::Null));
    assert!(said(&show(&github, PULL)).contains("base のブランチ b はもうありません。"));

    github.fails("stack", "通信できません");
    assert_in_order(
        &said(&show(&github, PULL)),
        &["c → b", "（親と子・base との差を読めませんでした：", "通信できません"],
    );
}

#[test]
fn people_have_their_pictures() {
    let github = GitHub::default();
    github.item(issue(
        json!({ "assignees": [{ "login": "amane" }, { "login": "constructor" }] }),
    ));
    let avatar = "https://avatars.githubusercontent.com/u/1?s=40";
    github.of_item(
        "comments",
        conversation(json!({ "assignees": { "nodes": [{ "login": "amane", "avatarUrl": avatar }] } })),
    );
    let tree = show(&github, ISSUE);
    assert_eq!(badge(&tree, "amane").image.as_deref(), Some(avatar));
    assert_eq!(badge(&tree, "constructor").image, None);
}

// ---- what it asks ----

#[test]
fn nothing_shows_as_missing_while_it_is_read_and_the_same_is_read_once_for_two_screens() {
    let github = GitHub::default();
    github.item(issue(json!({})));
    let host = host(&github);
    let (one, two) = (host.view(at(ISSUE)), host.view(at(ISSUE)));
    let first = one.render();
    assert!(said(&first).contains("読み込み中"), "{}", said(&first));
    settled(&host, &one);
    settled(&host, &two);
    let items = host.github_calls().iter().filter(|c| c.args[0] == "issue").count();
    assert_eq!(items, 1);
    let none: Vec<ScreenAction> = one.screen_actions();
    assert!(none.is_empty(), "{none:?}");
}
