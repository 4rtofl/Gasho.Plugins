// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the buttons of a pull request do: what they ask of the daemon part, in which order, what the person is asked in
// between, and what the notices say.

use gasho_plugin::hub::HubPlugin;
use gasho_plugin::testing::FakeHost;
use gasho_plugin::tree::{Press, WitTree, action};
use gasho_plugin_github_review::hub::Hub;
use serde_json::{Value, json};

use crate::desk::{DIR, Desk, SHA, Shows, apart, placed, pr, server, session, url, verdict, with};
use crate::drawn::all;

const TRUST: &str = "このフォルダーを信頼しますか";
const FORK: &str = "fork のコードでセッションを起動しますか";
const REMOVE: &str = "worktree を片付けますか";
const MERGE: &str = "Agent にマージを頼みますか";

/// What names #7 in a call, with `more`.
fn seven(more: Value) -> Value {
    with(json!({ "repo": "4rtofl/app", "number": 7, "url": url(7) }), more)
}

fn mergeable(over: Value) -> Value {
    placed(with(verdict("mergeable"), over))
}

fn ran(host: &FakeHost, summary: &str) -> bool {
    host.operations().iter().any(|o| o == summary)
}

// ---- worktree を作る ----

#[test]
fn a_worktree_is_made_and_a_session_started_there_with_the_template_while_the_page_stays() {
    let d = Desk::new(vec![pr(7)]);
    let page = d.page();
    page.press("速く 見る");
    // Only what is on the screen, and the words of the template as the setting has them: the daemon part fills them in.
    assert_eq!(d.methods(), ["create", "start", "review"]);
    assert_eq!(d.calls("create"), [seven(json!({}))]);
    assert_eq!(d.calls("start"), [seven(json!({}))]);
    let review = seven(json!({ "sessionId": "new", "template": "速く" }));
    assert_eq!(d.calls("review"), [review]);
    let text = "#7 のセッションを起動し、「速く 見る」を送りました。";
    assert_eq!(page.notices(), [(text.into(), false, Some("セッションを開く".into()))]);
    assert_eq!(page.opened(), [""; 0]);
    page.press_notice();
    assert_eq!(page.opened(), ["new"]);
    assert!(ran(&d.host, "4rtofl/app#7 のレビュー用の worktree を作る"));
    // The lists are read again.
    assert!(d.calls("list").len() > 1);
}

#[test]
fn with_nothing_to_send_the_session_is_only_started() {
    let d = Desk::new(vec![pr(7)]);
    let page = d.page();
    d.gives(
        "create",
        json!({ "path": DIR, "created": true, "note": "ブランチが使われているので、detached HEAD にしました。" }),
    );
    page.press("何も送らない");
    assert_eq!(d.methods(), ["create", "start"]);
    assert_eq!(
        page.said(),
        "#7 のセッションを起動しました。 ブランチが使われているので、detached HEAD にしました。"
    );
}

#[test]
fn a_worktree_there_already_takes_the_session_used_last_and_sends_nothing() {
    let d = Desk::new(vec![pr(7)]);
    let page = d.page();
    d.gives("create", json!({ "path": DIR, "created": false }));
    let mut later = session("later");
    later.last_activity_at = Some(5);
    d.sessions(&[session("before"), later]);
    page.press("レビュー");
    assert_eq!(d.methods(), ["create"]);
    assert_eq!(
        page.said(),
        "#7 のレビュー用の worktree はもうありました（review-app-7）。"
    );
    page.press_notice();
    assert_eq!(page.opened(), ["later"]);

    d.sessions(&[]);
    page.press("レビュー");
    assert_eq!(d.methods()[1..], ["create", "start"]);
    page.press_notice();
    assert_eq!(page.opened(), ["later", "new"]);
}

