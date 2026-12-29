// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the person changes on the screen of an issue or a pull request: each press as an app sends it, with what gh is
//! then asked for (4rtofl/Gasho.Plugins#495).

use gasho_plugin::gh::CUT_NOTE;
use gasho_plugin::tree::{FieldValue, MenuEntry, SubmitOn, TaskChange};
use gasho_plugin::view::NoticeTone;

use super::*;

/// Something the person does, by the words they see.
#[derive(Clone, Debug)]
pub enum Does<'a> {
    /// A button, by its label, or its tooltip without one.
    Press(&'a str),
    /// The × of a badge.
    TakeOff(&'a str),
    /// A badge itself.
    Badge(&'a str),
    /// In the list that this button opens.
    Pick(&'a str, &'a str),
    /// What is checked in the list when it closes.
    Check(&'a str, &'a [&'a str]),
    Menu(&'a str, &'a str),
    /// The form with this button is sent, with these texts typed. A field left out has what it was given.
    Send(&'a str, &'a [(&'a str, &'a str)]),
    /// A checkbox of the text that holds this.
    Task(&'a str, u32, bool),
}

fn is_named(label: &str, tooltip: &Option<String>, name: &str) -> bool {
    label == name || tooltip.as_deref() == Some(name)
}

fn action_of(press: &Press) -> String {
    let Press::Action(action) = press else {
        panic!("it does not ask the plugin: {press:?}");
    };
    action.clone()
}

fn picker<'t>(tree: &'t WitTree, name: &str) -> &'t gasho_plugin::bindings::parts::Picker {
    let found = all(tree).into_iter().find_map(|p| match p {
        Part::Picker(p) if is_named(&p.label, &p.tooltip, name) => Some(p),
        _ => None,
    });
    found.unwrap_or_else(|| panic!("no list {name} in {}", said(tree)))
}

pub fn menu<'t>(tree: &'t WitTree, name: &str) -> &'t gasho_plugin::bindings::parts::Menu {
    let found = all(tree).into_iter().find_map(|p| match p {
        Part::Menu(m) if is_named(&m.label, &m.tooltip, name) => Some(m),
        _ => None,
    });
    found.unwrap_or_else(|| panic!("no menu {name} in {}", said(tree)))
}

pub fn pressable<'t>(tree: &'t WitTree, name: &str) -> &'t gasho_plugin::bindings::parts::Button {
    let found = all(tree).into_iter().find_map(|p| match p {
        Part::Button(b) if is_named(&b.label, &b.tooltip, name) => Some(b),
        _ => None,
    });
    found.unwrap_or_else(|| panic!("no button {name} in {}", said(tree)))
}

/// The form with this button, and the button.
fn form<'t>(tree: &'t WitTree, submit: &str) -> (u32, &'t gasho_plugin::bindings::parts::Submit) {
    let mut every = Vec::new();
    below(tree, root(tree), &mut every);
    let found = every.into_iter().find_map(|i| match &tree.nodes[i as usize].part {
        Part::Form(f) => Some((i, f.submits.iter().find(|s| s.label == submit)?)),
        _ => None,
    });
    found.unwrap_or_else(|| panic!("no form with {submit} in {}", said(tree)))
}

/// What the form is sent with, `typed` in its fields.
fn values(tree: &WitTree, form: u32, typed: &[(&str, &str)]) -> EventValue {
    let of = |name: &str, given: &str| {
        let own = typed.iter().find(|(n, _)| *n == name);
        FieldValue::Text(own.map_or(given, |(_, text)| text).into())
    };
    let fields = parts(tree, form).into_iter().filter_map(|p| match p {
        Part::Field(f) => Some((f.name.clone(), of(&f.name, &f.value))),
        Part::Checkbox(c) => {
            let is_on = typed.iter().any(|(n, _)| *n == c.name);
            Some((c.name.clone(), FieldValue::Flag(is_on)))
        }
        _ => None,
    });
    EventValue::Form(fields.collect())
}

/// What the app sends for it. Of a part that cannot be used now, it sends nothing: that panics.
pub fn event(host: &FakeHost, view: &FakeView<ItemView>, does: &Does<'_>) -> UiEvent {
    let mut tree = view.render();
    let badge_of = |tree: &WitTree, label: &str| badge(tree, label).clone();
    let (action, value) = match does {
        Does::Press(name) => {
            let button = pressable(&tree, name);
            assert!(!button.disabled && !button.busy, "{name} cannot be pressed");
            (action_of(&button.press), EventValue::None)
        }
        Does::TakeOff(label) => (badge_of(&tree, label).on_remove.expect("a ×"), EventValue::None),
        Does::Badge(label) => (action_of(&badge_of(&tree, label).press.unwrap()), EventValue::None),
        Does::Pick(name, _) | Does::Check(name, _) => {
            if let Some(open) = picker(&tree, name).on_open.clone() {
                view.handle(tree::action(open)).unwrap();
                tree = settled(host, view);
            }
            let list = picker(&tree, name);
            assert!(!list.disabled, "{name} cannot be opened");
            let value = |label: &&str| {
                let found = list.options.iter().find(|o| o.label == *label && !o.disabled);
                found.unwrap_or_else(|| panic!("no {label} in {name}")).value.clone()
            };
            let value = match does {
                Does::Check(_, labels) => EventValue::Texts(labels.iter().map(value).collect()),
                Does::Pick(_, label) => EventValue::Text(value(label)),
                _ => unreachable!(),
            };
            (list.on_pick.clone(), value)
        }
        Does::Menu(name, label) => {
            let menu = menu(&tree, name);
            assert!(!menu.disabled, "{name} cannot be opened");
            let found = menu.entries.iter().find_map(|e| match e {
                MenuEntry::Item(i) if i.label == *label => Some(&i.press),
                _ => None,
            });
            (
                action_of(found.unwrap_or_else(|| panic!("no {label} in {name}"))),
                EventValue::None,
            )
        }
        Does::Send(submit, typed) => {
            let (at, button) = form(&tree, submit);
            assert!(!button.disabled, "{submit} cannot be pressed");
            (button.action.clone(), values(&tree, at, typed))
        }
        Does::Task(text, index, checked) => {
            let action = markdown(&tree, text)
                .on_task
                .clone()
                .expect("its checkboxes can be pressed");
            let (index, checked) = (*index, *checked);
            (action, EventValue::Task(TaskChange { index, checked }))
        }
    };
    UiEvent {
        value,
        ..tree::action(action)
    }
}

/// Does it, and gives what shows once all of it was done.
pub fn done(host: &FakeHost, view: &FakeView<ItemView>, does: &Does<'_>) -> WitTree {
    view.handle(event(host, view, does)).unwrap();
    settled(host, view)
}

/// Does it, which fails: why.
pub fn failed(host: &FakeHost, view: &FakeView<ItemView>, does: &Does<'_>) -> String {
    let why = words(view.handle(event(host, view, does)).unwrap_err());
    settled(host, view);
    why
}

/// A message: its words, how it looks, the second line, and the button with its action.
pub type Notified = (String, NoticeTone, Option<String>, Option<(String, String)>);

/// The messages that came.
pub fn notices(view: &FakeView<ItemView>) -> Vec<Notified> {
    let actions = view.screen_actions().into_iter();
    let notices = actions.filter_map(|a| match a {
        ScreenAction::Notify { message, notice } => Some((message, notice.tone, notice.detail, notice.action)),
        _ => None,
    });
    notices.collect()
}

pub fn last_words(view: &FakeView<ItemView>) -> String {
    notices(view).last().expect("a message").0.clone()
}

/// The action of the button of the last message.
fn undo(view: &FakeView<ItemView>) -> UiEvent {
    let (label, action) = notices(view).last().expect("a message").3.clone().expect("a button");
    assert_eq!(label, "元に戻す");
    tree::action(action)
}

/// What the operations log says of each change, and what gh was asked for.
pub fn changes(github: &GitHub) -> Vec<(String, String)> {
    let all = github.changes.borrow();
    all.iter().map(|c| (c.says.clone(), c.line())).collect()
}

/// What the person is told.
pub fn words(e: gasho_plugin::PluginError) -> String {
    match e {
        gasho_plugin::PluginError::User(why) => why,
        internal => panic!("{internal:?}"),
    }
}

pub fn opened(github: &GitHub, params: &[(&str, &str)]) -> (FakeHost, FakeView<ItemView>) {
    let host = host(github);
    let view = host.view(at(params));
    settled(&host, &view);
    (host, view)
}

pub fn asked(host: &FakeHost, op: &str) -> usize {
    let calls = host.github_calls();
    calls.iter().filter(|c| !c.write && op_of(&c.args) == op).count()
}

/// A repository with something to choose from in each list.
fn repository(github: &GitHub) {
    let label = |name: &str, color: &str| json!({ "name": name, "color": color });
    let milestone = |n: u32, title: &str, due: Value| json!({ "number": n, "title": title, "due_on": due });
    let repo = |name: &str| {
        json!({
            "nameWithOwner": name, "hasIssuesEnabled": true, "isArchived": false, "viewerPermission": "WRITE",
            "visibility": "PUBLIC",
        })
    };
    github
        .answers("user", json!({ "login": "4rna-y" }))
        .answers(
            "repo-labels",
            json!([label("bug", "d73a4a"), label("docs", "0075ca"), label("ui", "1d76db")]),
        )
        .answers(
            "assignees",
            json!([{ "login": "4rna-y" }, { "login": "amane" }, { "login": "mona" }]),
        )
        .answers(
            "milestones",
            json!([
                milestone(1, "1.0", json!("2026-12-04T00:00:00Z")),
                milestone(2, "2.0", Value::Null)
            ]),
        )
        .answers("repos", json!([repo(REPO), repo(OTHER)]));
}

/// An issue that has one of each.
fn busy_issue() -> GitHub {
    let github = GitHub::default();
    repository(&github);
    github.item(issue(json!({
        "labels": [{ "name": "bug", "color": "d73a4a" }], "assignees": [{ "login": "amane" }],
        "milestone": { "number": 1, "title": "1.0", "dueOn": "2026-12-04T00:00:00Z" },
        "body": "- [ ] 書く\n- [x] 読む\n", "comments": [comment(1, "4rna-y", "- [ ] 確かめる"), comment(2, "mona", "見ました")],
    })));
    let own = json!({ "viewerDidAuthor": true, "viewerCanUpdate": true, "viewerCanDelete": true });
    let hearts = json!([{ "content": "HEART", "viewerHasReacted": true, "reactors": { "totalCount": 1, "nodes": [{ "login": "4rna-y" }] } }]);
    github.of_item(
        "comments",
        conversation(json!({
            "comments": { "pageInfo": {}, "nodes": [
                merged(comment_meta(1, "User", json!([])), own), comment_meta(2, "User", hearts),
            ] },
        })),
    );
    let of = |n: u32, repo: &str, title: &str| json!({ "number": n, "title": title, "state": "OPEN", "url": format!("https://github.com/{repo}/issues/{n}"), "repository": { "nameWithOwner": repo } });
    let children = json!([of(5, REPO, "小さい作業"), of(7, OTHER, "別の作業")]);
    github.of_item(
        "sub-issues",
        json!({ "parent": of(166, REPO, "親の作業"), "subIssues": { "nodes": children } }),
    );
    let options =
        json!([{ "id": "o1", "name": "Todo", "color": "GREEN" }, { "id": "o2", "name": "Done", "color": "PURPLE" }]);
    let fields = json!([
        { "id": "F_1", "name": "Status", "dataType": "SINGLE_SELECT", "options": options },
        { "id": "F_2", "name": "期限", "dataType": "DATE" }, { "id": "F_3", "name": "大きさ", "dataType": "NUMBER" },
        { "id": "F_4", "name": "メモ", "dataType": "TEXT" },
    ]);
    let values = json!([
        { "__typename": "ProjectV2ItemFieldSingleSelectValue", "field": { "id": "F_1" }, "optionId": "o1", "name": "Todo" },
        { "__typename": "ProjectV2ItemFieldDateValue", "field": { "id": "F_2" }, "date": "2026-11-20" },
        { "__typename": "ProjectV2ItemFieldTextValue", "field": { "id": "F_4" }, "text": "急ぐ" },
    ]);
    let project = |id: &str, n: u32, title: &str| {
        json!({
            "id": id, "number": n, "title": title, "url": format!("https://github.com/orgs/4rtofl/projects/{n}"),
            "closed": false, "viewerCanUpdate": true, "fields": { "nodes": fields },
        })
    };
    let items =
        json!([{ "id": "PVTI_1", "project": project("PVT_1", 3, "Board"), "fieldValues": { "nodes": values } }]);
    github.answers(
        "projects",
        json!({ "data": {
            "viewer": { "projectsV2": { "nodes": [project("PVT_2", 4, "ほかの")] } },
            "repository": { "issueOrPullRequest": { "id": "I_12", "projectItems": { "nodes": items } } },
        } }),
    );
    github
}

