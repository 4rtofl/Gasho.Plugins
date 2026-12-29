// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Merging a pull request from its screen, and removing its worktree once it is merged: from there, and without asking
//! ("removeMergedMinutes", 4rtofl/Gasho.Plugins#496).

use gasho_plugin::PluginError;
use gasho_plugin::daemon::process;
use gasho_plugin::daemon::worktrees::{Changes, RemoveError, RemoveOptions, RemoveUnusedError, Removed};
use gasho_plugin::testing::Started;
use gasho_plugin::tree::MenuEntry;
use gasho_plugin::view::{NoticeTone, Session};

use super::changes::*;
use super::*;

const HEAD: &str = "abc1234000000000000000000000000000000000";
const PUSHED: &str = "def5678000000000000000000000000000000000";

// ---- the state of the merge ----

/// GitHub's answer on whether a pull request can be merged: at `HEAD`, with a clean merge by any method.
fn can_merge(github: &GitHub, repo: Value, pull: Value) {
    let own = json!({
        "isDraft": false, "mergeable": "MERGEABLE", "mergeStateStatus": "CLEAN", "canBeRebased": true,
        "headRefOid": HEAD, "baseRefName": "main", "headRef": { "name": "feat/12-test" },
        "viewerCanEnableAutoMerge": true, "viewerCanDisableAutoMerge": true, "commits": { "nodes": [] },
    });
    let all = json!({
        "mergeCommitAllowed": true, "squashMergeAllowed": true, "rebaseMergeAllowed": true, "autoMergeAllowed": true,
        "deleteBranchOnMerge": false, "viewerDefaultMergeMethod": "SQUASH", "pullRequest": merged(own, pull),
    });
    github.answers("mergeable", json!({ "data": { "repository": merged(all, repo) } }));
}

/// The checks of its last commit, each with whether it is required and how it went ("" while it runs).
fn with_checks(checks: &[(&str, bool, &str)], over: Value) -> Value {
    let checks = checks.iter().map(|(name, required, went)| {
        let status = if went.is_empty() { "IN_PROGRESS" } else { "COMPLETED" };
        json!({
            "__typename": "CheckRun", "name": name, "status": status, "conclusion": went, "isRequired": required,
            "startedAt": "2026-11-18T14:00:00Z",
        })
    });
    let contexts = json!({ "contexts": { "nodes": checks.collect::<Vec<_>>() } });
    let commits = json!({ "nodes": [{ "commit": { "statusCheckRollup": contexts } }] });
    merged(json!({ "commits": commits }), over)
}

fn at_key(tree: &WitTree, key: &str) -> Option<u32> {
    let mut every = Vec::new();
    below(tree, root(tree), &mut every);
    every
        .into_iter()
        .find(|i| tree.nodes[*i as usize].key.as_deref() == Some(key))
}

/// What the line of the merge says: its mark, and whether that has the accent; its words, with its buttons.
fn line(tree: &WitTree) -> (String, bool, String) {
    let at = at_key(tree, "merge").unwrap_or_else(|| panic!("no merge in {}", said(tree)));
    let mark = parts(tree, at).into_iter().find_map(|p| match p {
        Part::Icon(i) => Some((i.name.clone(), i.tone == Tone::Success)),
        _ => None,
    });
    let (icon, accent) = mark.expect("a mark");
    (icon, accent, said_at(tree, at))
}

/// The screen of the pull request, once GitHub has had the time to work out whether it merges.
fn opened_pull(github: &GitHub) -> (FakeHost, FakeView<ItemView>) {
    let (host, view) = opened(github, PULL);
    host.advance(Duration::from_secs(3));
    settled(&host, &view);
    (host, view)
}

fn open_pull() -> GitHub {
    let github = GitHub::default();
    github.item(pull(json!({ "headRefOid": HEAD })));
    github
}

/// What the repository and the pull request have besides, and the line: its mark, whether it has the accent, its words.
type Shown<'a> = (&'a str, Value, Value, (&'a str, bool, &'a str));