#[test]
fn what_goes_wrong_is_said_and_the_buttons_come_back() {
    let d = Desk::new(vec![pr(7)]);
    let page = d.page();
    d.fails("create", "作れません");
    page.press("レビュー");
    assert_eq!(page.notices(), [("作れません".into(), true, None)]);
    assert_eq!(d.methods(), ["create"]);

    d.gives(
        "create",
        json!({ "path": DIR, "created": true, "note": "別の名前にしました。" }),
    );
    d.fails("start", "起動できません");
    page.press("レビュー");
    let said: Vec<String> = page.notices().into_iter().map(|n| n.0).collect();
    let note = "#7 のレビュー用の worktree を作りましたが、セッションを起動しませんでした。 別の名前にしました。";
    assert_eq!(said[1..], ["起動できません", note]);

    d.gives("start", json!({ "sessionId": "new" }));
    d.fails("review", "送れません");
    page.press("レビュー");
    let last = page.notices().pop().unwrap();
    let text = "セッションは起動しましたが、「レビュー」を送れませんでした：送れません 別の名前にしました。";
    assert_eq!(last, (text.into(), true, Some("セッションを開く".into())));

    d.gives(
        "review",
        json!({ "queued": false, "warning": "Effort を切り替えられませんでした。" }),
    );
    page.press("レビュー");
    let text = "「レビュー」を送りました。Effort を切り替えられませんでした。 別の名前にしました。";
    assert_eq!(page.said(), text);
    assert!(all(&page.draw()).menu("worktree を作る").unwrap().0);
}

#[test]
fn its_menu_says_why_there_is_nothing_to_press_and_shows_how_each_template_begins() {
    let d = Desk::new(vec![pr(7)]);
    d.host.working_servers(&[server("m1", false)]);
    let page = d.page();
    let why = "この working server では、Gasho からセッションを起動できません。";
    let lines = [
        "作ってセッションを起動し、送る指示",
        why,
        "[何も送らない]",
        "[レビュー]",
        "[速く 見る]",
    ];
    assert_eq!(
        all(&page.draw()).menu("worktree を作る").unwrap(),
        (true, lines.map(Into::into).into())
    );

    d.host.settings(json!({ "templates": "[{}]" }));
    Hub::changed("settings".into(), None);
    let menu = all(&page.draw()).menu("worktree を作る").unwrap().1;
    assert!(
        menu[0].starts_with("設定のテンプレートの JSON のうち 1 個は"),
        "{menu:?}"
    );
}

// ---- the questions ----

#[test]
fn a_folder_is_trusted_only_once_the_person_says_so_with_what_they_saw() {
    let ask = |warnings: Value| Ok(json!({ "trust": { "path": DIR, "warnings": warnings } }));
    apart(|| {
        let d = Desk::new(vec![pr(7)]);
        let page = d.page();
        let started = Ok(json!({ "sessionId": "new", "trusted": true }));
        d.answers("start", vec![ask(json!(["hooks があります"])), started]);
        page.press("レビュー");
        let tree = page.draw();
        let dialog = all(&tree).dialog(TRUST).unwrap();
        assert!(dialog.says("・hooks があります") && dialog.says(DIR));
        // Nothing is said of the work while the person is asked, and nothing more is done.
        assert_eq!(page.notices(), []);
        assert!(!all(&tree).menu("worktree を作る").unwrap().0);
        page.press("信頼して起動する");
        let asked = [seven(json!({})), seven(json!({ "trust": ["hooks があります"] }))];
        assert_eq!(d.calls("start"), asked);
        assert_eq!(page.said(), "#7 のセッションを起動し、「レビュー」を送りました。");

        // What came since is asked again. "やめる" starts nothing.
    });

    let d = Desk::new(vec![pr(7)]);
    let page = d.page();
    d.answers("start", vec![ask(json!([])), ask(json!(["a"]))]);
    page.press("レビュー");
    page.press("信頼して起動する");
    assert!(all(&page.draw()).dialog(TRUST).unwrap().says("・a"));
    page.press("やめる");
    assert_eq!((page.dialogs(), page.notices().len()), (vec![], 0));
    assert_eq!(d.calls("review"), [json!(null); 0]);
    assert!(all(&page.draw()).menu("worktree を作る").unwrap().0);
}