/// A pull request that has one of each.
fn busy_pull() -> GitHub {
    let github = GitHub::default();
    repository(&github);
    let failed = json!({
        "__typename": "CheckRun", "name": "test", "status": "COMPLETED", "conclusion": "FAILURE",
        "startedAt": "2026-11-18T14:00:00Z", "completedAt": "2026-11-18T14:10:00Z", "workflowName": "CI",
        "detailsUrl": "https://github.com/4rtofl/app/actions/runs/91/job/92",
    });
    github.item(pull(json!({
        "reviewRequests": [{ "__typename": "User", "login": "amane" }],
        "reviews": [review("PRR_1", "mona", "APPROVED", 11, "よいです")], "statusCheckRollup": [failed],
    })));
    let reviewed = reviewed(&[("PRR_1", 0)], json!([]));
    github.of_item("comments", merged(reviewed, json!({ "id": "PR_12" })));
    let closes = json!({ "number": 5, "title": "不具合", "state": "OPEN", "url": "https://github.com/4rtofl/app/issues/5", "repository": { "nameWithOwner": REPO } });
    github.answers(
        "links",
        json!({ "data": { "repository": {
            "issueOrPullRequest": { "manual": { "nodes": [closes] }, "keyword": { "nodes": [] } },
            "open": { "nodes": [{ "number": 5, "title": "不具合" }, { "number": 8, "title": "遅い" }] },
        } } }),
    );
    github.answers(
        "stack",
        json!({ "data": { "repository": {
            "defaultBranchRef": { "name": "main" },
            "pullRequest": { "isCrossRepository": false, "createdAt": "2026-11-18T10:00:00Z" },
            "baseRef": { "name": "main", "target": { "oid": "m" }, "compare": { "behindBy": 3 } },
            "children": { "nodes": [] }, "parent": { "nodes": [] },
        } } }),
    );
    mergeable(&github, "MERGEABLE");
    github.answers(
        "branches",
        json!({ "data": { "repository": { "refs": { "pageInfo": { "hasNextPage": false }, "nodes": [{ "name": "dev" }, { "name": "main" }] } } } }),
    );
    github.answers("jobs", json!({ "jobs": [{ "status": "queued" }] }));
    github
}

fn mergeable(github: &GitHub, is: &str) {
    let pull = json!({ "isDraft": false, "mergeable": is, "mergeStateStatus": "CLEAN", "commits": { "nodes": [] } });
    let repo = json!({ "mergeCommitAllowed": true, "pullRequest": pull });
    github.answers("mergeable", json!({ "data": { "repository": repo } }));
}

// ---- 1, 4, 10: each change, and what puts it back ----

/// What the person does; what the log says of it and gh is asked for; the message; the same of what puts it back.
pub type Case<'a> = (Does<'a>, (&'a str, &'a str), &'a str, Option<(&'a str, &'a str)>);

/// Each on a screen of its own.
#[track_caller]
pub fn each_is_made_once_and_put_back(github: impl Fn() -> GitHub, params: &[(&str, &str)], cases: &[Case<'_>]) {
    for (does, (says, args), message, back) in cases {
        let github = github();
        let (host, view) = opened(&github, params);
        let before = asked(&host, "item");
        let event = event(&host, &view, does);
        let running = view.start(event.clone());
        // The seconds a rerun waits for its jobs to show.
        host.advance(Duration::from_secs(1));
        assert_eq!(running.take(), Some(Ok(())), "{does:?}");
        settled(&host, &view);
        let pair = |(says, args): &(&str, &str)| (says.to_string(), args.to_string());
        assert_eq!(changes(&github), [pair(&(says, args))], "{does:?}");
        assert_eq!(host.operations(), [*says], "{does:?}");
        assert_eq!(last_words(&view), *message, "{does:?}");
        assert!(asked(&host, "item") > before, "{does:?} is read again");
        let Some(back) = back else {
            assert_eq!(notices(&view).last().unwrap().3, None, "{does:?}");
            continue;
        };
        view.handle(undo(&view)).unwrap();
        let said = format!("{}（取り消し）", back.0);
        assert_eq!(changes(&github)[1..], [pair(&(&said, back.1))], "{does:?}");
        assert_eq!(last_words(&view), "元に戻しました");
    }
}

const EDIT: &str = "issue edit 12 --repo 4rtofl/app";
const API: &str = "api graphql -f";

#[test]
fn each_change_of_an_issue_asks_gh_once_and_can_be_put_back() {
    let edit = |flags: &str| format!("{EDIT} {flags}");
    let api = |rest: &str| format!("{API} {rest}");
    let patch = |to: &str| format!("api --method PATCH repos/4rtofl/app/issues/12 -F milestone={to} --silent");
    let (add_me, drop_me) = (edit("--add-assignee=4rna-y"), edit("--remove-assignee=4rna-y"));
    let (add_amane, drop_amane) = (edit("--add-assignee=amane"), edit("--remove-assignee=amane"));
    let (add_bug, drop_bug) = (edit("--add-label=\"bug\""), edit("--remove-label=\"bug\""));
    let labels = edit("--add-label=\"docs\" --add-label=\"ui\" --remove-label=\"bug\"");
    let labels_back = edit("--add-label=\"bug\" --remove-label=\"docs\" --remove-label=\"ui\"");
    let (first, second, no_milestone) = (patch("1"), patch("2"), patch("null"));
    let sub = |field: &str| api(&format!("{field} -f parent=I_parent -f child=I_child"));
    let (add_sub, remove_sub) = (sub("addSubIssue"), sub("removeSubIssue"));
    let react =
        |field: &str, subject: &str, content: &str| api(&format!("{field} -f subject={subject} -f content={content}"));
    let (rocket, no_rocket) = (
        react("addReaction", "I_12", "ROCKET"),
        react("removeReaction", "I_12", "ROCKET"),
    );
    let (heart, no_heart) = (
        react("addReaction", "IC_2", "HEART"),
        react("removeReaction", "IC_2", "HEART"),
    );
    let cases: Vec<Case<'_>> = vec![
        (
            Does::Press("自分を担当にする"),
            ("#12 の担当に 4rna-y を足す", &add_me),
            "担当に 4rna-y を足しました",
            Some(("#12 の担当から 4rna-y を外す", &drop_me)),
        ),
        (
            Does::Pick("担当を足す", "4rna-y"),
            ("#12 の担当に 4rna-y を足す", &add_me),
            "担当に 4rna-y を足しました",
            Some(("#12 の担当から 4rna-y を外す", &drop_me)),
        ),
        (
            Does::TakeOff("amane"),
            ("#12 の担当から amane を外す", &drop_amane),
            "担当から amane を外しました",
            Some(("#12 の担当に amane を戻す", &add_amane)),
        ),
        (
            Does::TakeOff("bug"),
            ("#12 のラベル「bug」を外す", &drop_bug),
            "ラベル「bug」を外しました",
            Some(("#12 にラベル「bug」を付け直す", &add_bug)),
        ),
        (
            Does::Check("ラベルを付け外しする", &["docs", "ui"]),
            ("#12 のラベルを変える（「docs」「ui」を付ける、「bug」を外す）", &labels),
            "ラベル「docs」「ui」を付け、「bug」を外しました",
            Some((
                "#12 のラベルを戻す（「bug」を付け直す、「docs」「ui」を外す）",
                &labels_back,
            )),
        ),
        (
            Does::Pick("マイルストーンを変える", "2.0"),
            ("#12 のマイルストーンを「2.0」にする", &second),
            "マイルストーンを「2.0」にしました",
            Some(("#12 のマイルストーンを「1.0」に戻す", &first)),
        ),
        (
            Does::TakeOff("1.0"),
            ("#12 のマイルストーン「1.0」を外す", &no_milestone),
            "マイルストーン「1.0」を外しました",
            Some(("#12 のマイルストーンを「1.0」に戻す", &first)),
        ),
        (
            Does::Press("#166 の sub-issue から外す"),
            ("#12 を #166 の sub-issue から外す", &remove_sub),
            "#166 の sub-issue から外しました",
            Some(("#12 を #166 の sub-issue に戻す", &add_sub)),
        ),
        (
            Does::Press("4rtofl/other#7 を sub-issue から外す"),
            ("#12 の sub-issue から 4rtofl/other#7 を外す", &remove_sub),
            "sub-issue から 4rtofl/other#7 を外しました",
            Some(("#12 に sub-issue 4rtofl/other#7 を戻す", &add_sub)),
        ),
        (
            Does::Send("決める", &[("number", "＃８")]),
            ("#12 に sub-issue #8 を足す", &add_sub),
            "sub-issue に #8 を足しました",
            Some(("#12 の sub-issue から #8 を外す", &remove_sub)),
        ),
        (
            Does::Press("Issue を閉じる"),
            (
                "#12 を閉じる（完了）",
                "issue close 12 --repo 4rtofl/app --reason=completed",
            ),
            "閉じました（完了）",
            Some(("#12 を開き直す", "issue reopen 12 --repo 4rtofl/app")),
        ),
        (
            Does::Menu("会話をロックする", "解決した"),
            (
                "#12 の会話をロックする（解決した）",
                "issue lock 12 --repo 4rtofl/app --reason=resolved",
            ),
            "会話をロックしました",
            Some(("#12 の会話のロックを外す", "issue unlock 12 --repo 4rtofl/app")),
        ),
        (
            Does::Menu("会話をロックする", "理由を付けない"),
            ("#12 の会話をロックする", "issue lock 12 --repo 4rtofl/app"),
            "会話をロックしました",
            Some(("#12 の会話のロックを外す", "issue unlock 12 --repo 4rtofl/app")),
        ),
        (
            Does::Press("ピン留めする"),
            ("#12 をピン留めする", "issue pin 12 --repo 4rtofl/app"),
            "ピン留めしました",
            Some(("#12 のピン留めを外す", "issue unpin 12 --repo 4rtofl/app")),
        ),
        (
            Does::Menu("リアクションを付ける", "🚀"),
            ("#12 の本文に 🚀 を付ける", &rocket),
            "🚀 を付けました",
            Some(("#12 の本文から 🚀 を外す", &no_rocket)),
        ),
        (
            Does::Badge("❤️ 1"),
            ("#12 のコメント（mona）から ❤️ を外す", &no_heart),
            "❤️ を外しました",
            Some(("#12 のコメント（mona）に ❤️ を付ける", &heart)),
        ),
        (
            Does::Send("コメントする", &[("text", "直しました")]),
            (
                "#12 にコメントする",
                "issue comment 12 --repo 4rtofl/app body=直しました",
            ),
            "コメントしました",
            None,
        ),
    ];
    each_is_made_once_and_put_back(busy_issue, ISSUE, &cases);
}