#[test]
fn the_line_of_the_merge_says_the_state_with_why_and_the_one_thing_to_do() {
    let on = |over: Value| {
        let own =
            json!({ "mergeMethod": "SQUASH", "enabledBy": { "login": "4rna-y" }, "enabledAt": "2026-11-18T14:00:00Z" });
        json!({ "autoMergeRequest": merged(own, over) })
    };
    let blocked = |over: Value| merged(json!({ "mergeStateStatus": "BLOCKED" }), over);
    let queue = |over: Value| merged(json!({ "isMergeQueueEnabled": true }), over);
    let no_auto = json!({ "autoMergeAllowed": false });
    let cases: Vec<Shown<'_>> = vec![
        (
            "it can be merged",
            json!({}),
            json!({}),
            (
                "circle-check",
                true,
                "マージできます Squash・ブランチは残す ［マージする…］",
            ),
        ),
        (
            "checks that are not required failed",
            json!({}),
            with_checks(&[("lint", false, "FAILURE"), ("docs", false, "FAILURE")], json!({})),
            (
                "circle-check",
                true,
                "マージできます 必須でないチェック lint、docs が通っていません・Squash・ブランチは残す ［マージする…］",
            ),
        ),
        (
            "it conflicts",
            json!({}),
            json!({ "mergeable": "CONFLICTING", "mergeStateStatus": "DIRTY", "canBeRebased": false }),
            ("ban", false, "マージできません main と衝突しています ［GitHub で開く］"),
        ),
        (
            "it is a draft, and more",
            json!({}),
            with_checks(
                &[("test", true, "FAILURE"), ("build", true, ""), ("lint", true, "")],
                blocked(json!({ "isDraft": true, "reviewDecision": "CHANGES_REQUESTED" })),
            ),
            (
                "ban",
                false,
                "マージできません Draft です・test が通っていません・build、lint が終わっていません・修正の依頼が出ています ［GitHub で開く］",
            ),
        ),
        (
            "it waits for its checks",
            json!({}),
            with_checks(&[("build", true, ""), ("test", true, "")], blocked(json!({}))),
            (
                "clock",
                false,
                "チェックを待っています build、test が終わると、マージできます ［自動マージを入れる］",
            ),
        ),
        (
            "it waits, and the repository has no auto-merge",
            no_auto.clone(),
            with_checks(&[("build", true, "")], blocked(json!({}))),
            (
                "clock",
                false,
                "チェックを待っています build が終わると、マージできます ［GitHub で開く］",
            ),
        ),
        (
            "it waits for a review too",
            json!({}),
            with_checks(
                &[("build", true, "")],
                blocked(json!({ "reviewDecision": "REVIEW_REQUIRED" })),
            ),
            (
                "ban",
                false,
                "マージできません build が終わっていません・承認がそろっていません ［自動マージを入れる］",
            ),
        ),
        (
            "its base went on",
            json!({}),
            json!({ "mergeStateStatus": "BEHIND" }),
            (
                "ban",
                false,
                "マージできません main より古くなっています ［自動マージを入れる］",
            ),
        ),
        (
            "a rule of its base",
            no_auto,
            blocked(json!({})),
            (
                "ban",
                false,
                "マージできません main のルールセットを満たしていません ［GitHub で開く］",
            ),
        ),
        (
            "GitHub has not worked it out",
            json!({}),
            json!({ "mergeable": "UNKNOWN", "mergeStateStatus": "UNKNOWN" }),
            (
                "circle-dashed",
                false,
                "マージできるかを確かめています GitHub がまだ確かめています。少し待って読み直してください ［読み直す］",
            ),
        ),
        (
            "the repository allows no method",
            json!({ "mergeCommitAllowed": false, "squashMergeAllowed": false, "rebaseMergeAllowed": false }),
            json!({}),
            (
                "ban",
                false,
                "マージできません この repo では、どのマージの方法も許されていません ［GitHub で開く］",
            ),
        ),
        (
            "only a rebase, which conflicts",
            json!({ "mergeCommitAllowed": false, "squashMergeAllowed": false }),
            json!({ "canBeRebased": false }),
            (
                "ban",
                false,
                "マージできません 衝突するので、Rebase で並べ直せません ［GitHub で開く］",
            ),
        ),
        (
            "a merge queue",
            json!({}),
            queue(json!({})),
            (
                "circle-check",
                true,
                "マージできます マージキューに入れると、順番が来たときに GitHub がマージします ［マージキューに入れる…］",
            ),
        ),
        (
            "a merge queue, and it waits",
            json!({}),
            with_checks(&[("build", true, "")], queue(blocked(json!({})))),
            (
                "clock",
                false,
                "チェックを待っています build が終わると、マージできます ［マージキューに入れる…］",
            ),
        ),
        (
            "it is in the merge queue",
            json!({}),
            queue(json!({ "isInMergeQueue": true })),
            (
                "list-ordered",
                false,
                "マージキューに入っています 順番が来ると、GitHub がマージします ［GitHub で開く］",
            ),
        ),
        (
            "auto-merge is on",
            json!({}),
            on(json!({})),
            (
                "zap",
                true,
                "自動マージが入っています Squash・4rna-y が 〈時刻〉 に入れました ［やめる］",
            ),
        ),
        (
            "auto-merge is on, by nobody known, and this login cannot turn it off",
            json!({}),
            merged(
                on(json!({ "enabledBy": null, "mergeMethod": "MERGE" })),
                json!({ "viewerCanDisableAutoMerge": false }),
            ),
            (
                "zap",
                true,
                "自動マージが入っています Merge commit・条件がそろうと、GitHub がマージします ［GitHub で開く］",
            ),
        ),
    ];
    for (case, repo, pull, (icon, accent, words)) in cases {
        for narrow in [true, false] {
            let github = open_pull();
            can_merge(&github, repo.clone(), pull.clone());
            let (host, view) = opened_pull(&github);
            view.change(|c| c.app.narrow = narrow);
            let tree = settled(&host, &view);
            assert_eq!(line(&tree), (icon.into(), accent, words.into()), "{case}");
            assert!(changes(&github).is_empty(), "{case}");
        }
    }
}

#[test]
fn only_an_open_pull_request_has_the_line_of_the_merge() {
    for state in ["MERGED", "CLOSED"] {
        let github = GitHub::default();
        github.item(pull(json!({ "state": state })));
        can_merge(&github, json!({}), json!({}));
        let (host, view) = opened(&github, PULL);
        assert!(at_key(&view.render(), "merge").is_none(), "{state}");
        assert_eq!(asked(&host, "mergeable"), 0, "{state}");
    }
    let github = GitHub::default();
    github.item(issue(json!({})));
    let (host, view) = opened(&github, ISSUE);
    assert!(at_key(&view.render(), "merge").is_none());
    assert_eq!(asked(&host, "mergeable"), 0);
}

#[test]
fn a_line_that_could_not_be_read_says_why_and_is_read_again() {
    let github = open_pull();
    github.fails("mergeable", "HTTP 502: Bad Gateway");
    let (host, view) = opened_pull(&github);
    let at = at_key(&view.render(), "merge").expect("the merge");
    let words = said_at(&view.render(), at);
    assert!(words.contains("HTTP 502: Bad Gateway"), "{words}");
    can_merge(&github, json!({}), json!({}));
    let before = asked(&host, "mergeable");
    let tree = done(&host, &view, &Does::Press("読み直す"));
    assert_eq!(line(&tree).0, "circle-check");
    assert_eq!(asked(&host, "mergeable"), before + 1);
}

// ---- merging ----

const MERGE: &str = "pr merge 12 --repo 4rtofl/app";