#[test]
fn a_forks_code_starts_only_once_the_person_saw_which_settings_it_has() {
    let fork =
        |files: Value| Ok(json!({ "fork": { "path": DIR, "files": files, "title": "直す", "author": "octocat" } }));
    let started = || Ok(json!({ "sessionId": "new" }));
    apart(|| {
        let d = Desk::new(vec![with(pr(7), json!({ "fork": true }))]);
        let page = d.page();
        d.answers("start", vec![fork(json!([".claude/"])), started()]);
        page.press("レビュー");
        let tree = page.draw();
        let dialog = all(&tree).dialog(FORK).unwrap();
        assert!(
            dialog.says("・.claude/") && dialog.mentions("#7「直す」は、octocat の fork からの Pull request です。")
        );
        page.press("起動する");
        assert_eq!(d.calls("start")[1], seven(json!({ "fork": [".claude/"] })));
        assert_eq!(d.calls("review").len(), 1);
    });

    let d = Desk::new(vec![with(pr(7), json!({ "fork": true }))]);
    let page = d.page();
    d.answers("start", vec![fork(json!([])), started()]);
    page.press("レビュー");
    let none = "worktree の一番上に .claude/・CLAUDE.md・CLAUDE.local.md・.mcp.json はありません。";
    assert!(all(&page.draw()).says(none));
    page.press("起動しない");
    assert_eq!((d.calls("start").len(), d.calls("review").len()), (1, 0));
    let kept = "#7 のセッションは起動していません。worktree（review-app-7）はそのまま残しています。";
    assert_eq!(page.said(), kept);
}

#[test]
fn a_question_is_on_every_screen_and_answered_on_one_it_is_gone_from_all() {
    let d = Desk::new(vec![pr(7), pr(8)]);
    let (page, other) = (d.page(), d.page());
    let trust = |path: &str| Ok(json!({ "trust": { "path": path, "warnings": [] } }));
    let started = || Ok(json!({ "sessionId": "new" }));
    d.answers("start", vec![trust("/work/a"), trust("/work/b"), started()]);
    let first = action(format!("pr-create {} m1 ", url(7)));
    page.send(first);
    page.send(action(format!("pr-create {} m1 ", url(8))));
    for shows in [&page, &other] {
        let tree = shows.draw();
        assert_eq!(all(&tree).dialogs(), [TRUST]);
        assert!(all(&tree).says("/work/a"));
    }
    // Both press at once: the second press does not answer the next question.
    let yes = |tree| match all(tree).presses("信頼して起動する")[0] {
        Press::Action(name) => action(name),
        other => panic!("{other:?}"),
    };
    let (one, two) = (yes(&page.draw()), yes(&other.draw()));
    other.send(two);
    page.send(one);
    for shows in [&page, &other] {
        assert!(all(&shows.draw()).says("/work/b"));
    }
    other.press("やめる");
    assert_eq!((page.dialogs(), other.dialogs()), (vec![], vec![]));
    // The notice is where the button was pressed.
    assert_eq!((page.notices().len(), other.notices().len()), (1, 0));
}

#[test]
fn a_question_waits_while_no_screen_is_open_and_the_work_goes_on_once_answered() {
    let d = Desk::new(vec![pr(7)]);
    let page = d.page();
    d.answers(
        "start",
        vec![
            Ok(json!({ "trust": { "path": DIR, "warnings": [] } })),
            Ok(json!({ "sessionId": "new" })),
        ],
    );
    page.press("レビュー");
    drop(page);
    let back = d.page();
    assert_eq!(back.dialogs(), [TRUST]);
    assert!(!all(&back.draw()).menu("worktree を作る").unwrap().0);
    back.press("信頼して起動する");
    // Its notice shows in the one opened since.
    assert_eq!(back.said(), "#7 のセッションを起動し、「レビュー」を送りました。");
}

// ---- 開く・新たにセッションを作成する・レビューする ----

#[test]
fn open_goes_to_the_session_used_last_or_to_one_it_starts() {
    let d = Desk::new(vec![placed(json!({}))]);
    let page = d.page();
    let mut later = session("later");
    later.last_activity_at = Some(5);
    // One of a terminal of the person's, which Gasho cannot open.
    let mut outside = session("outside");
    (outside.managed, outside.last_activity_at) = (false, Some(9));
    d.sessions(&[session("before"), later, outside]);
    assert_eq!(page.press("開く").as_deref(), Some("later"));
    assert_eq!(d.methods(), [""; 0]);
    d.sessions(&[]);
    page.press("開く");
    assert_eq!(d.methods(), ["start"]);
    assert_eq!((page.opened(), page.notices().len()), (vec!["new".into()], 0));

    // What Gasho says of the start is said, and it opens all the same.
    d.gives(
        "start",
        json!({ "sessionId": "newer", "warning": "このモデルはありません。" }),
    );
    page.press("開く");
    assert_eq!(page.opened(), ["new", "newer"]);
    assert_eq!(page.said(), "このモデルはありません。");
}