#[test]
fn each_change_of_a_pull_request_asks_gh_once_and_can_be_put_back() {
    let edit = |flags: &str| format!("pr edit 12 --repo 4rtofl/app {flags}");
    let link = |field: &str| format!("{API} {field} -f issue=I_7 -f pull=PR_1");
    let (ask_mona, not_mona) = (edit("--add-reviewer=mona"), edit("--remove-reviewer=mona"));
    let (ask_amane, not_amane) = (edit("--add-reviewer=amane"), edit("--remove-reviewer=amane"));
    let (dev, main) = (edit("--base=dev"), edit("--base=main"));
    let (linked, unlinked) = (link("addCloseIssueReferences"), link("removeCloseIssueReferences"));
    let react = |field: &str| format!("{API} {field} -f subject=PRR_1 -f content=EYES");
    let (eyes, no_eyes) = (react("addReaction"), react("removeReaction"));
    let mut cases: Vec<Case<'_>> = vec![
        (
            Does::Pick("レビューを頼む", "mona"),
            ("#12 のレビューを mona に頼む", &ask_mona),
            "mona にレビューを頼みました",
            Some(("#12 の mona へのレビューの依頼を取り消す", &not_mona)),
        ),
        (
            Does::Press("mona にレビューを頼み直す"),
            ("#12 のレビューを mona に頼む", &ask_mona),
            "mona にレビューを頼みました",
            Some(("#12 の mona へのレビューの依頼を取り消す", &not_mona)),
        ),
        (
            Does::TakeOff("amane 待ち"),
            ("#12 の amane へのレビューの依頼を取り消す", &not_amane),
            "amane へのレビューの依頼を取り消しました",
            Some(("#12 のレビューを amane に頼み直す", &ask_amane)),
        ),
        (
            Does::Pick("base を変える", "dev"),
            ("#12 の base を dev に変える", &dev),
            "base を dev に変えました",
            Some(("#12 の base を main に戻す", &main)),
        ),
        (
            Does::Press("base を取り込む"),
            ("#12 に base（main）を取り込む", "pr update-branch 12 --repo 4rtofl/app"),
            "base を取り込みました。worktree には git pull で入ります",
            None,
        ),
        (
            Does::Pick("閉じる Issue を足す", "#8 遅い"),
            ("#12 が閉じる Issue に #8 を足す", &linked),
            "閉じる Issue に #8 を足しました",
            Some(("#12 が閉じる Issue から #8 を外す", &unlinked)),
        ),
        (
            Does::TakeOff("#5 不具合"),
            ("#12 が閉じる Issue から #5 を外す", &unlinked),
            "閉じる Issue から #5 を外しました",
            Some(("#12 が閉じる Issue に #5 を足し直す", &linked)),
        ),
        (
            Does::Press("Draft に戻す"),
            ("#12 を Draft に戻す", "pr ready 12 --repo 4rtofl/app --undo"),
            "Draft に戻しました",
            Some(("#12 を Ready for review にする", "pr ready 12 --repo 4rtofl/app")),
        ),
        (
            Does::Press("Pull request を閉じる"),
            ("#12 を閉じる", "pr close 12 --repo 4rtofl/app"),
            "閉じました",
            Some(("#12 を開き直す", "pr reopen 12 --repo 4rtofl/app")),
        ),
    ];
    each_is_made_once_and_put_back(busy_pull, PULL, &cases);

    cases = vec![(
        Does::Press("このワークフローの失敗したジョブを、すべて再実行する"),
        (
            "#12 の失敗したジョブを再実行する（CI / test のワークフロー）",
            "run rerun 91 --failed --repo 4rtofl/app",
        ),
        "失敗したジョブを再実行しました",
        None,
    )];
    let checks = [("kind", "pulls"), ("number", "12"), ("tab", "checks")];
    each_is_made_once_and_put_back(busy_pull, &checks, &cases);

    // The menu of the body comes first: with only the review's here.
    let of_review = || {
        let github = busy_pull();
        let kept = merged(reviewed(&[("PRR_1", 0)], json!([])), json!({ "id": "PR_12" }));
        let given =
            json!([{ "content": "EYES", "viewerHasReacted": false, "reactors": { "totalCount": 2, "nodes": [] } }]);
        let mut kept = kept;
        kept["reviews"]["nodes"][0]["reactionGroups"] = given;
        github.of_item("comments", kept);
        github
    };
    cases = vec![(
        Does::Badge("👀 2"),
        ("#12 のレビュー（mona）に 👀 を付ける", &eyes),
        "👀 を付けました",
        Some(("#12 のレビュー（mona）から 👀 を外す", &no_eyes)),
    )];
    let talk = [("kind", "pulls"), ("number", "12"), ("tab", "conversation")];
    each_is_made_once_and_put_back(of_review, &talk, &cases);
}

#[test]
fn what_is_closed_locked_pinned_or_a_draft_is_changed_back() {
    let closed = |over: Value| {
        move || {
            let github = busy_issue();
            github.item(issue(merged(json!({ "state": "CLOSED" }), over.clone())));
            github
        }
    };
    let reopened = ("#12 を開き直す", "issue reopen 12 --repo 4rtofl/app");
    let again = ("#12 を閉じる", "issue close 12 --repo 4rtofl/app --reason=not planned");
    each_is_made_once_and_put_back(
        closed(json!({ "stateReason": "NOT_PLANNED" })),
        ISSUE,
        &[(Does::Press("Issue を開き直す"), reopened, "開き直しました", Some(again))],
    );
    // gh closes none as a duplicate.
    each_is_made_once_and_put_back(
        closed(json!({ "stateReason": "DUPLICATE" })),
        ISSUE,
        &[(Does::Press("Issue を開き直す"), reopened, "開き直しました", None)],
    );
    let locked = || {
        let github = busy_issue();
        github.item(issue(json!({ "isPinned": true })));
        github.answers("locked", json!({ "locked": true, "reason": "too heated" }));
        github
    };
    let lock = (
        "#12 の会話をロックし直す",
        "issue lock 12 --repo 4rtofl/app --reason=too_heated",
    );
    let unlock = ("#12 の会話のロックを外す", "issue unlock 12 --repo 4rtofl/app");
    let pin = ("#12 をピン留めする", "issue pin 12 --repo 4rtofl/app");
    let unpin = ("#12 のピン留めを外す", "issue unpin 12 --repo 4rtofl/app");
    let cases = [
        (
            Does::Press("ロックを外す"),
            unlock,
            "会話のロックを外しました",
            Some(lock),
        ),
        (Does::Press("ピン留めを外す"), unpin, "ピン留めを外しました", Some(pin)),
    ];
    each_is_made_once_and_put_back(locked, ISSUE, &cases);
    let words = said(&show(&locked(), ISSUE));
    assert_in_order(&words, &["ロック中（白熱しすぎている）", "ピン留め中"]);

    let draft = || {
        let github = busy_pull();
        github.item(pull(json!({ "isDraft": true })));
        github
    };
    let ready = ("#12 を Ready for review にする", "pr ready 12 --repo 4rtofl/app");
    let back = ("#12 を Draft に戻す", "pr ready 12 --repo 4rtofl/app --undo");
    let press = Does::Press("Ready for review にする");
    each_is_made_once_and_put_back(
        draft,
        PULL,
        &[(press, ready, "Ready for review にしました", Some(back))],
    );
}

#[test]
fn an_issue_without_a_parent_gets_one_by_its_number() {
    let github = busy_issue();
    github.of_item("sub-issues", json!({ "parent": null, "subIssues": { "nodes": [] } }));
    let (host, view) = opened(&github, ISSUE);
    // The first of the two boxes is the parent's.
    let words = Does::Send("決める", &[("number", "17 と 18")]);
    let refused = view.handle(event(&host, &view, &words));
    let why = "4rtofl/app の Issue の番号か URL を入れてください。";
    assert_eq!(refused, Err(gasho_plugin::PluginError::user(why)));
    assert!(changes(&github).is_empty());
    let address = [("number", "https://github.com/4rtofl/app/issues/17")];
    done(&host, &view, &Does::Send("決める", &address));
    let add = format!("{API} addSubIssue -f parent=I_parent -f child=I_child");
    assert_eq!(changes(&github), [("#12 を #17 の sub-issue にする".into(), add)]);
    assert_eq!(last_words(&view), "#17 の sub-issue にしました");
}

#[test]
fn how_an_issue_is_closed_can_be_chosen() {
    let github = busy_issue();
    let (host, view) = opened(&github, ISSUE);
    done(
        &host,
        &view,
        &Does::Menu("Issue の閉じ方を選ぶ", "対応しないとして閉じる"),
    );
    assert!(changes(&github).is_empty());
    done(&host, &view, &Does::Press("Issue を閉じる（対応しない）"));
    let close = "issue close 12 --repo 4rtofl/app --reason=not planned";
    assert_eq!(changes(&github), [("#12 を閉じる（対応しない）".into(), close.into())]);
}

#[test]
fn the_values_of_a_project_are_changed_and_put_back() {
    let on = "#12 の Project「Board」の「";
    let says = |rest: &str| format!("{on}{rest}");
    let clear =
        |field: &str| format!("{API} clearProjectV2ItemFieldValue -f project=PVT_1 -f item=PVTI_1 -f field={field}");
    let all = |github: &GitHub| -> Vec<(String, String)> { changes(github) };
    let github = busy_issue();
    let (host, view) = opened(&github, ISSUE);
    done(&host, &view, &Does::Pick("「Status」を変える", "Done"));
    let picked = all(&github);
    assert_eq!(picked[0].0, says("Status」を「Done」にする"));
    assert!(picked[0].1.contains("o2"), "{picked:?}");
    assert_eq!(last_words(&view), "「Status」を「Done」にしました");
    view.handle(undo(&view)).unwrap();
    let back = all(&github);
    assert_eq!(back[1].0, says("Status」を戻す（取り消し）"));
    assert!(back[1].1.contains("o1"), "{back:?}");
    settled(&host, &view);
    done(&host, &view, &Does::Pick("「Status」を変える", "空にする"));
    assert_eq!(all(&github)[2], (says("Status」を空にする"), clear("F_1")));
    // The one it has already.
    done(&host, &view, &Does::Pick("「Status」を変える", "Todo"));
    assert_eq!(all(&github).len(), 3);

    // The boxes of the others, by what their buttons send.
    let send = |field: &str, value: &str| UiEvent {
        value: EventValue::Form(vec![("value".into(), FieldValue::Text(value.into()))]),
        ..tree::action(format!("4rtofl/app#12 set-field:PVTI_1:{field}"))
    };
    for (field, value, words, holds) in [
        ("F_2", "2026-12-24", "期限」を「2026/12/24」にする", "2026-12-24"),
        ("F_3", "1.5", "大きさ」を「1.5」にする", "1.5"),
        ("F_4", "-急がない", "メモ」を「-急がない」にする", "-急がない"),
    ] {
        let github = busy_issue();
        let (host, view) = opened(&github, ISSUE);
        let tree = view.render();
        let boxes = all_forms(&tree);
        assert!(
            boxes.contains(&of_item(&view, &format!("set-field:PVTI_1:{field}"))),
            "{boxes:?}"
        );
        view.handle(send(field, value)).unwrap();
        settled(&host, &view);
        let sent = all(&github);
        assert_eq!((sent.len(), &sent[0].0), (1, &says(words)));
        let args = github.changes.borrow()[0].args.join(" ");
        assert!(args.contains(holds), "{args}");
    }
    let (_host, view) = opened(&github, ISSUE);
    for (field, value) in [("F_2", ""), ("F_3", "x"), ("F_4", " ")] {
        assert!(view.handle(send(field, value)).is_err());
    }
    // The same as before.
    assert_eq!(view.handle(send("F_2", "2026-11-20")), Ok(()));
    assert_eq!(all(&github).len(), 3);
}