fn change(says: &str, args: &str) -> Vec<(String, String)> {
    vec![(says.into(), args.into())]
}

#[test]
fn it_merges_only_once_it_was_asked_again_the_head_it_was_asked_of() {
    let github = open_pull();
    can_merge(&github, json!({}), json!({}));
    let (host, view) = opened_pull(&github);
    let ask = Does::Press("マージする…");
    let asked = done(&host, &view, &ask);
    let question = "Squash でマージしますか？ ここでは元に戻せません ［やめる］ ［マージする］";
    assert_eq!(line(&asked), ("git-merge".into(), true, question.into()));
    // Declined.
    let tree = done(&host, &view, &Does::Press("やめる"));
    assert_eq!(line(&tree).0, "circle-check");
    assert!(changes(&github).is_empty());

    done(&host, &view, &ask);
    let sent = event(&host, &view, &Does::Press("マージする"));
    host.answers_after(Duration::from_secs(1));
    let running = view.start(sent.clone());
    let button = pressable(&view.render(), "マージしています…").clone();
    assert!(button.busy);
    // A second press of the same.
    view.handle(sent).unwrap();
    host.advance(Duration::from_secs(2));
    assert_eq!(running.take(), Some(Ok(())));
    let says = "#12 を Squash でマージする";
    let args = format!("{MERGE} --squash --match-head-commit={HEAD}");
    assert_eq!(changes(&github), change(says, &args));
    let (words, tone, _, action) = notices(&view).last().unwrap().clone();
    assert_eq!((&*words, tone), ("マージしました", NoticeTone::Success));
    assert_eq!(action, None);
}

#[test]
fn the_menu_has_the_methods_and_whether_the_branch_goes() {
    let github = open_pull();
    can_merge(&github, json!({}), json!({}));
    let (host, view) = opened_pull(&github);
    const MENU: &str = "マージの方法を選ぶ";
    let entries = |tree: &WitTree| {
        let menu = menu(tree, MENU);
        let items = menu.entries.iter().filter_map(|e| match e {
            MenuEntry::Item(i) => Some((
                i.label.clone(),
                i.hint.clone().unwrap(),
                i.checked == Some(true),
                i.disabled,
            )),
            _ => None,
        });
        items.collect::<Vec<_>>()
    };
    let entry = |label: &str, hint: &str, checked, disabled| (label.to_owned(), hint.to_owned(), checked, disabled);
    let [merge, squash, rebase] = [
        ("Merge commit", "コミットをそのまま残し、マージのコミットを足す"),
        ("Squash", "コミットを 1 つにまとめる"),
        ("Rebase", "コミットを base の上に並べ直す"),
    ];
    let branch = "マージしたらブランチを消す";
    assert_eq!(
        entries(&view.render()),
        [
            entry(merge.0, merge.1, false, false),
            entry(squash.0, squash.1, true, false),
            entry(rebase.0, rebase.1, false, false),
            entry(branch, "feat/12-test", false, false),
        ]
    );
    done(&host, &view, &Does::Menu(MENU, "Rebase"));
    let tree = done(&host, &view, &Does::Menu(MENU, branch));
    assert!(line(&tree).2.contains("Rebase・マージしたらブランチを消す"));
    assert_eq!(entries(&tree)[2..].iter().filter(|e| e.2).count(), 2);
    let tree = done(&host, &view, &Does::Press("マージする…"));
    let why = "Rebase でマージしますか？ feat/12-test も消します・ここでは元に戻せません";
    assert!(line(&tree).2.starts_with(why), "{}", line(&tree).2);
    done(&host, &view, &Does::Press("マージする"));
    let args = format!("{MERGE} --rebase --delete-branch --match-head-commit={HEAD}");
    let says = "#12 を Rebase でマージする（feat/12-test を消す）";
    assert_eq!(changes(&github), change(says, &args));
    assert_eq!(last_words(&view), "マージして、feat/12-test を消しました");

    // GitHub deletes it by itself.
    can_merge(&github, json!({ "deleteBranchOnMerge": true }), json!({}));
    let (host, view) = opened_pull(&github);
    let tree = view.render();
    let words = "Squash・マージしたら GitHub がブランチを消す（repo の設定）";
    assert!(line(&tree).2.contains(words));
    let own = entry("マージしたらブランチを消す（repo の設定）", "feat/12-test", true, true);
    assert_eq!(entries(&tree)[3], own);
    let tree = done(&host, &view, &Does::Press("マージする…"));
    assert!(line(&tree).2.contains("マージしますか？ ここでは元に戻せません"));

    // The method GitHub offers first would conflict.
    let rebase_first = json!({ "viewerDefaultMergeMethod": "REBASE" });
    can_merge(&github, rebase_first, json!({ "canBeRebased": false }));
    let (_host, view) = opened_pull(&github);
    let tree = view.render();
    assert!(line(&tree).2.contains("Merge commit・ブランチは残す"));
    assert_eq!(
        entries(&tree)[2],
        entry("Rebase", "衝突するので、並べ直せません", false, true)
    );

    // A fork's pull request, with one method: nothing to choose.
    let only = json!({ "mergeCommitAllowed": false, "rebaseMergeAllowed": false });
    can_merge(&github, only, json!({ "isCrossRepository": true }));
    let (_host, view) = opened_pull(&github);
    let tree = view.render();
    assert_eq!(line(&tree).2, "マージできます Squash ［マージする…］");
    let at = at_key(&tree, "merge").unwrap();
    assert!(!parts(&tree, at).iter().any(|p| matches!(p, Part::Menu(_))));
}