#[test]
fn where_gasho_cannot_start_a_session_a_worktree_without_one_does_not_open() {
    let d = Desk::new(vec![placed(json!({}))]);
    d.host.working_servers(&[server("m1", false)]);
    let page = d.page();
    let tree = page.draw();
    assert_eq!(all(&tree).button("開く"), Some(false));
    assert!(
        all(&tree)
            .hints()
            .contains(&"この working server では、Gasho からセッションを起動できません。")
    );
    d.sessions(&[session("s1")]);
    assert_eq!(all(&page.draw()).button("開く"), Some(true));
}

#[test]
fn in_a_watched_repository_a_new_session_is_started_rather_than_the_one_used_last_opened() {
    let d = Desk::new(vec![]);
    d.gives("list", json!({ "watched": ["/work/app"], "repos": [{ "repo": "4rtofl/app", "watched": true, "prs": [placed(json!({}))], "total": 1 }] }));
    d.sessions(&[session("s1")]);
    let page = d.page();
    assert_eq!(all(&page.draw()).button("開く"), None);
    page.press("新たにセッションを作成する");
    assert_eq!((d.methods(), page.opened()), (vec!["start".into()], vec!["new".into()]));
}

#[test]
fn a_session_started_while_another_button_asks_is_offered_and_not_opened() {
    let d = Desk::new(vec![placed(json!({})), pr(8)]);
    let page = d.page();
    d.answers(
        "start",
        vec![
            Ok(json!({ "trust": { "path": "/work/b", "warnings": [] } })),
            Ok(json!({ "sessionId": "new" })),
        ],
    );
    page.send(action(format!("pr-create {} m1 ", url(8))));
    page.send(action(format!("pr-open {} m1 ", url(7))));
    assert_eq!(page.opened(), [""; 0]);
    let text = "review-app-7 のセッションを開けます。ほかのセッションの起動中だったので、このページのままにしました。";
    assert_eq!(page.said(), text);
    page.press_notice();
    assert_eq!(page.opened(), ["new"]);
}

#[test]
fn my_own_with_a_worktree_is_reviewed_in_a_new_session_there() {
    let own = |over: Value| vec![placed(with(json!({ "own": true }), over))];
    apart(|| {
        let d = Desk::new(own(json!({})));
        d.sessions(&[session("made-it")]);
        let page = d.page();
        let shown = page.draw();
        assert_eq!(
            all(&shown).menu("レビューする").unwrap().1[0],
            "worktree で新しいセッションを起動し、送る指示"
        );
        page.press("レビュー");
        assert_eq!(d.methods(), ["start", "review"]);
        assert_eq!(
            page.said(),
            "#7 のレビューのセッションを起動し、「レビュー」を送りました。"
        );
        // Sent: the page says so at once, in place of the buttons.
        let tree = page.draw();
        assert!(all(&tree).says("レビューしてもらっています") && all(&tree).menu("レビューする").is_none());

        // While the verdict asks for changes, there is a review to act on.
    });

    apart(|| {
        let tree = Desk::new(own(verdict("changes"))).page().draw();
        assert_eq!(all(&tree).button("修正してもらう"), Some(true));
        assert!(all(&tree).menu("レビューする").is_none() && all(&tree).button("差し戻す").is_none());
    });
    // Someone else's has none.
    let tree = Desk::new(vec![placed(json!({}))]).page().draw();
    assert!(all(&tree).menu("レビューする").is_none());
}

// ---- マージしてもらう・差し戻す・修正してもらう ----

#[test]
fn a_merge_is_asked_once_the_person_saw_what_the_agent_will_do() {
    let d = Desk::new(vec![mergeable(json!({}))]);
    d.sessions(&[session("s1")]);
    let page = d.page();
    page.press("マージしてもらう");
    let tree = page.draw();
    let dialog = all(&tree).dialog(MERGE).unwrap();
    for step in [
        "1. base とのコンフリクトがあれば取り込んで解決し、push します。解決で中身が変わったときは、マージせずにコメントします",
        "2. チェックが通るのを待ちます",
        "3. レビューの結果を元に approve します",
        "4. squash でマージします",
        "5. GitHub の head のブランチ（fix/7）を消します",
    ] {
        assert!(dialog.says(step), "{step} {:?}", dialog.texts());
    }
    let boxes = dialog.boxes();
    let hint = "マージされたら、セッションの作業が終わるのを待って、review-app-7とローカルのブランチを消し、中のセッションも終わらせます。未コミットの変更か push していない commit があれば、消さずに行に理由を出します。";
    assert_eq!(boxes, [("終わったら worktree を片付ける", hint, true, true)]);
    page.press("マージを頼む");
    let asked = seven(json!({ "sessionId": "s1", "kind": "merge", "sha": SHA, "cleanup": true }));
    assert_eq!(d.calls("ask"), [asked]);
    assert_eq!(page.said(), "「マージしてもらう」をセッションに送りました。");
    assert!(ran(
        &d.host,
        "4rtofl/app#7 の「マージしてもらう」を送り、終わったら worktree を片付ける"
    ));
    let tree = page.draw();
    assert!(all(&tree).says("マージしてもらっています") && all(&tree).button("マージしてもらう").is_none());
}