/// The forms in the boxes that buttons open: the action of each, whether its box can be opened, and the form.
fn boxes(tree: &WitTree) -> Vec<(String, bool, gasho_plugin::bindings::parts::Form)> {
    let mut all = Vec::new();
    for at in 0..tree.nodes.len() as u32 {
        let Part::Popover(popover) = &tree.nodes[at as usize].part else {
            continue;
        };
        all.extend(parts(tree, at).into_iter().filter_map(|p| match p {
            Part::Form(f) => Some((f.submits[0].action.clone(), !popover.disabled, f.clone())),
            _ => None,
        }));
    }
    all
}

#[test]
fn a_box_stays_open_while_it_is_sent_and_can_say_why_that_failed() {
    let merged = busy_pull();
    merged.item(pull(json!({ "state": "MERGED" })));
    let alone = busy_issue();
    alone.of_item("sub-issues", json!({ "parent": null, "subIssues": { "nodes": [] } }));
    let text = |name: &str, typed: &str| (name.to_owned(), FieldValue::Text(typed.into()));
    for (github, params, action, typed) in [
        (busy_issue(), ISSUE, "sub-issue", text("number", "8")),
        (alone, ISSUE, "parent", text("number", "8")),
        (busy_issue(), ISSUE, "set-field:PVTI_1:F_3", text("value", "1.5")),
        (merged, PULL, "revert", ("draft".into(), FieldValue::Flag(false))),
    ] {
        let (host, view) = opened(&github, params);
        github.fails("change", "通信できません");
        host.answers_after(Duration::from_secs(2));
        let action = of_item(&view, action);
        let sent = view.start(UiEvent {
            value: EventValue::Form(vec![typed]),
            ..tree::action(&action)
        });
        // An app closes a box that is disabled, and what failed shows in the box.
        for (of, opens, form) in boxes(&view.render()) {
            let is_sent = of == action;
            assert_eq!((opens, form.busy), (is_sent, is_sent), "{of} while {action} is sent");
        }
        host.advance(Duration::from_secs(9));
        let why = words(sent.take().unwrap().unwrap_err());
        assert!(why.ends_with("通信できません"), "{why}");
        let every = boxes(&settled(&host, &view));
        assert!(every.iter().any(|(of, ..)| *of == action), "{action}");
        assert!(every.iter().all(|(_, opens, form)| *opens && !form.busy), "{action}");
    }
}

#[test]
fn enter_sends_a_box_of_one_line() {
    let github = busy_issue();
    github.of_item("sub-issues", json!({ "parent": null, "subIssues": { "nodes": [] } }));
    let (host, view) = opened(&github, ISSUE);
    let create = picker(&view.render(), "ラベルを付け外しする")
        .on_create
        .clone()
        .unwrap();
    let tree = does(&host, &view, &create, None, EventValue::Text("late".into()));
    let of = |action: &str| of_item(&view, action);
    let mut by_enter: Vec<String> = all(&tree)
        .into_iter()
        .filter_map(|p| match p {
            Part::Form(f) if f.submit_on == SubmitOn::Enter => Some(f.submits[0].action.clone()),
            _ => None,
        })
        .collect();
    by_enter.sort();
    let mut expected = [
        "make-label",
        "parent",
        "set-field:PVTI_1:F_2",
        "set-field:PVTI_1:F_3",
        "set-field:PVTI_1:F_4",
        "sub-issue",
    ]
    .map(of);
    expected.sort();
    assert_eq!(by_enter, expected);
}

/// The first action of each form.
fn all_forms(tree: &WitTree) -> Vec<String> {
    let forms = all(tree).into_iter().filter_map(|p| match p {
        Part::Form(f) => Some(f.submits[0].action.clone()),
        _ => None,
    });
    forms.collect()
}

#[test]
fn an_item_goes_in_a_project_and_out_with_its_values_kept_for_putting_it_back() {
    let github = busy_issue();
    let (host, view) = opened(&github, ISSUE);
    done(&host, &view, &Does::Pick("Project に足す", "ほかの"));
    let (says, args) = changes(&github)[0].clone();
    assert_eq!(says, "#12 を Project「ほかの」に足す");
    assert!(
        args.contains("addProjectV2ItemById") && args.contains("PVT_2") && args.contains("I_12"),
        "{args}"
    );
    assert_eq!(last_words(&view), "Project「ほかの」に足しました");

    let github = busy_issue();
    let (host, view) = opened(&github, ISSUE);
    // Taking it out asks which item of the project it is, and putting it back gives the new one its values.
    github.answers(
        "change",
        json!({ "data": { "addProjectV2ItemById": { "item": { "id": "PVTI_9" } } } }),
    );
    done(&host, &view, &Does::Press("この Project から外す"));
    let taken = changes(&github);
    assert_eq!(taken[0].0, "#12 を Project「Board」から外す");
    assert_eq!(last_words(&view), "Project「Board」から外しました");
    view.handle(undo(&view)).unwrap();
    let back = changes(&github)[taken.len()..].to_vec();
    assert!(
        back.iter()
            .all(|(says, _)| says == "#12 を Project「Board」に戻す（取り消し）"),
        "{back:?}"
    );
    let args: String = back.iter().map(|(_, args)| &**args).collect();
    for value in ["addProjectV2ItemById", "PVTI_9", "o1", "2026-11-20", "急ぐ"] {
        assert!(args.contains(value), "no {value} in {args}");
    }
}

// ---- 2: what could not be changed ----

#[test]
fn a_change_that_failed_says_why_and_shows_what_github_has() {
    let github = busy_issue();
    let (host, view) = opened(&github, ISSUE);
    github.fails("change", "通信できません");
    // Of a × and of a list alike: the app has the list as it was, once its handler fails.
    for (does, what) in [
        (Does::TakeOff("amane"), "「#12 の担当から amane を外す」"),
        (Does::Pick("担当を足す", "mona"), "「#12 の担当に mona を足す」"),
        (
            Does::Check("ラベルを付け外しする", &["bug", "ui"]),
            "「#12 のラベルを変える（「ui」を付ける）」",
        ),
    ] {
        let why = failed(&host, &view, &does);
        assert!(why.starts_with(&format!("{what}ができませんでした：")), "{why}");
        assert!(why.contains("通信できません"), "{why}");
        assert!(notices(&view).is_empty());
    }
    badge(&view.render(), "amane");
    // It can be tried again.
    github.answers("change", json!({}));
    done(&host, &view, &Does::TakeOff("amane"));
    assert_eq!(last_words(&view), "担当から amane を外しました");
    github.fails("change", "通信できません");
    let why = words(view.handle(undo(&view)).unwrap_err());
    assert!(why.contains("（取り消し）」ができませんでした："), "{why}");
}

#[test]
fn a_form_that_could_not_be_sent_says_why_there_and_keeps_what_was_typed() {
    let github = busy_issue();
    let (host, view) = opened(&github, ISSUE);
    github.fails("change", "通信できません");
    let typed = [("text", "直しました")];
    let failed = |does: &Does<'_>| {
        // The app keeps what a form was sent with when its handler fails.
        let why = words(view.handle(event(&host, &view, does)).unwrap_err());
        assert!(
            why.contains("ができませんでした：") && why.contains("通信できません"),
            "{why}"
        );
        settled(&host, &view)
    };
    failed(&Does::Send("コメントする", &typed));
    done(&host, &view, &Does::Press("題を変える"));
    let tree = failed(&Does::Send("保存する", &[("text", "新しい題")]));
    // The box is still open.
    assert_eq!(field(&tree, "題").value, "テストを足す");
    assert!(notices(&view).is_empty());
}

fn field<'t>(tree: &'t WitTree, label: &str) -> &'t gasho_plugin::bindings::parts::Field {
    let found = all(tree).into_iter().find_map(|p| match p {
        Part::Field(f) if f.label == label => Some(f),
        _ => None,
    });
    found.unwrap_or_else(|| panic!("no field {label} in {}", said(tree)))
}

#[test]
fn what_failed_after_the_screen_was_left_is_an_error_that_the_app_says() {
    let github = busy_issue();
    let (host, view) = opened(&github, ISSUE);
    github.fails("change", "通信できません");
    host.answers_after(Duration::from_secs(2));
    let does = Does::Send("コメントする", &[("text", "直しました")]);
    let sent = view.start(event(&host, &view, &does));
    let instance = view.instance().to_owned();
    drop(view);
    host.advance(Duration::from_secs(3));
    // As done, the app would forget what was typed.
    let why = words(sent.take().unwrap().unwrap_err());
    assert!(why.starts_with("「#12 にコメントする」ができませんでした："), "{why}");
    assert!(host.screen_actions_of(&instance).is_empty());
}

/// What is said of a change whose gh was stopped before it ended.
pub fn may_be_made(says: &str) -> String {
    format!(
        "「{says}」ができたか分かりません：GitHub からの応答が遅く、途中で止めました。GitHub で行われたか分かりません。もう一度行う前に、GitHub の今の内容を確かめてください。"
    )
}

#[test]
fn a_change_whose_gh_was_stopped_is_not_told_as_failed_but_to_be_looked_for_on_github() {
    let github = busy_issue();
    let (host, view) = opened(&github, ISSUE);
    done(&host, &view, &Does::TakeOff("amane"));
    let back = undo(&view);
    github.stops("change");
    let told = notices(&view).len();
    let read = asked(&host, "item");
    // What was typed stays: the app keeps it when the handler fails.
    let comment = Does::Send("コメントする", &[("text", "直しました")]);
    assert_eq!(failed(&host, &view, &comment), may_be_made("#12 にコメントする"));
    // The screen has what GitHub has by now.
    assert!(asked(&host, "item") > read);
    assert_eq!(
        words(view.handle(back).unwrap_err()),
        may_be_made("#12 の担当に amane を戻す（取り消し）")
    );
    // Sent again unseen, the label would be refused as one that is there.
    let create = picker(&view.render(), "ラベルを付け外しする")
        .on_create
        .clone()
        .unwrap();
    does(&host, &view, &create, None, EventValue::Text("late".into()));
    let make = Does::Send("作って付ける", &[("name", "late"), ("color", "0e8a16")]);
    assert_eq!(
        failed(&host, &view, &make),
        may_be_made("4rtofl/app にラベル「late」を作る")
    );
    assert_eq!(field(&view.render(), "ラベルの名前").value, "late");
    assert_eq!(notices(&view).len(), told);
}

#[test]
fn a_revert_that_was_stopped_after_the_screen_was_left_may_have_been_made_too() {
    let github = busy_pull();
    github.item(pull(json!({ "state": "MERGED" })));
    let (host, view) = opened(&github, PULL);
    github.stops("change");
    host.answers_after(Duration::from_secs(2));
    let sent = view.start(event(&host, &view, &Does::Send("作る", &[("draft", "")])));
    drop(view);
    host.advance(Duration::from_secs(9));
    let why = words(sent.take().unwrap().unwrap_err());
    assert_eq!(why, may_be_made("#12 を Revert する Pull request を作る"));
}