#[test]
fn a_push_after_the_question_has_it_asked_again() {
    let github = open_pull();
    can_merge(&github, json!({}), json!({}));
    let (host, view) = opened_pull(&github);
    done(&host, &view, &Does::Press("マージする…"));
    let yes = event(&host, &view, &Does::Press("マージする"));
    can_merge(&github, json!({}), json!({ "headRefOid": PUSHED }));
    let tree = press(&host, &view, "reload");
    let words = "確認のあとに、head のブランチに push がありました abc1234 → def5678・中身を確かめてから、もう一度確認してください ［やめる］ ［もう一度確認する］";
    assert_eq!(line(&tree), ("triangle-alert".into(), false, words.into()));
    // The press on the question that was there before.
    view.handle(yes).unwrap();
    settled(&host, &view);
    assert!(changes(&github).is_empty());

    let tree = done(&host, &view, &Does::Press("もう一度確認する"));
    assert_eq!(line(&tree).0, "git-merge");
    done(&host, &view, &Does::Press("マージする"));
    let args = format!("{MERGE} --squash --match-head-commit={PUSHED}");
    assert_eq!(changes(&github), change("#12 を Squash でマージする", &args));
}

/// Another pull request, of the same worktree.
fn to_15(view: &FakeView<ItemView>) {
    view.change(|c| c.params = vec![("kind".into(), "pulls".into()), ("number".into(), "15".into())]);
}

#[test]
fn a_merge_asked_of_the_pull_request_that_showed_before_does_not_merge_the_one_that_shows_now() {
    let github = open_pull();
    can_merge(&github, json!({}), json!({}));
    let (host, view) = opened_pull(&github);
    done(&host, &view, &Does::Press("マージする…"));
    let yes = event(&host, &view, &Does::Press("マージする"));
    github.item(pull(json!({ "number": 15 })));
    to_15(&view);
    settled(&host, &view);
    // Of the other one, asked too.
    done(&host, &view, &Does::Press("マージする…"));
    let why = words(view.handle(yes).unwrap_err());
    assert_eq!(why, "画面が別の番号に変わったので、何も送っていません。");
    settled(&host, &view);
    assert!(changes(&github).is_empty());
}

/// Merges, which fails: what the message says. The button is gone as it is sent, and an app drops the error of a button
/// that is gone with the next drawing.
fn not_merged(host: &FakeHost, view: &FakeView<ItemView>) -> String {
    done(host, view, &Does::Press("マージする"));
    let (why, tone, detail, action) = notices(view).pop().unwrap();
    assert_eq!((tone, detail, action), (NoticeTone::Error, None, None));
    why
}

#[test]
fn a_push_that_github_knows_of_first_merges_nothing_and_says_so() {
    let github = open_pull();
    can_merge(&github, json!({}), json!({}));
    let (host, view) = opened_pull(&github);
    done(&host, &view, &Does::Press("マージする…"));
    github.fails(
        "change",
        "GraphQL: Head branch was modified. Review and try the merge again.",
    );
    let before = asked(&host, "mergeable");
    let why = not_merged(&host, &view);
    let says = "「#12 を Squash でマージする」ができませんでした：画面で読んだあとに、head のブランチに push がありました。読み直して、中身を確かめてからマージしてください。";
    assert_eq!(why, says);
    assert!(asked(&host, "mergeable") > before);
}

#[test]
fn a_merge_whose_gh_was_stopped_may_have_been_made_and_its_state_is_read_again() {
    let github = open_pull();
    can_merge(&github, json!({}), json!({}));
    let (host, view) = opened_pull(&github);
    done(&host, &view, &Does::Press("マージする…"));
    github.stops("change");
    let before = asked(&host, "mergeable");
    let why = not_merged(&host, &view);
    assert_eq!(why, may_be_made("#12 を Squash でマージする"));
    assert!(asked(&host, "mergeable") > before);
}

#[test]
fn auto_merge_is_turned_on_and_off_and_each_is_put_back() {
    let waits = with_checks(&[("build", true, "")], json!({ "mergeStateStatus": "BLOCKED" }));
    let on = json!({ "autoMergeRequest": { "mergeMethod": "SQUASH" } });
    let (auto, off) = (format!("{MERGE} --auto --squash"), format!("{MERGE} --disable-auto"));
    let auto_of_head = format!("{auto} --match-head-commit={HEAD}");
    let make = |pull: Value| {
        move || {
            let github = open_pull();
            can_merge(&github, json!({}), pull.clone());
            github
        }
    };
    each_is_made_once_and_put_back(
        make(waits),
        PULL,
        &[(
            Does::Press("自動マージを入れる"),
            ("#12 の自動マージを入れる（Squash）", &auto_of_head),
            "自動マージを入れました。条件がそろうと、GitHub がマージします",
            Some(("#12 の自動マージをやめる", &off)),
        )],
    );
    each_is_made_once_and_put_back(
        make(on),
        PULL,
        &[(
            Does::Press("自動マージをやめる"),
            ("#12 の自動マージをやめる", &off),
            "自動マージをやめました",
            Some(("#12 の自動マージを入れ直す", &auto)),
        )],
    );
}

#[test]
fn one_that_still_waits_is_put_in_the_merge_queue_and_its_branch_stays() {
    let github = open_pull();
    let queue = json!({ "mergeStateStatus": "BLOCKED", "isMergeQueueEnabled": true });
    can_merge(&github, json!({}), with_checks(&[("build", true, "")], queue));
    let (host, view) = opened_pull(&github);
    let tree = done(&host, &view, &Does::Press("マージキューに入れる…"));
    let question = "マージキューに入れますか？ ここでは元に戻せません ［やめる］ ［マージキューに入れる］";
    assert_eq!(line(&tree).2, question);
    done(&host, &view, &Does::Press("マージキューに入れる"));
    let args = format!("{MERGE} --squash --match-head-commit={HEAD}");
    assert_eq!(changes(&github), change("#12 をマージキューに入れる", &args));
    assert_eq!(last_words(&view), "マージキューに入れました");
}

// ---- the worktree of a merged one ----

const PATH: &str = "/work/app-feat";
const REPO_DIR: &str = "/work/app";