#[test]
fn a_question_has_the_same_tick_on_every_screen_and_a_no_asks_nothing() {
    apart(|| {
        let d = Desk::new(vec![mergeable(json!({}))]);
        let (page, panel) = (d.page(), {
            d.gives(
                "detail",
                json!({ "pr": mergeable(json!({})), "body": "", "comments": [], "commentsMore": 0, "checks": [] }),
            );
            d.panel()
        });
        page.press("マージしてもらう");
        page.tick("answer-cleanup 1", None, false);
        let ticked = |shows: &Shows| all(&shows.draw()).dialog(MERGE).unwrap().boxes()[0].2;
        assert!(!ticked(&page) && !ticked(&panel));
        panel.press("マージを頼む");
        assert_eq!(d.calls("ask")[0]["cleanup"], false);
        // No session was there: one was started for it.
        assert_eq!(d.calls("ask")[0]["sessionId"], "new");
    });

    let d = Desk::new(vec![mergeable(json!({}))]);
    let page = d.page();
    page.press("マージしてもらう");
    page.press("やめる");
    assert_eq!((d.methods(), page.notices().len()), (vec!["mergeOptions".into()], 0));
    assert_eq!(all(&page.draw()).button("マージしてもらう"), Some(true));
}

#[test]
fn what_the_agent_will_do_goes_by_whose_it_is_and_whether_its_head_can_be_pushed_to() {
    let steps = |over: Value, options: Value| {
        apart(|| {
            let d = Desk::new(vec![mergeable(over)]);
            d.gives("mergeOptions", options);
            let page = d.page();
            page.press("マージしてもらう");
            let tree = page.draw();
            let texts = all(&tree).dialog(MERGE).unwrap().texts();
            texts
                .into_iter()
                .filter(|t| t.contains(". "))
                .map(Into::into)
                .collect::<Vec<String>>()
        })
    };
    let own = steps(
        json!({ "own": true }),
        json!({ "method": "merge", "deleteBranch": false }),
    );
    assert_eq!(own[2], "3. 自分の Pull request なので、approve はしません");
    assert_eq!(
        own[3],
        "4. merge（マージコミットを作る） で、ブランチのルール（approve が要る）を迂回して（--admin）マージします"
    );
    assert_eq!(own.len(), 4);
    // The branch of a fork is not ours to remove.
    let fork = steps(
        json!({ "fork": true }),
        json!({ "method": "rebase", "deleteBranch": true }),
    );
    assert_eq!(
        fork[0],
        "1. base とのコンフリクトがあれば、マージせずに止めます（head に push できないため）"
    );
    assert_eq!((fork[3].as_str(), fork.len()), ("4. rebase でマージします", 4));
}

#[test]
fn a_worktree_that_is_not_for_the_review_stays_after_a_send_back_and_the_checkout_itself_always() {
    let cannot = |over: Value, button: &str, dialog: &str| {
        apart(|| {
            let d = Desk::new(vec![with(placed(json!({})), over)]);
            let page = d.page();
            page.press(button);
            let tree = page.draw();
            let (_, hint, on, usable) = all(&tree).dialog(dialog).unwrap().boxes()[0];
            assert!(!on && !usable);
            hint.to_owned()
        })
    };
    let at =
        |path: &str| json!({ "place": { "primary": "/work/app", "worktree": { "path": path, "branch": "fix/7" } } });
    let back = cannot(
        with(verdict("changes"), at("/work/mine")),
        "差し戻す",
        "Agent に差し戻しを頼みますか",
    );
    assert!(back.starts_with("差し戻しのあとも作業が続くので"), "{back}");
    let merge = cannot(with(verdict("mergeable"), at("/work/app")), "マージしてもらう", MERGE);
    assert_eq!(merge, "リポジトリの本体の checkout なので、片付けません。");
}

