// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What a pull request's row says, and that pressing it opens its panel.

use gasho_plugin::tree::{Part, Press, Target, Tone, Tree, WitTree};
use gasho_plugin::view::Session;
use gasho_plugin_github_review::hub::listing::{Listing, page_items};
use gasho_plugin_github_review::hub::row::{Around, row};
use gasho_plugin_github_review::hub::servers::{Server, Servers};
use gasho_plugin_github_review::hub::templates::Read;
use gasho_plugin_github_review::hub::when::relative;
use serde_json::{Value, json};

use crate::drawn::{all, press_of};

/// 2026-11-20 12:00 in Japan.
const NOW: i64 = 1_795_143_600_000;
const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

fn servers(names: &[&str]) -> Servers {
    let server = |n: &&str| Server {
        id: format!("id-{n}"),
        name: (*n).into(),
        can_launch: true,
    };
    Servers {
        ready: names.iter().map(server).collect(),
        others: Vec::new(),
    }
}

/// The row of a pull request that the first of `names` lists, with `over` in place of what it has otherwise.
fn drawn(over: Value, names: &[&str], sessions: &[Session], show_repo: bool) -> WitTree {
    drawn_on(over, names, sessions, show_repo, false)
}

fn drawn_on(over: Value, names: &[&str], sessions: &[Session], show_repo: bool, narrow: bool) -> WitTree {
    let mut pr = json!({
        "repo": "4rtofl/app", "number": 7, "title": "ログインを直す", "url": "https://github.com/4rtofl/app/pull/7",
        "state": "open", "author": "octocat", "createdAt": "2026-11-17T12:00:00Z", "labels": [], "comments": 0,
        "branch": "fix/7-login", "head": SHA, "place": { "primary": "/work/app" },
    });
    pr.as_object_mut().unwrap().extend(over.as_object().unwrap().clone());
    let list: Listing = serde_json::from_value(json!({ "requested": [pr] })).unwrap();
    let servers = servers(names);
    let items = page_items(&[(&servers.ready[0].id, &list)], "");
    let around = Around {
        servers: &servers,
        sessions,
        templates: &Read::default(),
        query: "",
        now: NOW,
        utc_offset: 540,
        narrow,
    };
    let t = Tree::new();
    t.finish(row(&t, &items.requested[0], show_repo, &around))
}

fn alone(over: Value) -> WitTree {
    drawn(over, &["mac"], &[], true)
}

fn worktree(over: Value) -> Value {
    let mut wt = json!({ "path": "/work/review-7", "branch": "pr-7", "review": true });
    wt.as_object_mut().unwrap().extend(over.as_object().unwrap().clone());
    json!({ "primary": "/work/app", "worktree": wt })
}

#[test]
fn a_row_says_what_githubs_list_does_and_opens_its_panel() {
    let tree = alone(json!({
        "labels": [{ "name": "bug", "color": "d73a4a" }, { "name": "急ぎ" }],
        "checks": "failure", "review": "approved", "comments": 3, "draft": true, "fork": true,
    }));
    let row = all(&tree);
    let want = [
        "ログインを直す",
        "4rtofl/app",
        "bug",
        "急ぎ",
        "3",
        "#7 · octocat が 3 日前に開いた · Draft",
        "·",
        "承認済み",
        "· fork から",
        "worktree を作る",
    ];
    let mut got = row.texts();
    got.sort_unstable();
    let mut sorted = want;
    sorted.sort_unstable();
    assert_eq!(got, sorted);
    assert_eq!(row.tone_of("承認済み"), Some(Tone::Success));
    for hint in ["Draft", "失敗したチェックがある", "コメント 3 件"] {
        assert!(row.hints().contains(&hint), "{hint}");
    }
    let panel = Target::panel("pr").param("repo", "4rtofl/app").param("number", "7");
    assert_eq!(press_of(row), Some(&Press::from(panel)));

    // In the lower part, its repository is over the rows; nothing is said of what it has not.
    let tree = drawn(json!({}), &["mac"], &[], false);
    assert_eq!(
        all(&tree).texts(),
        ["ログインを直す", "worktree を作る", "#7 · octocat が 3 日前に開いた"]
    );
    assert_eq!(all(&tree).hints(), ["Open"]);
}