fn merged_worktree() -> Worktree {
    Worktree {
        path: PATH.into(),
        repo: Some(REPO_DIR.into()),
        branch: Some("feat/12-test".into()),
        ..worktree()
    }
}

fn session(id: &str, cwd: &str, name: Option<&str>, title: Option<&str>) -> Session {
    Session {
        id: id.into(),
        machine: "m1".into(),
        cwd: cwd.into(),
        name: name.map(Into::into),
        title: title.map(Into::into),
        status: "idle".into(),
        ..Session::default()
    }
}

/// GitHub with the pull request of the worktree's branch merged.
fn merged_pull() -> GitHub {
    let github = GitHub::default();
    github.item(pull(json!({ "state": "MERGED", "headRefOid": HEAD })));
    let tab = tab_item("PullRequest", 12, "足す", "MERGED", json!({ "headRefOid": HEAD }));
    github.answers(
        "items",
        json!({ "data": { "repository": { "pulls": { "nodes": [tab] } } } }),
    );
    github
}

/// A host whose git has the worktree at `head`.
fn host_with(github: &GitHub, head: &str) -> FakeHost {
    host_listing(github, &[(REPO_DIR, PUSHED, "main"), (PATH, head, "feat/12-test")])
}

/// A host whose git has these worktrees: the folder, the commit and the branch of each.
fn host_listing(github: &GitHub, worktrees: &[(&str, &str, &str)]) -> FakeHost {
    let host = host(github);
    let of = |(path, head, branch): &(&str, &str, &str)| {
        format!("worktree {path}\nHEAD {head}\nbranch refs/heads/{branch}\n\n")
    };
    let listed: String = worktrees.iter().map(of).collect();
    host.machine("m1", "作業機").folders(&[REPO_DIR]).on_run(move |_| {
        Ok(process::Output {
            stdout: listed.clone(),
            stderr: String::new(),
        })
    });
    host
}

fn opened_in(host: &FakeHost, worktree: Worktree, params: &[(&str, &str)]) -> FakeView<ItemView> {
    let context = ViewContext {
        worktree: Some(worktree),
        ..at(params)
    };
    let view = host.view(context);
    settled(host, &view);
    view
}

fn merged_words(tree: &WitTree) -> Option<String> {
    at_key(tree, "merged").map(|at| said_at(tree, at))
}

const REMOVE: &str = "worktree とセッションを削除…";

#[test]
fn only_the_worktree_of_the_merged_head_offers_the_removal() {
    let github = merged_pull();
    let shows = |head: &str, worktree: Worktree, params: &[(&str, &str)]| {
        let host = host_with(&github, head);
        merged_words(&opened_in(&host, worktree, params).render())
    };
    let words = "マージ済み この Pull request はマージされました。feat/12-test の worktree が要らなければ、中のセッションと一緒に削除できます。 ［worktree とセッションを削除…］";
    assert_eq!(shows(HEAD, merged_worktree(), PULL).as_deref(), Some(words));
    // Merged before from a branch of the same name.
    assert_eq!(shows(PUSHED, merged_worktree(), PULL), None);
    let other_branch = Worktree {
        branch: Some("feat/13".into()),
        ..merged_worktree()
    };
    assert_eq!(shows(HEAD, other_branch, PULL), None);
    let main = Worktree {
        repo: Some(format!("{PATH}/")),
        ..merged_worktree()
    };
    assert_eq!(shows(HEAD, main, PULL), None);
    let no_repo = Worktree {
        repo: None,
        ..merged_worktree()
    };
    assert_eq!(shows(HEAD, no_repo, PULL), None);
    // Another repository's of that number.
    let other = [("kind", "pulls"), ("ref", "4rtofl/other#12")];
    assert_eq!(shows(HEAD, merged_worktree(), &other), None);
    github.item(pull(json!({ "state": "CLOSED", "headRefOid": HEAD })));
    assert_eq!(shows(HEAD, merged_worktree(), PULL), None);
}

fn dialog(tree: &WitTree) -> Option<String> {
    let mut every = Vec::new();
    below(tree, root(tree), &mut every);
    let of = |i: &u32| match &tree.nodes[*i as usize].part {
        Part::Dialog(d) => Some(format!("{}：{}", d.title, said_at(tree, *i))),
        _ => None,
    };
    every.iter().find_map(of)
}

fn went(_: &gasho_plugin::daemon::worktrees::RemoveCall) -> Result<Removed, RemoveError> {
    Ok(Removed {
        sessions: vec!["s1".into()],
        warning: None,
    })
}

#[test]
fn the_dialog_says_what_goes_and_removes_it() {
    let github = merged_pull();
    let host = host_with(&github, HEAD);
    host.sessions(&[
        session("s1", PATH, Some("実装"), Some("題")),
        session("s2", "/work/app-feat/web", None, Some("画面を直す")),
        session("0123456789", "/work/app-feat/", None, None),
        session("s4", "/work/app-feature", Some("よその"), None),
    ]);
    let view = opened_in(&host, merged_worktree(), PULL);
    let tree = done(&host, &view, &Does::Press(REMOVE));
    let words = dialog(&tree).expect("the dialog");
    let all = "worktree とセッションを削除：フォルダー /work/app-feat ブランチ feat/12-test working server 作業機 一緒に終わるセッション（3） 実装 画面を直す 01234567 ［やめる］ ［削除する］";
    assert_eq!(words, all);
    assert!(host.removed_worktrees().is_empty());

    // Closed, and opened again.
    let tree = done(&host, &view, &Does::Press("やめる"));
    assert_eq!(dialog(&tree), None);
    done(&host, &view, &Does::Press(REMOVE));
    host.on_remove_worktree(went);
    host.answers_after(Duration::from_secs(5));
    let removing = view.start(event(&host, &view, &Does::Press("削除する")));
    let tree = view.render();
    assert!(pressable(&tree, "削除しています…").busy);
    assert!(pressable(&tree, "やめる").disabled);
    host.advance(Duration::from_secs(5));
    assert_eq!(removing.take(), Some(Ok(())));
    let options = RemoveOptions {
        branch: Some("feat/12-test".into()),
        force: false,
        pushed: vec![HEAD.into()],
    };
    let removed = host.removed_worktrees();
    assert_eq!(removed.len(), 1);
    assert_eq!((&*removed[0].path, &removed[0].options), (PATH, &options));
    let last = view.screen_actions().pop();
    assert_eq!(last, Some(ScreenAction::OpenGasho("home".into())));
}