#[test]
fn a_fix_is_asked_without_a_question_and_a_session_at_work_gets_it_later() {
    let d = Desk::new(vec![placed(with(verdict("changes"), json!({ "own": true })))]);
    d.sessions(&[session("s1")]);
    d.gives("ask", json!({ "queued": true }));
    let page = d.page();
    page.press("修正してもらう");
    let asked = seven(json!({ "sessionId": "s1", "kind": "fix", "sha": SHA, "cleanup": false }));
    assert_eq!(d.calls("ask"), [asked]);
    assert_eq!(
        page.said(),
        "「修正してもらう」を送りました。セッションの作業が終わってから入力されます。"
    );
}

/// The verdict may have changed since the page was read: no session is to be started for nothing.
#[test]
fn a_session_started_for_an_ask_starts_only_for_the_verdict_on_the_screen() {
    let d = Desk::new(vec![mergeable(json!({}))]);
    let page = d.page();
    let ask = || {
        page.press("マージしてもらう");
        page.press("マージを頼む");
    };
    let of = json!({ "ask": { "kind": "merge", "sha": SHA } });
    d.fails("start", "変わりました");
    ask();
    assert_eq!(d.calls("start"), [seven(of.clone())]);
    assert_eq!(page.said(), "変わりました");
    assert_eq!(d.calls("ask"), [json!(null); 0]);

    // What the person agrees to goes with it.
    let trust = json!({ "trust": { "path": DIR, "warnings": ["hooks"] } });
    let started = json!({ "sessionId": "new", "path": DIR, "trusted": true });
    d.answers("start", vec![Ok(trust), Ok(started)]);
    ask();
    page.press("信頼して起動する");
    let agreed = seven(with(of, json!({ "trust": ["hooks"] })));
    assert_eq!(d.calls("start").last(), Some(&agreed));
    assert_eq!(d.calls("ask").len(), 1);
}

#[test]
fn an_ask_that_did_not_go_or_not_all_of_it_says_so() {
    let d = Desk::new(vec![mergeable(json!({}))]);
    d.sessions(&[session("s1")]);
    let page = d.page();
    let ask = || {
        page.press("マージしてもらう");
        page.press("マージを頼む");
    };
    d.fails("ask", "変わりました");
    ask();
    assert_eq!(
        page.notices(),
        [(
            "「マージしてもらう」を送れませんでした：変わりました".into(),
            true,
            None
        )]
    );
    d.gives(
        "ask",
        json!({ "queued": false, "warning": "Effort はそのままです。", "unfollowed": "書けません" }),
    );
    ask();
    let said: Vec<_> = page.notices().into_iter().skip(1).map(|n| (n.0, n.1)).collect();
    let texts = [
        "「マージしてもらう」をセッションに送りました。Effort はそのままです。",
        "指示は送りましたが、終わったら片付けるように覚えられませんでした：書けません",
    ];
    assert_eq!(said, texts.map(|t| (t.to_owned(), true)));
}

#[test]
fn a_merge_that_cannot_be_asked_is_not_pressed_and_says_why() {
    let stuck = json!({ "fork": true, "conflict": true });
    let d = Desk::new(vec![mergeable(stuck)]);
    let tree = d.page().draw();
    assert_eq!(all(&tree).button("マージしてもらう"), Some(false));
    assert!(all(&tree).mentions("ここでは解決できません。"));
}

// ---- 片付ける ----