#[test]
fn a_text_that_could_not_be_saved_shows_on_no_screen() {
    let github = busy_issue();
    let host = host(&github);
    let (view, other) = (host.view(at(ISSUE)), host.view(at(ISSUE)));
    settled(&host, &view);
    settled(&host, &other);
    github.fails("change", "通信できません");
    done(&host, &view, &Does::Press("題を変える"));
    failed(&host, &view, &Does::Send("保存する", &[("text", "新しい題")]));
    failed(&host, &view, &Does::Task("書く", 0, true));
    let tree = settled(&host, &other);
    assert!(said(&tree).starts_with("テストを足す "), "{}", said(&tree));
    assert_eq!(markdown(&tree, "書く").text, "- [ ] 書く\n- [x] 読む\n");
}

#[test]
fn a_text_put_back_on_github_after_it_was_saved_here_shows_as_it_is_there() {
    let github = busy_issue();
    let (host, view) = opened(&github, ISSUE);
    done(&host, &view, &Does::Press("題を変える"));
    let tree = done(&host, &view, &Does::Send("保存する", &[("text", "新しい題")]));
    // What GitHub still has of before the save does not show.
    assert!(said(&tree).starts_with("新しい題 "), "{}", said(&tree));
    github.item(issue(json!({ "updatedAt": "2026-11-19T10:00:00Z" })));
    let tree = press(&host, &view, "reload");
    assert!(said(&tree).starts_with("テストを足す "), "{}", said(&tree));
}

#[test]
fn a_label_that_came_while_the_list_was_open_stays() {
    let github = busy_issue();
    let (host, view) = opened(&github, ISSUE);
    let pick = event(&host, &view, &Does::Check("ラベルを付け外しする", &["ui"]));
    let label = |name: &str| json!({ "name": name, "color": "0075ca" });
    github.item(issue(json!({ "labels": [label("bug"), label("docs")] })));
    press(&host, &view, "reload");
    view.handle(pick).unwrap();
    let made = changes(&github);
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].0, "#12 のラベルを変える（「ui」を付ける、「bug」を外す）");
}

#[test]
fn what_cannot_be_put_back_yet_can_be_once_the_other_change_is_done() {
    let github = busy_issue();
    let (host, view) = opened(&github, ISSUE);
    done(&host, &view, &Does::TakeOff("amane"));
    let back = undo(&view);
    host.answers_after(Duration::from_secs(2));
    let close = view.start(event(&host, &view, &Does::Press("ピン留めする")));
    view.handle(back).unwrap();
    let (what, _, why, _) = notices(&view).pop().unwrap();
    assert_eq!(what, "元に戻せませんでした");
    assert!(why.unwrap().contains("ほかの変更を GitHub に送っています。"));
    let again = undo(&view);
    host.advance(Duration::from_secs(10));
    assert!(close.is_done());
    host.answers_after(Duration::ZERO);
    view.handle(again).unwrap();
    assert_eq!(last_words(&view), "元に戻しました");
}

// ---- 3: once ----

// ---- the item a press is of ----

/// Every action in a tree. An app sends them back as they are.
fn actions(tree: &WitTree) -> Vec<String> {
    let of = |press: &Press| match press {
        Press::Action(action) => Some(action.clone()),
        _ => None,
    };
    let of_part = |part: &Part| -> Vec<Option<String>> {
        match part {
            Part::Button(b) => vec![of(&b.press)],
            Part::Badge(b) => vec![b.on_remove.clone(), b.press.as_ref().and_then(of)],
            Part::Row(r) => vec![r.press.as_ref().and_then(of)],
            Part::Menu(m) => m
                .entries
                .iter()
                .map(|e| if let MenuEntry::Item(i) = e { of(&i.press) } else { None })
                .collect(),
            Part::Picker(p) => vec![
                Some(p.on_pick.clone()),
                p.on_open.clone(),
                p.on_search.clone(),
                p.on_create.clone(),
            ],
            Part::Form(f) => f.submits.iter().map(|s| Some(s.action.clone())).collect(),
            Part::Field(f) => vec![f.on_change.clone()],
            Part::Checkbox(c) => vec![c.on_change.clone()],
            Part::Markdown(m) => vec![m.on_task.clone()],
            Part::Disclosure(d) => vec![d.on_toggle.clone()],
            Part::Dialog(d) => vec![d.on_close.clone()],
            Part::Tabs(t) => vec![t.on_change.clone()],
            _ => Vec::new(),
        }
    };
    tree.nodes.iter().flat_map(|n| of_part(&n.part)).flatten().collect()
}

#[test]
fn every_action_says_of_which_item_it_is() {
    for (github, params) in [(busy_issue(), ISSUE), (busy_pull(), PULL)] {
        let (host, view) = opened(&github, params);
        done(&host, &view, &Does::Press("題を変える"));
        let mut all = actions(&view.render());
        for tab in ["checks", "files"].into_iter().filter(|_| params == PULL) {
            all.extend(actions(&pick(&host, &view, tab)));
        }
        assert!(all.len() > 30, "{all:?}");
        let other: Vec<_> = all.iter().filter(|a| !a.starts_with("4rtofl/app#12 ")).collect();
        assert!(other.is_empty(), "{other:?}");
    }
}

#[test]
fn a_press_of_the_item_that_showed_before_does_nothing_to_the_one_that_shows_now() {
    let github = busy_issue();
    let (host, view) = opened(&github, ISSUE);
    let sent = [
        event(&host, &view, &Does::Send("コメントする", &[("text", "12 への返事")])),
        event(&host, &view, &Does::Press("Issue を閉じる")),
        event(&host, &view, &Does::Press("ピン留めする")),
    ];
    github.item(issue(json!({ "number": 15, "title": "別の Issue" })));
    view.change(|c| c.params = vec![("kind".into(), "issues".into()), ("number".into(), "15".into())]);
    settled(&host, &view);
    for old in &sent {
        // As done, the app would forget what was typed.
        let why = words(view.handle(old.clone()).unwrap_err());
        assert_eq!(why, "画面が別の番号に変わったので、何も送っていません。");
        settled(&host, &view);
    }
    assert!(changes(&github).is_empty(), "{:?}", changes(&github));
    // Of the one that shows, the same goes through.
    done(&host, &view, &Does::Send("コメントする", &[("text", "15 への返事")]));
    let made = changes(&github);
    assert_eq!(made.len(), 1, "{made:?}");
    assert!(made[0].0.starts_with("#15 "), "{made:?}");
}

#[test]
fn what_was_sent_goes_on_for_its_item_after_another_one_shows() {
    let github = busy_issue();
    let (host, view) = opened(&github, ISSUE);
    done(&host, &view, &Does::Press("題を変える"));
    host.answers_after(Duration::from_secs(5));
    let saving = view.start(event(
        &host,
        &view,
        &Does::Send("保存する", &[("text", "12 の新しい題")]),
    ));
    host.answers_after(Duration::ZERO);
    // Of the same title: this GitHub has one item, whose title is looked at before it is written over.
    github.item(issue(json!({ "number": 15 })));
    view.change(|c| c.params = vec![("kind".into(), "issues".into()), ("number".into(), "15".into())]);
    settled(&host, &view);
    done(&host, &view, &Does::Press("題を変える"));
    host.advance(Duration::from_secs(10));
    assert_eq!(saving.take(), Some(Ok(())), "{:?}", notices(&view));
    let made = changes(&github);
    assert_eq!(made.len(), 1, "{made:?}");
    assert!(made[0].0.starts_with("#12 "), "{made:?}");
    // The box of the other one is still open.
    assert_eq!(field(&settled(&host, &view), "題").value, "テストを足す");
}

#[test]
fn a_second_press_while_a_change_runs_sends_nothing_also_from_another_screen() {
    let github = busy_issue();
    let host = host(&github);
    let (view, other) = (host.view(at(ISSUE)), host.view(at(ISSUE)));
    settled(&host, &view);
    settled(&host, &other);
    let close = event(&host, &view, &Does::Press("Issue を閉じる"));
    let comment = event(&host, &view, &Does::Send("コメントする", &[("text", "二度めの")]));
    host.answers_after(Duration::from_secs(2));
    let first = view.start(close.clone());
    let doing = |view: &FakeView<ItemView>| {
        let tree = view.render();
        let button = pressable(&tree, "閉じています…");
        assert!(button.busy);
        assert!(pressable(&tree, "ピン留めする").disabled);
        assert!(picker(&tree, "担当を足す").disabled);
    };
    doing(&view);
    doing(&other);
    for again in [&view, &other] {
        let second = again.start(close.clone());
        host.run_tasks();
        assert_eq!(second.take(), Some(Ok(())));
        // What was typed stays in its form.
        let refused = again.start(comment.clone());
        host.run_tasks();
        assert!(refused.take().unwrap().is_err());
    }
    host.advance(Duration::from_secs(10));
    assert!(first.is_done());
    assert_eq!(changes(&github).len(), 1);
    settled(&host, &view);
    assert!(!pressable(&view.render(), "Issue を閉じる").busy);
}

// ---- 5: written over what changed meanwhile ----

/// The box of the texts of an item: the button that opens it, its label, what it says when the text changed, and the
/// buttons that go on then.
const TITLE: [&str; 5] = [
    "題を変える",
    "題",
    "編集を始めたあとに、GitHub で題が「よそで変えた」に変わりました。このまま保存すると、その変更は消えます。",
    "今の題から書き直す",
    "自分の題で上書きする",
];

#[test]
fn a_title_changed_on_github_meanwhile_is_started_from_or_written_over() {
    let [open, label, warning, restart, overwrite] = TITLE;
    let github = busy_issue();
    let (host, view) = opened(&github, ISSUE);
    let tree = done(&host, &view, &Does::Press(open));
    let key = |tree: &WitTree| {
        let node = tree
            .nodes
            .iter()
            .find(|n| matches!(&n.part, Part::Field(f) if f.label == label));
        node.unwrap().key.clone().unwrap()
    };
    let started = key(&tree);
    github.item(issue(json!({ "title": "よそで変えた" })));
    let tree = press(&host, &view, "reload");
    assert!(said(&tree).contains(warning), "{}", said(&tree));
    // What the person typed is not put out by the title of GitHub's.
    assert_eq!(
        (key(&tree), &*field(&tree, label).value),
        (started.clone(), "テストを足す")
    );
    assert!(form(&tree, "保存する").1.disabled);

    let tree = done(&host, &view, &Does::Send(overwrite, &[("text", "自分の題 ")]));
    let edit = ("#12 の題を変える".to_owned(), format!("{EDIT} --title=自分の題"));
    assert_eq!(changes(&github), [edit]);
    assert!(said(&tree).starts_with("自分の題 ［題を変える］"), "{}", said(&tree));
    github.item(issue(json!({ "title": "自分の題" })));
    view.handle(undo(&view)).unwrap_or_else(|e| panic!("{e}"));

    let (host, view) = opened(&github, ISSUE);
    done(&host, &view, &Does::Press(open));
    github.item(issue(json!({ "title": "もう一度変えた" })));
    press(&host, &view, "reload");
    let tree = done(&host, &view, &Does::Send(restart, &[("text", "自分の題")]));
    assert_eq!(field(&tree, label).value, "もう一度変えた");
    // Another box to the app, which has nothing typed for it.
    assert_ne!(key(&tree), started);
    assert!(!said(&tree).contains("編集を始めたあとに"));
    assert!(!form(&tree, "保存する").1.disabled);
}