#[test]
fn a_removal_asked_on_another_screen_or_of_another_worktree_removes_nothing() {
    let github = merged_pull();
    let host = host_with(&github, HEAD);
    host.on_remove_worktree(went);
    let view = opened_in(&host, merged_worktree(), PULL);
    done(&host, &view, &Does::Press(REMOVE));
    let yes = event(&host, &view, &Does::Press("削除する"));
    let of_other = tree::action(yes.action.replace(PATH, "/work/other"));
    let why = words(view.handle(of_other).unwrap_err());
    assert_eq!(why, "画面が別の worktree に変わったので、何も消していません。");
    to_15(&view);
    view.handle(yes).unwrap_err();
    host.run_tasks();
    assert!(host.removed_worktrees().is_empty());
}

/// Presses what removes the worktree, whose handler waits for its end.
fn removed(host: &FakeHost, view: &FakeView<ItemView>, button: &str) -> WitTree {
    let removing = view.start(event(host, view, &Does::Press(button)));
    host.run_tasks();
    assert_eq!(removing.take(), Some(Ok(())));
    settled(host, view)
}

/// Two screens of the worktree. The changes in it were counted on the first, and the second asks too.
fn two_screens() -> (FakeHost, FakeView<ItemView>, FakeView<ItemView>) {
    let host = host_with(&merged_pull(), HEAD);
    host.on_remove_worktree(|call| match call.options.force {
        false => Err(RemoveError::HasChanges(Changes {
            uncommitted: 2,
            unpushed: 0,
        })),
        true => went(call),
    });
    let first = opened_in(&host, merged_worktree(), PULL);
    let second = opened_in(&host, merged_worktree(), PULL);
    done(&host, &first, &Does::Press(REMOVE));
    removed(&host, &first, "削除する");
    done(&host, &second, &Does::Press(REMOVE));
    (host, first, second)
}

#[test]
fn what_a_screen_was_told_of_a_removal_stays_there_while_another_screen_asks_and_closes() {
    let (host, first, second) = two_screens();
    let words = |view: &FakeView<ItemView>| dialog(&view.render()).unwrap();
    // The second was not told of the changes: its button does not throw them away.
    assert!(words(&second).contains("［削除する］"), "{}", words(&second));
    assert!(words(&first).contains("［変更を捨てて削除］"), "{}", words(&first));
    done(&host, &second, &Does::Press("やめる"));
    assert!(words(&first).contains("未コミットの変更が 2 件あります。"));
    removed(&host, &first, "変更を捨てて削除");
    let forced: Vec<bool> = host.removed_worktrees().iter().map(|c| c.options.force).collect();
    assert_eq!(forced, [false, true]);
}

#[test]
fn a_removal_that_is_not_what_the_screen_asks_now_says_so() {
    let (host, first, second) = two_screens();
    // Pressed before what came of it was drawn.
    let plain = event(&host, &second, &Does::Press("削除する"));
    let forced = event(&host, &first, &Does::Press("変更を捨てて削除"));
    let changed = "確かめる中身が変わったので、何も消していません。もう一度確かめてください。";
    assert_eq!(words(first.handle(plain.clone()).unwrap_err()), changed);
    assert_eq!(words(second.handle(forced.clone()).unwrap_err()), changed);
    done(&host, &first, &Does::Press("やめる"));
    assert_eq!(words(first.handle(forced.clone()).unwrap_err()), changed);
    assert_eq!(host.removed_worktrees().len(), 1);

    // While another screen removes it.
    done(&host, &first, &Does::Press(REMOVE));
    removed(&host, &first, "削除する");
    host.answers_after(Duration::from_secs(5));
    let removing = first.start(event(&host, &first, &Does::Press("変更を捨てて削除")));
    let other = "ほかの画面が、この worktree を削除しています。";
    assert_eq!(words(second.handle(plain).unwrap_err()), other);
    // The same press twice is one removal.
    first.handle(forced).unwrap();
    assert!(pressable(&second.render(), "削除しています…").busy);
    host.advance(Duration::from_secs(6));
    assert_eq!(removing.take(), Some(Ok(())));
    assert_eq!(host.removed_worktrees().len(), 3);
}

/// The worktree is being removed, which takes `seconds`: what its handler gives.
fn removing(seconds: u64) -> (FakeHost, FakeView<ItemView>, Started<Result<(), PluginError>>) {
    let host = host_with(&merged_pull(), HEAD);
    host.on_remove_worktree(went);
    let view = opened_in(&host, merged_worktree(), PULL);
    done(&host, &view, &Does::Press(REMOVE));
    host.answers_after(Duration::from_secs(seconds));
    let removing = view.start(event(&host, &view, &Does::Press("削除する")));
    (host, view, removing)
}

const HOME: &str = "home";

fn goes_home(actions: &[ScreenAction]) -> bool {
    actions.contains(&ScreenAction::OpenGasho(HOME.into()))
}

#[test]
fn the_handler_goes_home_also_when_the_app_closed_the_view_of_the_worktree_first() {
    let (host, view, removing) = removing(5);
    let instance = view.instance().to_owned();
    drop(view);
    host.advance(Duration::from_secs(6));
    assert_eq!(removing.take(), Some(Ok(())));
    assert!(goes_home(&host.screen_actions_of(&instance)));
}