#[test]
fn a_worktree_is_removed_once_the_person_saw_what_goes_with_it() {
    let d = Desk::new(vec![placed(json!({ "state": "merged" }))]);
    d.sessions(&[session("s1"), session("s2")]);
    let page = d.page();
    let there = |files: Value, token: &str| {
        Ok(json!({ "path": DIR, "branch": "fix/7", "removed": false, "files": files, "fileCount": 3, "token": token }))
    };
    let gone = Ok(json!({ "path": DIR, "branch": "fix/7", "removed": true, "files": [], "fileCount": 4 }));
    // A file came since the first list: the person is asked again.
    d.answers(
        "remove",
        vec![there(json!(["a", "b"]), "t1"), there(json!(["a", "c"]), "t2"), gone],
    );
    page.press("片付ける");
    let tree = page.draw();
    let dialog = all(&tree).dialog(REMOVE).unwrap();
    assert!(dialog.says("a\nb") && dialog.says("ほか 1 件"));
    assert!(dialog.says(&format!("フォルダー：{DIR}")) && dialog.says("ブランチ：fix/7"));
    assert!(dialog.mentions("Gasho のセッションが 2 個動いています"));
    page.press("ファイルも消して片付ける");
    assert!(all(&page.draw()).dialog(REMOVE).unwrap().says("a\nc"));
    page.press("ファイルも消して片付ける");
    let calls: Vec<Value> = d
        .calls("remove")
        .iter()
        .map(|c| json!([c["check"], c["agreed"]]))
        .collect();
    assert_eq!(calls, [json!([true, null]), json!([null, "t1"]), json!([null, "t2"])]);
    let text =
        "review-app-7 を片付けました（git が追跡していないファイル 4 件と、ローカルのブランチ fix/7 も消しました）。";
    assert_eq!(page.said(), text);
    assert!(ran(&d.host, "4rtofl/app#7 の worktree を片付ける"));
}

#[test]
fn a_worktree_stays_when_the_person_does_not_agree_or_it_cannot_go() {
    let d = Desk::new(vec![placed(json!({}))]);
    let page = d.page();
    d.gives(
        "remove",
        json!({ "path": DIR, "removed": false, "files": [], "fileCount": 0 }),
    );
    page.press("片付ける");
    page.press("やめる");
    assert_eq!((d.calls("remove").len(), page.notices().len()), (1, 0));
    d.fails("remove", "未コミットの変更があります。");
    page.press("片付ける");
    assert_eq!(page.said(), "未コミットの変更があります。");

    // One not made for the review has no such button, unless a merge asked to clean it up.
    let mine = |more: Value| {
        let worktree = json!({ "path": "/work/mine", "branch": "fix/7" });
        vec![with(
            pr(7),
            json!({ "place": with(json!({ "primary": "/work/app", "worktree": worktree }), more) }),
        )]
    };
    let button = |prs| apart(|| all(&Desk::new(prs).page().draw()).button("片付ける"));
    assert_eq!(button(mine(json!({}))), None);
    let waiting = json!({ "cleanup": { "kind": "merge", "done": true, "waiting": "セッションが作業中です。" } });
    assert_eq!(button(mine(waiting.clone())), Some(true));
    apart(|| {
        let tree = Desk::new(mine(waiting)).page().draw();
        assert!(all(&tree).says("まだ片付けていません：セッションが作業中です。"));
    });
}

// ---- several screens, several working servers ----

#[test]
fn pressed_on_two_screens_one_after_the_other_it_is_done_once() {
    let d = Desk::new(vec![pr(7)]);
    let (page, other) = (d.page(), d.page());
    let press = || action(format!("pr-create {} m1 レビュー", url(7)));
    page.view.handle(press()).unwrap();
    other.view.handle(press()).unwrap();
    page.view.handle(press()).unwrap();
    assert!(!all(&other.view.render()).menu("worktree を作る").unwrap().0);
    d.host.run_tasks();
    assert_eq!(d.methods(), ["create", "start", "review"]);
}

#[test]
fn a_press_of_what_is_no_longer_there_does_nothing_and_says_so() {
    let d = Desk::new(vec![pr(7)]);
    let page = d.page();
    for gone in [
        format!("pr-create {} m1 消した", url(7)),
        format!("pr-create {} m1 レビュー", url(9)),
        format!("pr-create {} m2 レビュー", url(7)),
    ] {
        page.send(action(gone));
    }
    assert_eq!((page.notices().len(), d.methods().len()), (3, 0));
}

#[test]
fn one_on_several_working_servers_offers_each() {
    apart(|| {
        let d = Desk::new(vec![pr(7)]);
        d.host.working_servers(&[server("m1", true), server("m2", true)]);
        let page = d.page();
        let menu = all(&page.draw()).menu("worktree を作る").unwrap().1;
        let of = |name: &str| {
            [
                format!("{name} の名前 に作り、送る指示"),
                "何も送らない".into(),
                "レビュー".into(),
                "速く 見る".into(),
            ]
        };
        assert_eq!(menu, [&of("m1")[..], &["--".into()], &of("m2")].concat());
        page.send(action(format!("pr-create {} m2 レビュー", url(7))));
        assert!(
            d.host
                .daemon_calls()
                .iter()
                .filter(|c| c.method != "list")
                .all(|c| c.machine == "m2")
        );
    });

    let d = Desk::new(vec![mergeable(json!({}))]);
    d.host.working_servers(&[server("m1", true), server("m2", false)]);
    let tree = d.page().draw();
    for label in ["マージしてもらう", "開く", "片付ける"] {
        let (opens, lines) = all(&tree).menu(label).unwrap();
        let second = if label == "片付ける" {
            "m2 の名前"
        } else {
            "[m2 の名前]"
        };
        assert_eq!(
            (opens, lines),
            (true, vec!["m1 の名前".into(), second.into()]),
            "{label}"
        );
    }
}