#[test]
fn a_body_or_a_comment_changed_on_github_meanwhile_is_shown_beside_what_is_typed() {
    for (nth, noun, args) in [
        (1, "本文", "issue edit 12 --repo 4rtofl/app body=自分の文"),
        (
            0,
            "コメント",
            "api graphql -f updateIssueComment -f id=IC_1 -F body=自分の文",
        ),
    ] {
        let github = busy_issue();
        let (host, view) = opened(&github, ISSUE);
        let tree = view.render();
        let edits: Vec<String> = all(&tree)
            .into_iter()
            .filter_map(|p| match p {
                Part::Button(b) if b.label == "編集" => Some(action_of(&b.press)),
                _ => None,
            })
            .collect();
        assert_eq!(edits.len(), 2, "the comment of someone else cannot be changed");
        press(&host, &view, &edits[1 - nth]);
        github.item(issue(
            json!({ "body": "よその文", "comments": [comment(1, "4rna-y", "よその文")] }),
        ));
        github.answers("comment-body", json!({ "data": { "node": { "body": "よその文" } } }));
        let tree = press(&host, &view, "reload");
        let words = [
            &*format!("編集を始めたあとに、GitHub で{noun}が変わりました。このまま保存すると、その変更は消えます。"),
            &*format!("GitHub の今の{noun}"),
            "よその文",
        ];
        assert_in_order(&said(&tree), &words);
        form(&tree, &format!("今の{noun}から書き直す"));
        let overwrite = format!("自分の{noun}で上書きする");
        done(&host, &view, &Does::Send(&overwrite, &[("text", "自分の文")]));
        let sent = changes(&github);
        assert_eq!((sent.len(), &*sent[0].1), (1, args));
        assert_eq!(last_words(&view), format!("{noun}を変えました"));
    }
}

#[test]
fn a_text_changed_on_github_before_the_screen_knew_is_not_saved() {
    let github = busy_issue();
    let (host, view) = opened(&github, ISSUE);
    done(&host, &view, &Does::Press("題を変える"));
    let save = event(&host, &view, &Does::Send("保存する", &[("text", "自分の題")]));
    github.item(issue(json!({ "title": "よそで変えた" })));
    let why = words(view.handle(save).unwrap_err());
    assert!(
        why.contains("編集を始めたあとに、GitHub で題が変わりました。保存していません。"),
        "{why}"
    );
    assert!(changes(&github).is_empty());
    // It was read again: the box says so now.
    let tree = settled(&host, &view);
    assert!(said(&tree).contains(TITLE[2]), "{}", said(&tree));
}

#[test]
fn what_is_typed_while_it_is_being_saved_stays_in_the_box() {
    let github = busy_issue();
    let (host, view) = opened(&github, ISSUE);
    done(&host, &view, &Does::Press("題を変える"));
    let typed = field(&view.render(), "題").on_change.clone().unwrap();
    let typing = |text: &str| UiEvent {
        value: EventValue::Text(text.into()),
        ..tree::action(typed.clone())
    };
    view.handle(typing("新しい題")).unwrap();
    let save = event(&host, &view, &Does::Send("保存する", &[("text", "新しい題")]));
    host.answers_after(Duration::from_secs(1));
    let saving = view.start(save);
    view.handle(typing("新しい題、さらに")).unwrap();
    host.advance(Duration::from_secs(5));
    assert_eq!(saving.take(), Some(Ok(())));
    host.answers_after(Duration::ZERO);
    let tree = view.render();
    // Its own change is none of someone else's.
    assert!(!said(&tree).contains("編集を始めたあとに"), "{}", said(&tree));
    github.item(issue(json!({ "title": "新しい題" })));
    settled(&host, &view);
    let last = done(&host, &view, &Does::Send("保存する", &[("text", "新しい題、さらに")]));
    assert_eq!(changes(&github)[1].1, format!("{EDIT} --title=新しい題、さらに"));
    assert!(said(&last).starts_with("新しい題、さらに ［題を変える］"));
}

#[test]
fn a_text_saved_as_it_was_is_not_sent_and_an_empty_title_is_refused() {
    let github = busy_issue();
    let (host, view) = opened(&github, ISSUE);
    done(&host, &view, &Does::Press("題を変える"));
    let empty = view.handle(event(&host, &view, &Does::Send("保存する", &[("text", " ")])));
    assert!(words(empty.unwrap_err()).contains("題を空にはできません。"));
    let tree = done(&host, &view, &Does::Send("保存する", &[]));
    assert!(said(&tree).contains("［題を変える］"));
    done(&host, &view, &Does::Press("題を変える"));
    let tree = done(&host, &view, &Does::Send("やめる", &[("text", "途中の")]));
    assert!(said(&tree).contains("［題を変える］"));
    assert!(changes(&github).is_empty());
}

#[test]
fn a_text_is_put_back_only_over_the_one_saved_here() {
    let github = busy_issue();
    let (host, view) = opened(&github, ISSUE);
    let save = |title: &str| {
        done(&host, &view, &Does::Press("題を変える"));
        done(&host, &view, &Does::Send("保存する", &[("text", title)]));
        github.item(issue(json!({ "title": title })));
        settled(&host, &view);
    };
    save("新しい題");
    view.handle(undo(&view)).unwrap();
    assert_eq!(last_words(&view), "元に戻しました");
    let back = (
        "#12 の題を戻す（取り消し）".into(),
        format!("{EDIT} --title=テストを足す"),
    );
    assert_eq!(changes(&github)[1], back);

    github.item(issue(json!({})));
    press(&host, &view, "reload");
    save("もっと新しい題");
    let sent = changes(&github).len();
    github.item(issue(json!({ "title": "よそで変えた" })));
    let why = words(view.handle(undo(&view)).unwrap_err());
    assert!(why.contains("GitHub で題が変わりました。保存していません。"), "{why}");
    assert_eq!(changes(&github).len(), sent);
}

// ---- 6: the checkboxes of a text ----

#[test]
fn a_checkbox_changes_its_item_alone_and_shows_at_once() {
    let github = busy_issue();
    let (host, view) = opened(&github, ISSUE);
    let press = event(&host, &view, &Does::Task("書く", 0, true));
    host.answers_after(Duration::from_secs(1));
    let running = view.start(press);
    let shown = view.render();
    let body = markdown(&shown, "書く");
    assert_eq!((&*body.text, &body.on_task), ("- [x] 書く\n- [x] 読む\n", &None));
    host.advance(Duration::from_secs(9));
    assert_eq!(running.take(), Some(Ok(())));
    host.answers_after(Duration::ZERO);
    let pressed = "issue edit 12 --repo 4rtofl/app body=- [x] 書く\n- [x] 読む\n";
    let says = "#12 の本文の 1 番目の項目にチェックを入れる";
    assert_eq!(changes(&github), [(says.into(), pressed.into())]);
    assert_eq!(last_words(&view), "チェックを入れました");

    let github = busy_issue();
    github.answers(
        "comment-body",
        json!({ "data": { "node": { "body": "- [ ] 確かめる" } } }),
    );
    let (host, view) = opened(&github, ISSUE);
    done(&host, &view, &Does::Task("確かめる", 0, true));
    let edit = "api graphql -f updateIssueComment -f id=IC_1 -F body=- [x] 確かめる";
    let says = "#12 の自分のコメントの 1 番目の項目にチェックを入れる";
    assert_eq!(changes(&github), [(says.into(), edit.into())]);
    // Those of other people are not to be changed here.
    assert_eq!(markdown(&view.render(), "見ました").on_task, None);
}

#[test]
fn an_edit_starts_from_the_text_with_the_checkbox_just_pressed() {
    let github = busy_issue();
    let (host, view) = opened(&github, ISSUE);
    // GitHub's answer still has the body from before.
    done(&host, &view, &Does::Task("書く", 0, true));
    let tree = press(&host, &view, "edit:body");
    let checked = "- [x] 書く\n- [x] 読む\n";
    assert_eq!(field(&tree, "本文").value, checked);
    github.item(issue(json!({ "body": checked })));
    let tree = press(&host, &view, "reload");
    assert!(!said(&tree).contains("編集を始めたあとに"), "{}", said(&tree));
    done(&host, &view, &Does::Send("保存する", &[("text", "書き直した")]));
    assert_eq!(changes(&github)[1].1, format!("{EDIT} body=書き直した"));
}

#[test]
fn a_checkbox_of_a_text_changed_on_github_saves_nothing_and_says_so() {
    let github = busy_issue();
    let (host, view) = opened(&github, ISSUE);
    let press = event(&host, &view, &Does::Task("書く", 0, true));
    github.item(issue(json!({ "body": "- [ ] よそで足した\n- [ ] 書く\n" })));
    let why = words(view.handle(press).unwrap_err());
    let tree = settled(&host, &view);
    assert!(changes(&github).is_empty());
    let says = "「#12 の本文の 1 番目の項目にチェックを入れる」ができませんでした：";
    assert!(why.starts_with(says), "{why}");
    assert!(why.contains("GitHub で本文が変わりました。保存していません。"));
    assert_eq!(markdown(&tree, "書く").text, "- [ ] よそで足した\n- [ ] 書く\n");
}

#[test]
fn a_comment_that_is_not_all_here_or_not_ones_own_cannot_be_changed() {
    let github = busy_issue();
    let long = format!("- [ ] 長い{CUT_NOTE}");
    github.item(issue(json!({ "comments": [comment(1, "4rna-y", &long)] })));
    let (_host, view) = opened(&github, ISSUE);
    let tree = view.render();
    assert_eq!(markdown(&tree, "長い").on_task, None);
    // Of the body only.
    assert_eq!(said(&tree).matches("［編集］").count(), 1);
}

// ---- 7: what is typed is kept on the device ----

/// The keys of the fields whose text the device keeps.
fn kept(tree: &WitTree) -> Vec<String> {
    let kept = tree.nodes.iter().filter_map(|n| match &n.part {
        Part::Field(f) if f.keep_draft => n.key.clone(),
        _ => None,
    });
    kept.collect()
}

#[test]
fn what_is_typed_is_kept_by_what_it_is_written_for() {
    let github = busy_issue();
    let (host, view) = opened(&github, ISSUE);
    assert_eq!(kept(&view.render()), ["new-comment:4rtofl/app#12"]);
    let tree = done(&host, &view, &Does::Press("題を変える"));
    let title = kept(&tree)
        .into_iter()
        .find(|k| k.starts_with("title:4rtofl/app#12:"))
        .unwrap();
    // The field of a new comment is empty again once it was sent: its form resets.
    let (at, _) = form(&tree, "コメントする");
    let Part::Form(send) = &tree.nodes[at as usize].part else {
        unreachable!()
    };
    assert!(send.reset);

    // Another number has its own.
    view.change(|c| c.params = vec![("kind".into(), "issues".into()), ("number".into(), "13".into())]);
    github.item(issue(json!({ "number": 13 })));
    let other = settled(&host, &view);
    assert_eq!(kept(&other), ["new-comment:4rtofl/app#13"]);
    github.item(issue(json!({})));

    // The screen opened again with that draft has its box open, and one with another's does not.
    let with = |drafts: Vec<String>| {
        let host = super::host(&github);
        let view = host.view(ViewContext { drafts, ..at_issue() });
        settled(&host, &view)
    };
    assert!(kept(&with(vec![title.clone()])).contains(&title));
    let of_13 = title.replace("#12:", "#13:");
    assert_eq!(kept(&with(vec![of_13])), ["new-comment:4rtofl/app#12"]);
    // Written over a title GitHub does not have any more.
    github.item(issue(json!({ "title": "よそで変えた" })));
    let tree = with(vec![title.clone()]);
    assert!(kept(&tree).contains(&title) && said(&tree).contains(TITLE[2]));
}

fn at_issue() -> ViewContext {
    at(ISSUE)
}