#[test]
fn the_screen_goes_home_when_gasho_forgot_the_worktree_but_not_from_another_one() {
    for (then, goes) in [(None, true), (Some("/work/other"), false)] {
        let (host, view, removing) = removing(5);
        view.change(|c| {
            c.worktree = then.map(|path| Worktree {
                path: path.into(),
                ..merged_worktree()
            });
        });
        host.advance(Duration::from_secs(6));
        assert_eq!(removing.take(), Some(Ok(())));
        assert_eq!(goes_home(&view.screen_actions()), goes, "{then:?}");
    }
}

#[test]
fn a_removal_longer_than_a_handler_may_take_goes_on_and_goes_home_by_itself() {
    let (host, view, removing) = removing(70);
    host.advance(Duration::from_secs(51));
    assert_eq!(removing.take(), Some(Ok(())));
    assert!(!goes_home(&view.screen_actions()));
    assert!(pressable(&view.render(), "削除しています…").busy);
    host.advance(Duration::from_secs(20));
    assert_eq!(host.removed_worktrees().len(), 1);
    assert!(goes_home(&view.screen_actions()));
}

#[test]
fn what_would_be_lost_is_counted_and_only_a_second_press_removes_it() {
    let github = merged_pull();
    let host = host_with(&github, HEAD);
    host.on_remove_worktree(|call| match call.options.force {
        false => Err(RemoveError::HasChanges(Changes {
            uncommitted: 2,
            unpushed: 1,
        })),
        true => Err(RemoveError::Failed("git が答えません。".into())),
    });
    let view = opened_in(&host, merged_worktree(), PULL);
    let tree = done(&host, &view, &Does::Press(REMOVE));
    assert!(
        dialog(&tree)
            .unwrap()
            .contains("この worktree にセッションはありません。")
    );
    let branch = "ローカルのブランチ feat/12-test も消す";
    let checkbox = |tree: &WitTree| {
        let found = all(tree).into_iter().find_map(|p| match p {
            Part::Checkbox(c) if c.label == branch => Some(c.clone()),
            _ => None,
        });
        found.expect("the checkbox")
    };
    let of = checkbox(&tree);
    assert!(of.checked);
    does(&host, &view, &of.on_change.unwrap(), None, EventValue::Flag(false));
    let tree = removed(&host, &view, "削除する");
    let words = dialog(&tree).unwrap();
    assert_in_order(
        &words,
        &[
            "未コミットの変更が 2 件と、push していない commit が 1 件あります。",
            "削除すると、これらは失われます。それでも消すなら「変更を捨てて削除」を押してください。",
            "［やめる］ ［変更を捨てて削除］",
        ],
    );
    assert!(checkbox(&tree).disabled && !checkbox(&tree).checked);
    assert!(!words.contains("［削除する］"));
    let tree = removed(&host, &view, "変更を捨てて削除");
    let words = dialog(&tree).unwrap();
    assert!(
        words.contains("git が答えません。") && words.contains("［削除する］"),
        "{words}"
    );
    let asked: Vec<_> = host
        .removed_worktrees()
        .into_iter()
        .map(|c| (c.options.branch, c.options.force))
        .collect();
    assert_eq!(asked, [(None, false), (None, true)]);
    // Nothing of it stays once the dialog was closed.
    done(&host, &view, &Does::Press("やめる"));
    let tree = done(&host, &view, &Does::Press(REMOVE));
    assert!(!dialog(&tree).unwrap().contains("git が答えません。"));
    assert!(checkbox(&tree).checked);
}

// ---- without asking ----

const MINUTE: Duration = Duration::from_secs(60);

fn minutes(host: &FakeHost, n: u32) {
    (0..n).for_each(|_| host.advance(MINUTE));
}

/// The folders it asked to remove, once each time.
fn unused(host: &FakeHost) -> usize {
    host.removed_unused_worktrees().len()
}

/// A host that shows the worktree of the merged pull request now, with the setting at `after` minutes. Nobody shows it
/// from then on, and what is asked of the tabs is asked again only by the test.
fn shown_once(github: &GitHub, after: u32) -> FakeHost {
    let host = host_with(github, HEAD);
    host.settings(json!({ "removeMergedMinutes": after, "refreshSeconds": 0 }));
    tabs(&host, &merged_worktree());
    host
}

fn kept(host: &FakeHost) -> Value {
    let file = std::fs::read_to_string(format!("{}/worktrees.json", host.data_dir())).unwrap();
    serde_json::from_str::<Value>(&file).unwrap()["worktrees"][PATH].clone()
}

#[test]
fn nothing_is_removed_without_asking_while_the_setting_is_0() {
    let github = merged_pull();
    let host = shown_once(&github, 0);
    let _run = host.start(GitHubImplement::run());
    minutes(&host, 90);
    assert_eq!(unused(&host), 0);
    // It counts from the next round.
    host.settings(json!({ "removeMergedMinutes": 30, "refreshSeconds": 0 }));
    minutes(&host, 2);
    assert_eq!(unused(&host), 1);
}

#[test]
fn a_merged_worktree_that_nobody_used_for_the_time_set_goes_though_no_screen_is_open() {
    let github = merged_pull();
    let host = shown_once(&github, 30);
    host.on_remove_unused_worktree(|_| {
        Ok(Removed {
            sessions: Vec::new(),
            warning: None,
        })
    });
    let _run = host.start(GitHubImplement::run());
    minutes(&host, 29);
    assert_eq!(unused(&host), 0);
    minutes(&host, 3);
    let removed = host.removed_unused_worktrees();
    assert_eq!(removed.len(), 1);
    let options = RemoveOptions {
        branch: Some("feat/12-test".into()),
        force: false,
        pushed: vec![HEAD.into()],
    };
    assert_eq!((&*removed[0].path, &removed[0].options), (PATH, &options));
    assert_eq!(removed[0].unused_for, 30 * MINUTE);
    // Nothing of it is kept.
    assert_eq!(kept(&host), Value::Null);
    minutes(&host, 10);
    assert_eq!(unused(&host), 1);
}