#[test]
fn each_state_check_and_decision_has_its_words() {
    for (over, hint) in [
        (json!({ "state": "merged" }), "Merged"),
        (json!({ "state": "closed", "draft": true }), "Closed"),
        (json!({ "checks": "success" }), "チェックはすべて成功"),
        (json!({ "checks": "pending" }), "チェックを実行中"),
    ] {
        assert!(all(&alone(over)).hints().contains(&hint), "{hint}");
    }
    let tree = alone(json!({ "review": "changes_requested" }));
    assert_eq!(all(&tree).tone_of("修正の依頼あり"), Some(Tone::Warning));
    assert!(all(&alone(json!({ "review": "review_required" }))).says("レビュー待ち"));
}

#[test]
fn where_the_review_is_goes_by_the_mark_and_the_sessions_in_the_worktree() {
    let mark = |verdict: &str, sha: &str| json!({ "mark": { "verdict": verdict, "sha": sha, "url": "u" }, "place": worktree(json!({})) });
    for (over, words, tone) in [
        (mark("mergeable", SHA), "マージ可能", Tone::Success),
        (mark("changes", SHA), "要修正", Tone::Danger),
        (mark("mergeable", "fedcba98"), "再レビューが要る", Tone::Warning),
    ] {
        let tree = alone(over);
        assert_eq!(all(&tree).tone_of(words), Some(tone), "{words}");
    }
    assert!(
        all(&alone(mark("mergeable", SHA)))
            .hints()
            .contains(&"今の head をレビューして、マージしてよいと判定しました")
    );

    let session = |machine: &str| Session {
        machine: machine.into(),
        cwd: "/work/review-7/src".into(),
        status: "busy".into(),
        ..Session::default()
    };
    let reviewing = |machine: &str| {
        let tree = drawn(
            json!({ "place": worktree(json!({})) }),
            &["mac", "linux"],
            &[session(machine)],
            true,
        );
        all(&tree).says("レビュー中")
    };
    assert!(reviewing("id-mac"));
    // A session in a folder of the same path on another working server is another's.
    assert!(!reviewing("id-linux"));
}

#[test]
fn the_worktree_is_said_with_its_folder_its_branch_and_whether_it_goes() {
    let line = |over: Value, names: &[&str]| {
        let tree = drawn(over, names, &[], false);
        let texts = all(&tree).texts();
        let buttons = ["新たにセッションを作成する", "片付ける", "worktree を作る"];
        let lines = texts[1..].iter().filter(|t| !buttons.contains(t));
        lines.skip(1).map(|t| (*t).to_owned()).collect::<Vec<_>>()
    };
    let place = worktree(json!({}));
    assert_eq!(line(json!({ "place": place }), &["mac"]), ["review-7", "pr-7"]);
    assert_eq!(
        line(json!({ "place": place }), &["mac", "linux"]),
        ["review-7", "（mac）", "pr-7"]
    );
    assert!(
        all(&drawn(json!({ "place": place }), &["mac"], &[], false))
            .hints()
            .contains(&"/work/review-7")
    );
    let detached = json!({ "place": worktree(json!({ "branch": null, "missing": true })) });
    assert_eq!(
        line(detached, &["mac"]),
        ["review-7", "detached HEAD", "フォルダーがありません"]
    );

    assert_eq!(
        line(json!({ "place": place, "state": "merged" }), &["mac"])[2],
        "マージされたので片付けてよい"
    );
    assert_eq!(
        line(json!({ "place": place, "state": "closed" }), &["mac"])[2],
        "閉じられたので片付けてよい"
    );
    let own = worktree(json!({ "review": false }));
    assert_eq!(line(json!({ "place": own, "state": "merged" }), &["mac"]).len(), 2);

    let asked = |cleanup: Value| {
        let mut place = worktree(json!({}));
        place["cleanup"] = cleanup;
        json!({ "place": place, "state": "merged" })
    };
    assert_eq!(
        line(asked(json!({ "kind": "merge", "done": false })), &["mac"])[2],
        "終わったら片付けます"
    );
    assert_eq!(
        line(asked(json!({ "kind": "sendBack", "done": true })), &["mac"])[2],
        "終わったので片付けます"
    );
    // Why it could not be removed is in a line of its own, and it is to be removed by hand.
    let failed = asked(json!({ "kind": "merge", "done": true, "problem": "変更が残っています。" }));
    assert_eq!(
        line(failed.clone(), &["mac"])[2..],
        ["マージされたので片付けてよい", "変更が残っています。"]
    );
    assert_eq!(line(failed, &["mac", "linux"])[4], "mac：変更が残っています。");
}