#[test]
fn of_the_comments_with_a_draft_the_last_one_is_open() {
    let github = busy_issue();
    let own = json!({ "viewerDidAuthor": true, "viewerCanUpdate": true, "viewerCanDelete": true });
    let metas = [1, 2].map(|n| merged(comment_meta(n, "User", json!([])), own.clone()));
    github.of_item(
        "comments",
        conversation(json!({ "comments": { "pageInfo": {}, "nodes": metas } })),
    );
    let host = host(&github);
    let drafts = ["comment-IC_2:4rtofl/app#12:1:0", "comment-IC_1:4rtofl/app#12:1:0"].map(String::from);
    let view = host.view(ViewContext {
        drafts: drafts.to_vec(),
        ..at_issue()
    });
    let tree = settled(&host, &view);
    assert_eq!(kept(&tree), ["new-comment:4rtofl/app#12", &drafts[0]]);
    // The other one goes on from what the device has once its box is opened.
    let tree = done(&host, &view, &Does::Press("編集"));
    assert!(kept(&tree).iter().any(|k| k.starts_with("body:")));
    let tree = press(&host, &view, "edit:comment-IC_1");
    assert!(kept(&tree).contains(&drafts[1]) && !kept(&tree).contains(&drafts[0]));
}

// ---- 8: what is typed is looked for ----

#[test]
fn a_list_that_has_all_of_them_is_looked_through_by_the_app() {
    let github = busy_issue();
    let (_host, view) = opened(&github, ISSUE);
    let tree = view.render();
    let labels = picker(&tree, "ラベルを付け外しする");
    let shown: Vec<_> = labels.options.iter().map(|o| (&*o.label, o.checked)).collect();
    assert_eq!(shown, [("bug", true), ("docs", false), ("ui", false)]);
    assert!(labels.multiple && labels.on_search.is_none());
    let people = picker(&tree, "担当を足す");
    let shown: Vec<_> = people.options.iter().map(|o| &*o.label).collect();
    assert_eq!((shown, &people.on_search), (vec!["4rna-y", "mona"], &None));
    assert_eq!(picker(&tree, "マイルストーンを変える").on_search, None);
}

fn found(host: &FakeHost, view: &FakeView<ItemView>, list: &str, typed: &str) -> WitTree {
    let search = picker(&view.render(), list)
        .on_search
        .clone()
        .expect("it asks for what is typed");
    does(host, view, &search, None, EventValue::Text(typed.into()))
}

fn options(tree: &WitTree, list: &str) -> Vec<String> {
    picker(tree, list).options.iter().map(|o| o.label.clone()).collect()
}

#[test]
fn of_a_repository_with_many_people_and_labels_the_others_are_looked_for_on_github() {
    let github = busy_issue();
    let people: Vec<Value> = (0..100).map(|n| json!({ "login": format!("p{n}") })).collect();
    github.answers("assignees", people.into());
    let many: Vec<Value> = (0..1000)
        .map(|n| json!({ "name": format!("l{n}"), "color": "ededed" }))
        .collect();
    github.answers("repo-labels", many.into());
    let found_people = |logins: &[&str], total: u32| {
        let nodes: Vec<Value> = logins.iter().map(|l| json!({ "login": l })).collect();
        json!({ "data": { "repository": { "assignableUsers": { "totalCount": total, "nodes": nodes } } } })
    };
    github.answers("found-people", found_people(&["octocat", "amane"], 2));
    let labels = json!({ "totalCount": 1, "nodes": [{ "name": "octo", "color": "0e8a16" }] });
    github.answers(
        "found-labels",
        json!({ "data": { "repository": { "labels": labels } } }),
    );
    let (host, view) = opened(&github, ISSUE);
    assert!(picker(&view.render(), "担当を足す").more);
    let tree = found(&host, &view, "担当を足す", "OCTO");
    // Not the one who is assigned.
    assert_eq!(options(&tree, "担当を足す"), ["octocat"]);
    assert!(!picker(&tree, "担当を足す").more);
    let tree = found(&host, &view, "担当を足す", "p99");
    assert_eq!(options(&tree, "担当を足す"), ["p99", "octocat"]);

    // A new one is offered only once GitHub has none of the name.
    assert_eq!(picker(&view.render(), "ラベルを付け外しする").on_create, None);
    let tree = found(&host, &view, "ラベルを付け外しする", "octo");
    let list = picker(&tree, "ラベルを付け外しする");
    assert!(list.options.iter().any(|o| o.label == "octo") && list.on_create.is_some());

    github.fails("found-people", "通信できません");
    let tree = found(&host, &view, "担当を足す", "q");
    let why = picker(&tree, "担当を足す").error.clone().unwrap();
    assert!(
        why.starts_with("GitHub で探せませんでした：") && why.contains("通信できません"),
        "{why}"
    );
}

#[test]
fn only_the_answer_to_what_was_typed_last_shows() {
    let github = busy_pull();
    let (host, view) = opened(&github, PULL);
    let list = "base を変える";
    let search = picker(&view.render(), list).on_search.clone().unwrap();
    let typed = |text: &str| UiEvent {
        value: EventValue::Text(text.into()),
        ..tree::action(search.clone())
    };
    let named = |name: &str| json!({ "data": { "repository": { "refs": { "pageInfo": { "hasNextPage": true }, "nodes": [{ "name": name }] } } } });
    host.answers_after(Duration::from_secs(1));
    let first = view.start(typed("a"));
    let second = view.start(typed("ab"));
    assert!(picker(&view.render(), list).busy);
    github.answers("branches", named("ab-1"));
    host.advance(Duration::from_secs(2));
    assert!(first.is_done() && second.is_done());
    let tree = view.render();
    assert_eq!(
        (options(&tree, list), picker(&tree, list).more),
        (vec!["ab-1".into()], true)
    );
    let filters = host.github_calls().into_iter().flat_map(|c| c.args);
    assert_eq!(filters.filter(|a| a == "filter=ab").count(), 1);
}

#[test]
fn the_default_branch_comes_first_and_the_branches_of_the_pull_request_not_at_all() {
    let github = busy_pull();
    github.item(pull(json!({ "baseRefName": "zeta", "headRefName": "dev" })));
    let names = ["alpha", "dev", "main", "zeta"].map(|n| json!({ "name": n }));
    github.answers(
        "branches",
        json!({ "data": { "repository": { "refs": { "pageInfo": { "hasNextPage": false }, "nodes": names } } } }),
    );
    let (host, view) = opened(&github, PULL);
    let open = picker(&view.render(), "base を変える").on_open.clone().unwrap();
    let tree = press(&host, &view, &open);
    assert_eq!(options(&tree, "base を変える"), ["main", "alpha"]);
}

#[test]
fn a_new_label_is_made_with_its_color_and_put_on() {
    let github = busy_issue();
    let (host, view) = opened(&github, ISSUE);
    let create = picker(&view.render(), "ラベルを付け外しする")
        .on_create
        .clone()
        .unwrap();
    let tree = does(&host, &view, &create, None, EventValue::Text("needs-review".into()));
    assert_eq!(field(&tree, "ラベルの名前").value, "needs-review");
    let why = |name: &str, color: &str| {
        let typed = [("name", name), ("color", color)];
        words(
            view.handle(event(&host, &view, &Does::Send("作って付ける", &typed)))
                .unwrap_err(),
        )
    };
    assert_eq!(why("BUG", "0e8a16"), "「BUG」はもうあります。");
    assert_eq!(why("a,b", "0e8a16"), "名前に「,」は使えません。");
    assert_eq!(why("ok", "12345g"), "色は 16 進数 6 桁で入れてください（例: 1d76db）。");
    let tree = done(&host, &view, &Does::Pick("ラベルの色", "#0e8a16"));
    assert_eq!(field(&tree, "色（16 進数 6 桁）").value, "0e8a16");
    assert_eq!(badge(&tree, "needs-review").color.as_deref(), Some("#0e8a16"));
    assert!(changes(&github).is_empty());

    github.fails("change", "通信できません");
    assert!(why("needs-review", "0e8a16").contains("通信できません"));
    github.answers("change", json!({}));
    github.changes.borrow_mut().clear();
    let read = asked(&host, "repo-labels");
    let tree = done(
        &host,
        &view,
        &Does::Send("作って付ける", &[("description", "見てほしい")]),
    );
    let make =
        "api --method POST repos/4rtofl/app/labels -f name=needs-review -f color=0e8a16 -f description=見てほしい";
    let made = [
        ("4rtofl/app にラベル「needs-review」を作る".to_owned(), make.to_owned()),
        (
            "#12 のラベルを変える（「needs-review」を付ける）".into(),
            format!("{EDIT} --add-label=\"needs-review\""),
        ),
    ];
    assert_eq!(changes(&github), made);
    assert_eq!(last_words(&view), "ラベル「needs-review」を作って付けました");
    assert!(asked(&host, "repo-labels") > read);
    assert!(!said(&tree).contains("needs-review"), "the box is closed");
}

// ---- 9: asked first ----

#[test]
fn a_comment_is_deleted_only_once_the_person_says_so_again() {
    let github = busy_issue();
    let (host, view) = opened(&github, ISSUE);
    let tree = view.render();
    // Only one's own.
    let buttons = all(&tree)
        .into_iter()
        .filter(|p| matches!(p, Part::Button(b) if b.tooltip.as_deref() == Some("コメントを削除する")));
    assert_eq!(buttons.count(), 1);
    let confirm = pressable(&tree, "コメントを削除する").confirm.clone().expect("it asks");
    assert_eq!(confirm.text, "このコメントを削除します。GitHub でも元に戻せません。");
    assert_eq!(confirm.button.as_deref(), Some("削除する"));
    done(&host, &view, &Does::Press("コメントを削除する"));
    let delete = "api graphql -f deleteIssueComment -f id=IC_1";
    assert_eq!(
        changes(&github),
        [("#12 の自分のコメントを削除する".into(), delete.into())]
    );
    let (words, _, _, undo) = notices(&view).pop().unwrap();
    assert_eq!((&*words, undo), ("コメントを削除しました", None));
}

#[test]
fn an_issue_is_moved_only_once_the_person_says_so_again_and_the_screen_says_where_to() {
    let github = busy_issue();
    let (host, view) = opened(&github, ISSUE);
    // Read only when the list is opened.
    assert_eq!(asked(&host, "repos"), 0);
    let tree = done(&host, &view, &Does::Pick("別の repo に移す", OTHER));
    let ask = "#12 を 4rtofl/other に移します。移した先では番号が変わり、元に戻すにはもう一度移します（番号はまた変わります）。";
    assert!(said(&tree).contains(ask));
    let tree = done(&host, &view, &Does::Press("戻る"));
    assert!(!said(&tree).contains(ask) && changes(&github).is_empty());

    done(&host, &view, &Does::Pick("別の repo に移す", OTHER));
    github.answers("change", json!("https://github.com/4rtofl/other/issues/3\n"));
    done(&host, &view, &Does::Press("移す"));
    let moved = "issue transfer 12 4rtofl/other --repo 4rtofl/app";
    assert_eq!(changes(&github), [("#12 を 4rtofl/other に移す".into(), moved.into())]);
    assert_eq!(last_words(&view), "4rtofl/other に移しました");
    let words = "#12 を 4rtofl/other に移しました（移した先の番号は #3）。この画面の番号では、もう読めません。";
    // Also on a screen opened after.
    drop(view);
    let view = host.view(at(ISSUE));
    let tree = settled(&host, &view);
    assert!(said(&tree).contains(words), "{}", said(&tree));
    let open = pressable(&tree, "GitHub で開く");
    let Press::Open(Target::Url(url)) = &open.press else {
        panic!("{open:?}");
    };
    assert_eq!(url, "https://github.com/4rtofl/other/issues/3");
}