#[test]
fn one_that_is_on_a_screen_stays_however_long_ago_it_was_opened() {
    let github = merged_pull();
    let host = shown_once(&github, 5);
    let _run = host.start(GitHubImplement::run());
    let ask = || GitHubImplement::contributions("worktree-tabs".into(), None, Some(merged_worktree()));
    // An app that shows it asks for its tabs again whenever the plugin has the apps do so.
    let mut asked = host.refreshes();
    for _ in 0..60 * 20 {
        host.advance(Duration::from_secs(1));
        if host.refreshes() > asked {
            asked = host.refreshes();
            ask();
        }
    }
    assert_eq!(unused(&host), 0);
    // Then it is left.
    minutes(&host, 7);
    assert_eq!(unused(&host), 1);
}

#[test]
fn one_that_is_used_or_has_changes_stays_and_its_screen_says_why() {
    let github = merged_pull();
    let host = shown_once(&github, 5);
    let answer = Rc::new(RefCell::new(RemoveUnusedError::InUse(
        "セッション「実装」が作業中です。".into(),
    )));
    let given = answer.clone();
    host.on_remove_unused_worktree(move |_| Err(given.borrow().clone()));
    let _run = host.start(GitHubImplement::run());
    minutes(&host, 7);
    let asked = unused(&host);
    assert!(asked > 0);
    // What is used now may not be later: it is tried each round.
    minutes(&host, 3);
    assert!(unused(&host) > asked + 1);
    let says = |host: &FakeHost| {
        let view = opened_in(host, merged_worktree(), PULL);
        merged_words(&view.render()).expect("the worktree can be removed")
    };
    let words = says(&host);
    let why = "自動では削除しませんでした：セッション「実装」が作業中です。";
    assert!(words.contains(why), "{words}");

    // It was looked at just now: the time set goes by again.
    let changes = Changes {
        uncommitted: 0,
        unpushed: 1,
    };
    *answer.borrow_mut() = RemoveUnusedError::HasChanges(changes);
    let before = unused(&host);
    minutes(&host, 7);
    assert_eq!(unused(&host), before + 1);
    // Not again, until someone uses it.
    minutes(&host, 20);
    assert_eq!(unused(&host), before + 1);
    let problem = "push していない commit が 1 件あります。";
    assert_eq!(kept(&host)["notRemoved"]["problem"], problem);
    let used = Session {
        last_activity_at: Some(gasho_plugin::time::now()),
        ..session("s1", PATH, None, None)
    };
    host.sessions(&[used]);
    *answer.borrow_mut() = RemoveUnusedError::Failed("消せませんでした。".into());
    minutes(&host, 7);
    assert_eq!(unused(&host), before + 2);
    let words = says(&host);
    assert!(
        words.contains("自動では削除しませんでした：消せませんでした。"),
        "{words}"
    );
}

#[test]
fn a_review_worktree_the_main_one_and_one_not_merged_stay() {
    let github = merged_pull();
    const REVIEW: &str = "/work/review-app-12";
    // All of them have the merged commit of the branch checked out: only what they are keeps the first two.
    let all = [REVIEW, REPO_DIR, PATH];
    let first = host_listing(&github, &all.map(|path| (path, HEAD, "feat/12-test")));
    first.settings(json!({ "removeMergedMinutes": 1, "refreshSeconds": 0 }));
    for path in all {
        let worktree = Worktree {
            path: path.into(),
            ..merged_worktree()
        };
        tabs(&first, &worktree);
    }
    let run = first.start(GitHubImplement::run());
    minutes(&first, 10);
    let removed = first.removed_unused_worktrees();
    assert!(
        !removed.is_empty() && removed.iter().all(|r| r.path == PATH),
        "{removed:?}"
    );
    drop(run);

    let open = tab_item("PullRequest", 12, "足す", "OPEN", json!({ "headRefOid": HEAD }));
    let github = GitHub::default();
    github.answers(
        "items",
        json!({ "data": { "repository": { "pulls": { "nodes": [open] } } } }),
    );
    let host = shown_once(&github, 1);
    let _run = host.start(GitHubImplement::run());
    minutes(&host, 10);
    assert_eq!(unused(&host), 0);
}

#[test]
fn what_an_earlier_version_kept_of_the_worktrees_goes_on() {
    let github = merged_pull();
    let host = host_with(&github, HEAD);
    host.settings(json!({ "removeMergedMinutes": 30, "refreshSeconds": 0 }));
    let now = gasho_plugin::time::now();
    let hour = 60 * 60_000;
    let of = |problem: Value| {
        let own = json!({ "repo": REPO, "branch": "feat/12-test", "repoDir": REPO_DIR, "seenAt": now - hour });
        json!({ "worktrees": { PATH: merged(own, problem) } }).to_string()
    };
    let not_removed = json!({ "notRemoved": { "problem": "未コミットの変更が 1 件あります。", "at": now - hour / 2 } });
    std::fs::create_dir_all(host.data_dir()).unwrap();
    std::fs::write(format!("{}/worktrees.json", host.data_dir()), of(not_removed)).unwrap();
    let _run = host.start(GitHubImplement::run());
    minutes(&host, 5);
    // Not used since it was not removed.
    assert_eq!(unused(&host), 0);
    let view = opened_in(&host, merged_worktree(), PULL);
    let words = merged_words(&view.render()).unwrap();
    let why = "自動では削除しませんでした：未コミットの変更が 1 件あります。";
    assert!(words.contains(why), "{words}");
}