#[test]
fn why_it_cannot_be_merged_is_said_once_it_has_a_worktree() {
    let over = |place: Value| json!({ "fork": true, "conflict": true, "mark": { "verdict": "mergeable", "sha": SHA, "url": "u" }, "place": place });
    assert!(all(&alone(over(worktree(json!({}))))).mentions("fork の head に push できない"));
    assert!(!all(&alone(over(json!({ "primary": "/work/app" })))).mentions("push できない"));
}

#[test]
fn when_it_was_opened_is_said_as_gasho_says_it() {
    const MINUTE: i64 = 60_000;
    const HOUR: i64 = 60 * MINUTE;
    let at = |ago: i64| relative(NOW - ago, NOW, 540);
    for (ago, want) in [
        (0, "たった今"),
        (44_000, "たった今"),
        (45_000, "1 分前"),
        (3 * MINUTE, "3 分前"),
        (-5 * MINUTE, "5 分後"),
        (59 * MINUTE + 40_000, "60 分前"),
        (HOUR, "1 時間前"),
        (90 * MINUTE, "1 時間前"),
        (23 * HOUR, "23 時間前"),
        (25 * HOUR, "昨日"),
        // Over midnight of the day before yesterday, by the person's clock (it is noon now).
        (36 * HOUR, "昨日"),
        (36 * HOUR + 1000, "一昨日"),
        (72 * HOUR, "3 日前"),
        (1234 * 24 * HOUR, "1,234 日前"),
        (-24 * HOUR, "明日"),
    ] {
        assert_eq!(at(ago), want, "{ago}");
    }
    // The same moment is another date on another clock.
    assert_eq!(relative(NOW - 37 * HOUR, NOW, 540), "一昨日");
    assert_eq!(relative(NOW - 37 * HOUR, NOW, -720), "昨日");
    let tree = drawn(
        json!({ "author": null, "createdAt": "2026-11-19T01:00:00Z" }),
        &["mac"],
        &[],
        false,
    );
    assert!(all(&tree).says("#7 · 昨日開いた"));
}

#[test]
fn its_buttons_have_a_line_of_their_own_where_there_is_no_room_beside_the_title() {
    // How many are at the end of the title: the comments, and what is pressed.
    let beside = |over: Value, narrow: bool| {
        let tree = drawn_on(over, &["mac"], &[], true, narrow);
        let row = tree.nodes.iter().find_map(|n| match &n.part {
            Part::Row(r) => Some(r.trailing.len()),
            _ => None,
        });
        row.unwrap()
    };
    let several = || json!({ "comments": 3, "place": worktree(json!({})) });
    assert_eq!(beside(json!({ "comments": 3 }), false), 2);
    assert_eq!(beside(json!({ "comments": 3 }), true), 1);
    assert_eq!(beside(several(), false), 1);
    let tree = drawn_on(several(), &["mac"], &[], true, true);
    assert!(all(&tree).says("開く") && all(&tree).says("片付ける"));
}