/// Its dialog is gone as it is sent, and an app drops the error of a button that is gone with the next drawing.
#[test]
fn a_move_that_was_not_made_is_told_by_a_message_as_its_dialog_is_gone() {
    let says = "#12 を 4rtofl/other に移す";
    let asked = || {
        let github = busy_issue();
        let (host, view) = opened(&github, ISSUE);
        done(&host, &view, &Does::Pick("別の repo に移す", OTHER));
        (github, host, view)
    };
    let told = |host: &FakeHost, view: &FakeView<ItemView>| {
        let tree = done(host, view, &Does::Press("移す"));
        assert!(!said(&tree).contains("移した先では番号が変わり"));
        let (why, tone, detail, action) = notices(view).pop().unwrap();
        assert_eq!((tone, detail, action), (NoticeTone::Error, None, None));
        why
    };

    let (github, host, view) = asked();
    github.fails("change", "通信できません");
    let why = told(&host, &view);
    assert!(why.starts_with(&format!("「{says}」ができませんでした：")), "{why}");

    let (github, host, view) = asked();
    github.stops("change");
    assert_eq!(told(&host, &view), may_be_made(says));

    // Once the screen is left, the app says the error.
    let (github, host, view) = asked();
    github.fails("change", "通信できません");
    host.answers_after(Duration::from_secs(2));
    let sent = view.start(event(&host, &view, &Does::Press("移す")));
    drop(view);
    host.advance(Duration::from_secs(3));
    assert!(words(sent.take().unwrap().unwrap_err()).starts_with(&format!("「{says}」")));
}

#[test]
fn an_issue_that_can_go_nowhere_says_where_it_could() {
    let github = busy_issue();
    github.answers("repos", json!([]));
    let (host, view) = opened(&github, ISSUE);
    let open = picker(&view.render(), "別の repo に移す").on_open.clone().unwrap();
    let tree = press(&host, &view, &open);
    let only = &picker(&tree, "別の repo に移す").options[0];
    let hint = "同じ owner で、Issue があり、書き込める repo だけに移せます";
    assert_eq!(
        (&*only.label, only.hint.as_deref(), only.disabled),
        ("移せる repo がありません", Some(hint), true)
    );
}

#[test]
fn a_merged_pull_request_is_reverted_from_a_box_that_says_what_it_does() {
    let github = busy_pull();
    github.item(pull(json!({ "state": "MERGED" })));
    let (host, view) = opened(&github, PULL);
    let tree = view.render();
    let says = "#12 の変更を元に戻すコミットを新しいブランチに作り、その Pull request を開きます（GitHub の Revert ボタンと同じ）。";
    assert_in_order(&said(&tree), &["［Revert する Pull request を作る］", says]);
    done(&host, &view, &Does::Send("やめる", &[]));
    assert!(changes(&github).is_empty());
    let made = json!({ "number": 40, "url": "https://github.com/4rtofl/app/pull/40" });
    github.answers(
        "change",
        json!({ "data": { "revertPullRequest": { "revertPullRequest": made } } }),
    );
    let tree = done(&host, &view, &Does::Send("作る", &[("draft", "")]));
    let revert = format!("{API} revertPullRequest -f id=PR_1 -F draft=true");
    assert_eq!(
        changes(&github),
        [("#12 を Revert する Pull request を作る".into(), revert)]
    );
    assert!(said(&tree).contains("#12 を Revert する Pull request #40 を作りました。"));
    let open = pressable(&tree, "#40 を開く");
    assert_eq!(opens(&open.press), [("kind", "pulls"), ("number", "40")]);
    // Not on another one's screen.
    view.change(|c| c.params = vec![("kind".into(), "pulls".into()), ("number".into(), "13".into())]);
    github.item(pull(json!({ "number": 13 })));
    assert!(!said(&settled(&host, &view)).contains("を作りました。"));
}

// ---- where it goes, and what is read after ----

#[test]
fn a_comment_goes_to_the_other_repository_whose_item_shows() {
    let github = busy_issue();
    let (host, view) = opened(&github, &[("kind", "issues"), ("ref", "4rtofl/other#12")]);
    done(&host, &view, &Does::Send("コメントする", &[("text", "直しました")]));
    let says = "4rtofl/other#12 にコメントする";
    let args = "issue comment 12 --repo 4rtofl/other body=直しました";
    assert_eq!(changes(&github), [(says.into(), args.into())]);
}

#[test]
fn the_tabs_of_the_worktree_are_read_again_after_a_change() {
    let github = busy_pull();
    let list = |state: &str| {
        let own = tab_item("PullRequest", 12, "直す", state, json!({}));
        json!({ "data": { "repository": { "pulls": { "nodes": [own] } } } })
    };
    github.answers("items", list("OPEN"));
    let host = host(&github);
    host.settings(json!({ "refreshSeconds": 0 }));
    let icon = || format!("{:?}", worktree_tabs(&tabs(&host, &worktree()))[0].icon);
    let open = icon();
    let view = host.view(at(PULL));
    settled(&host, &view);
    github.answers("items", list("CLOSED"));
    let asked = host.refreshes();
    done(&host, &view, &Does::Press("Pull request を閉じる"));
    assert!(host.refreshes() > asked);
    assert_ne!(icon(), open);
}

#[test]
fn tabs_that_were_being_read_as_a_change_ended_are_read_once_more() {
    let github = busy_pull();
    let list = |state: &str| {
        let own = tab_item("PullRequest", 12, "直す", state, json!({}));
        json!({ "data": { "repository": { "pulls": { "nodes": [own] } } } })
    };
    github.answers("items", list("OPEN"));
    let host = host(&github);
    // Nothing is read again by itself.
    host.settings(json!({ "refreshSeconds": 0 }));
    let icon = |tree: &WitTree| format!("{:?}", worktree_tabs(tree)[0].icon);
    let open = icon(&tabs(&host, &worktree()));
    let view = host.view(at(PULL));
    settled(&host, &view);
    let ask = || GitHubImplement::contributions("worktree-tabs".into(), None, Some(worktree()));

    // The first change has them read, which takes longer than the second change.
    done(&host, &view, &Does::Press("自分を担当にする"));
    host.answers_after(Duration::from_secs(5));
    ask();
    host.run_tasks();
    host.answers_after(Duration::from_secs(1));
    let mut told = host.refreshes();
    let closed = view.start(event(&host, &view, &Does::Press("Pull request を閉じる")));
    host.advance(Duration::from_secs(2));
    assert_eq!(closed.take(), Some(Ok(())));
    // As the app does: it asks for the tabs each time it is told that they changed, and shows what it got last.
    let mut shown = ask();
    for second in 2..20 {
        if second == 5 {
            github.answers("items", list("CLOSED"));
        }
        host.advance(Duration::from_secs(1));
        if host.refreshes() != told {
            told = host.refreshes();
            shown = ask();
        }
    }
    assert_ne!(icon(&shown), open);
}

#[test]
fn the_files_are_read_again_after_a_change() {
    let github = busy_pull();
    let (host, view) = opened(&github, &[("kind", "pulls"), ("number", "12"), ("tab", "files")]);
    let before = asked(&host, "files");
    done(&host, &view, &Does::Pick("base を変える", "dev"));
    assert_eq!(asked(&host, "files"), before + 1);
}

#[test]
fn no_review_is_asked_for_on_a_pull_request_that_is_closed() {
    for state in ["CLOSED", "MERGED"] {
        let github = busy_pull();
        github.item(pull(
            json!({ "state": state, "reviews": [review("PRR_1", "mona", "APPROVED", 11, "")] }),
        ));
        let tree = show(&github, PULL);
        let of = |p: &&Part| matches!(p, Part::Button(b) if b.tooltip.as_deref() == Some("mona にレビューを頼み直す"));
        assert!(!all(&tree).iter().any(of), "{state}");
    }
}

// ---- the base of a pull request ----

#[test]
fn a_base_that_conflicts_is_not_taken_in_here() {
    let github = busy_pull();
    mergeable(&github, "CONFLICTING");
    let tree = show(&github, PULL);
    let words = "base より 3 commit 遅れています。衝突しているので、ここからは取り込めません";
    assert!(said(&tree).contains(words), "{}", said(&tree));
    assert!(!said(&tree).contains("［base を取り込む］"));
}

#[test]
fn a_pull_request_whose_parent_was_merged_goes_on_the_branch_it_went_into() {
    let github = busy_pull();
    github.item(pull(json!({ "baseRefName": "feat/1-a" })));
    let parent = json!({
        "number": 1, "title": "一つめ", "state": "MERGED", "isDraft": false, "url": "https://github.com/4rtofl/app/pull/1",
        "headRefName": "feat/1-a", "baseRefName": "main", "isCrossRepository": false, "createdAt": "2026-11-17T00:00:00Z",
        "mergedAt": "2026-11-18T11:00:00Z", "headRefOid": "a",
        "baseRef": { "name": "main", "target": { "oid": "m" }, "associatedPullRequests": { "nodes": [] } },
    });
    github.answers(
        "stack",
        json!({ "data": { "repository": {
            "defaultBranchRef": { "name": "main" },
            "pullRequest": { "isCrossRepository": false, "createdAt": "2026-11-18T00:00:00Z" },
            "children": { "nodes": [] }, "parent": { "nodes": [parent] }, "baseRef": null,
        } } }),
    );
    let (host, view) = opened(&github, PULL);
    let words = said(&view.render());
    assert_in_order(
        &words,
        &[
            "base のブランチ feat/1-a はもうありません。親の #1 はマージされています。",
            "［base を main に変える］",
        ],
    );
    done(&host, &view, &Does::Press("base を main に変える"));
    let edit = "pr edit 12 --repo 4rtofl/app --base=main";
    assert_eq!(changes(&github), [("#12 の base を main に変える".into(), edit.into())]);
    // A branch that is gone cannot be the base again.
    assert_eq!(notices(&view).pop().unwrap().3, None);
}

// ---- 11: what gh's login may not do ----

#[test]
fn without_the_scope_of_projects_the_command_that_gives_it_is_said() {
    let github = busy_issue();
    let scope = "gh: Your token has not been granted the required scopes to execute this query. The 'id' field requires one of the following scopes: ['read:project'], but your token has only been granted the: ['repo'] scopes. Please modify your token's scopes at: https://github.com/settings/tokens.";
    github.fails("projects", scope);
    let tree = show(&github, ISSUE);
    let words = "gh のログインに Projects の権限がありません。working server で `gh auth refresh -s project` を実行し、ブラウザーで許可すると、ここで見て変えられます。";
    assert_eq!(markdown(&tree, "Projects の権限").text, words);
    assert!(
        !all(&tree)
            .iter()
            .any(|p| matches!(p, Part::Picker(p) if p.tooltip.as_deref() == Some("Project に足す")))
    );

    // One that may read them, and not change them.
    let github = busy_issue();
    let (host, view) = opened(&github, ISSUE);
    github.fails("change", &scope.replace("read:project", "project"));
    let why = failed(&host, &view, &Does::Pick("Project に足す", "ほかの"));
    assert_eq!(
        why,
        "「#12 を Project「ほかの」に足す」ができませんでした：gh のログインに Projects の権限がありません。working server で gh auth refresh -s project を実行し、ブラウザーで許可してください。"
    );
}

#[test]
fn a_lock_whose_state_cannot_be_read_is_not_offered() {
    let github = busy_issue();
    github.fails("locked", "通信できません");
    let tree = show(&github, ISSUE);
    assert!(
        badge(&tree, "ロックの状態を読めませんでした")
            .tooltip
            .as_ref()
            .unwrap()
            .contains("通信できません")
    );
    assert!(
        !all(&tree)
            .iter()
            .any(|p| matches!(p, Part::Menu(m) if m.label == "会話をロックする"))
    );
}