#[test]
fn the_panel_asks_the_agent_as_the_row_does() {
    apart(|| {
        let d = Desk::new(vec![mergeable(json!({}))]);
        d.gives(
            "detail",
            json!({ "pr": mergeable(json!({})), "body": "", "comments": [], "commentsMore": 0, "checks": [] }),
        );
        let panel = d.panel();
        panel.draw();
        panel.press("マージしてもらう");
        panel.press("マージを頼む");
        assert_eq!(d.calls("ask").len(), 1);
        assert_eq!(panel.said(), "「マージしてもらう」をセッションに送りました。");
    });

    // No list holds it: what the panel read of it alone does.
    let d = Desk::new(vec![]);
    let own = placed(with(verdict("changes"), json!({ "own": true })));
    d.gives(
        "detail",
        json!({ "pr": own, "body": "", "comments": [], "commentsMore": 0, "checks": [] }),
    );
    let panel = d.panel();
    panel.draw();
    panel.press("修正してもらう");
    assert_eq!(d.calls("ask").len(), 1);
}

/// The panel stays the same view when it goes to another pull request (a link in it, the browser's back).
#[test]
fn a_press_in_a_panel_that_went_on_to_another_pull_request_is_not_about_that_one() {
    let other = with(
        mergeable(json!({})),
        json!({ "number": 8, "url": url(8), "title": "ほかの" }),
    );
    let d = Desk::new(vec![mergeable(json!({})), other]);
    d.gives(
        "detail",
        json!({ "pr": mergeable(json!({})), "body": "", "comments": [], "commentsMore": 0, "checks": [] }),
    );
    let panel = d.panel();
    let ask = |tree: &WitTree| match all(tree).presses("マージしてもらう")[..] {
        [Press::Action(name)] => action(name.as_str()),
        ref other => panic!("{other:?}"),
    };
    let to = |n: &str| {
        let params = vec![("repo".into(), "4rtofl/app".into()), ("number".into(), n.into())];
        panel.view.change(|c| c.params = params);
        d.host.run_tasks();
    };
    let old = ask(&panel.draw());
    to("8");
    let now = ask(&panel.draw());
    panel.send(old.clone());
    let gone = "画面に出ているものから変わったので、何もしていません。もう一度試してください。";
    assert_eq!((panel.said().as_str(), panel.dialogs().len()), (gone, 0));

    // A question asked before is still about what it says.
    panel.send(now);
    to("7");
    assert!(all(&panel.draw()).mentions("#8「ほかの」"));
    panel.press("マージを頼む");
    let asked = d.calls("ask");
    assert_eq!(
        (asked.len(), &asked[0]["number"], &asked[0]["url"]),
        (1, &json!(8), &json!(url(8)))
    );
}

// ---- what goes by itself ----

#[test]
fn what_the_daemon_part_removed_is_said_once_on_each_screen_and_the_lists_are_read_again() {
    let d = Desk::new(vec![placed(json!({}))]);
    d.gives(
        "detail",
        json!({ "pr": placed(json!({})), "body": "", "comments": [], "commentsMore": 0, "checks": [] }),
    );
    let (page, panel) = (d.page(), d.panel());
    let read = d.calls("list").len();
    d.daemon_calls("m1", "tidied", json!({ "text": "片付けました。", "ok": true }))
        .unwrap();
    assert_eq!(page.notices(), [("片付けました。".into(), false, None)]);
    // The panel is beside the page.
    assert_eq!(panel.notices(), []);
    assert_eq!(d.calls("list").len(), read + 1);
    drop(page);
    d.daemon_calls("m1", "tidied", json!({ "text": "残しました。", "ok": false }))
        .unwrap();
    assert_eq!(panel.notices(), [("残しました。".into(), true, None)]);
    assert!(d.daemon_calls("m1", "other", json!({})).is_err());
}
