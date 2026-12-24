// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// "まとめてレビューさせる": which pull requests it does, how each goes, and that it goes on without its page.

use gasho_plugin::tree::{Press, UiEvent, action};
use serde_json::{Value, json};

use crate::desk::{Desk, Shows, apart, placed, pr, server, url, with};
use crate::drawn::all;

const MENU: &str = "まとめてレビューさせる";
const CHOICE: &str = "まとめてレビューさせますか";
const RUNNING: &str = "まとめてレビューさせています";
const ENDED: &str = "まとめてレビューさせました";
const TRUST: &str = "このフォルダーを信頼しますか";

fn dir(n: u32) -> String {
    format!("/work/review-app-{n}")
}

fn made(n: u32) -> Result<Value, String> {
    Ok(json!({ "path": dir(n), "created": true }))
}

fn started(n: u32) -> Result<Value, String> {
    Ok(json!({ "sessionId": format!("s{n}") }))
}

fn trust(n: u32, warnings: Value) -> Result<Value, String> {
    Ok(json!({ "trust": { "path": dir(n), "warnings": warnings } }))
}

/// The press that starts what is chosen in the dialog that shows.
fn starts(page: &Shows) -> UiEvent {
    let tree = page.draw();
    let shown = all(&tree);
    let label = shown
        .texts()
        .into_iter()
        .find(|t| t.ends_with(" 件のレビューを始める"))
        .unwrap();
    match shown.presses(&label)[..] {
        [Press::Action(name)] => action(name.as_str()),
        ref other => panic!("{other:?}"),
    }
}

/// #1 to #n, none with a worktree.
fn desk(n: u32) -> Desk {
    let d = Desk::new((1..=n).map(pr).collect());
    d.answers("create", (1..=n).map(made).collect());
    d.answers("start", (1..=n).map(started).collect());
    d
}

fn pick(page: &Shows) {
    page.send(action("batch-pick m1 レビュー"));
}

fn start(page: &Shows) {
    pick(page);
    page.send(starts(page));
}

/// How each of them went, as the dialog of the run says it: the hint of its icon, and what is under it.
fn results(page: &Shows) -> Vec<String> {
    let tree = page.draw();
    let dialog = all(&tree).dialog(ENDED).expect("the run has ended");
    dialog.hints().into_iter().map(Into::into).collect()
}

#[test]
fn it_does_the_open_ones_with_no_worktree_anywhere_and_not_those_of_forks() {
    let closed = with(pr(4), json!({ "state": "closed" }));
    let d = Desk::new(vec![
        pr(1),
        with(pr(2), json!({ "fork": true })),
        placed(json!({})),
        closed,
        pr(5),
    ]);
    let page = d.page();
    let lines = [
        "開いていて worktree の無い 2 件に送る指示",
        "fork の Pull request は対象にしません。行のボタンから 1 件ずつ始めてください。",
        "レビュー",
        "速く 見る",
    ];
    assert_eq!(
        all(&page.draw()).menu(MENU).unwrap(),
        (true, lines.map(Into::into).into())
    );
    pick(&page);
    let tree = page.draw();
    let dialog = all(&tree).dialog(CHOICE).unwrap();
    let boxes: Vec<_> = dialog.boxes().into_iter().map(|b| (b.0, b.2)).collect();
    assert_eq!(boxes, [("4rtofl/app#1 直す 1", true), ("4rtofl/app#5 直す 5", true)]);
    page.tick("batch-tick 1", Some(&url(1)), false);
    page.press("1 件のレビューを始める");
    assert_eq!(d.calls("create").len(), 1);
    assert_eq!(d.calls("create")[0]["number"], 5);
}

#[test]
fn its_menu_says_why_it_cannot_be_opened() {
    let why = |d: &Desk| {
        let tree = d.page().draw();
        let shown = all(&tree);
        assert!(!shown.menu(MENU).unwrap().0);
        shown.hints().into_iter().map(str::to_owned).collect::<Vec<_>>()
    };
    let none =
        "開いている Pull request のうち、worktree の無いものがありません（fork の Pull request は対象にしません）。";
    apart(|| assert!(why(&Desk::new(vec![placed(json!({}))])).contains(&none.into())));
    apart(|| {
        let d = desk(1);
        d.host.settings(json!({ "templates": "" }));
        assert!(why(&d).contains(&"設定で、送る指示のテンプレートを足してください。".into()));
    });

    let d = desk(1);
    d.host.working_servers(&[server("m1", false), server("m2", true)]);
    let menu = all(&d.page().draw()).menu(MENU).unwrap().1;
    assert_eq!(menu[0], "m1 の名前 の 1 件に送る指示");
    assert!(menu.contains(&"[レビュー]".into()));
}

#[test]
fn each_is_made_started_and_sent_the_template_in_turn_and_its_dialog_says_how_each_went() {
    let d = desk(5);
    let there = Ok(json!({ "path": dir(2), "created": false }));
    let noted = Ok(json!({ "path": dir(3), "created": true, "note": "detached HEAD にしました。" }));
    d.answers("create", vec![made(1), there, noted, Err("作れません".into()), made(5)]);
    d.answers("start", vec![started(1), started(3), started(5)]);
    let warned = Ok(json!({ "warning": "Effort はそのままです。" }));
    d.answers("review", vec![Ok(json!({})), warned, Err("送れません".into())]);
    let page = d.page();
    start(&page);
    let order = [
        "create", "start", "review", "create", "create", "start", "review", "create", "create", "start", "review",
    ];
    assert_eq!(d.methods(), order);
    let to: Vec<Value> = d
        .calls("review")
        .iter()
        .map(|c| json!([c["number"], c["sessionId"], c["template"]]))
        .collect();
    let body = "\n #{number} を見て \nよく";
    assert_eq!(
        to,
        [json!([1, "s1", body]), json!([3, "s3", body]), json!([5, "s5", body])]
    );

    assert_eq!(
        results(&page),
        [
            "レビューを始めました",
            "飛ばしました",
            "レビューを始めました",
            "できませんでした",
            "できませんでした"
        ]
    );
    let tree = page.draw();
    let dialog = all(&tree).dialog(ENDED).unwrap();
    for text in [
        "worktree（review-app-2）がもうあるので、作りませんでした。",
        "Effort はそのままです。 detached HEAD にしました。",
        "作れません",
        "セッションは起動しましたが、「レビュー」を送れませんでした：送れません",
    ] {
        assert!(dialog.says(text), "{text}");
    }
    // The sessions started, whether the review went or not.
    assert_eq!(dialog.presses("開く").len(), 3);
    let text = "5 件のうち 2 件でレビューを始めました（1 件は送るときに注意が出ました、1 件は飛ばしました、2 件はできませんでした）。";
    assert_eq!(page.notices(), [(text.into(), true, Some("結果を見る".into()))]);
    page.press("閉じる");
    assert_eq!(page.dialogs(), [""; 0]);
    page.press_notice();
    assert_eq!(page.dialogs(), [ENDED]);
}

#[test]
fn after_a_yes_folders_with_no_warnings_are_trusted_without_asking_and_others_are_asked() {
    let d = desk(4);
    let trusted = |n: u32| Ok(json!({ "sessionId": format!("s{n}"), "trusted": true }));
    d.answers(
        "start",
        vec![
            trust(1, json!([])),
            trusted(1),
            trust(2, json!([])),
            trusted(2),
            trust(3, json!(["hooks があります"])),
            started(4),
        ],
    );
    let page = d.page();
    start(&page);
    // The question is over the dialog of the run.
    assert_eq!(page.dialogs(), [RUNNING, TRUST]);
    assert!(all(&page.draw()).mentions("まとめてレビューさせている途中です。"));
    page.press("信頼して起動する");
    assert!(all(&page.draw()).says("・hooks があります"));
    let starts = d.calls("start");
    assert_eq!(
        (starts[1]["trust"].clone(), starts[3]["trust"].clone()),
        (json!([]), json!([]))
    );
    page.press("やめる");
    assert_eq!(results(&page)[2..], ["できませんでした", "レビューを始めました"]);
    let no = "フォルダーを信頼しなかったので、セッションを起動しませんでした（worktree は作りました）。";
    assert!(all(&page.draw()).says(no));
    assert_eq!(
        page.said(),
        "4 件のうち 3 件でレビューを始めました（1 件はできませんでした）。"
    );
}

#[test]
fn it_goes_on_when_its_page_is_left_and_one_opened_since_says_how_far_it_is_and_how_it_went() {
    let d = desk(3);
    d.answers(
        "start",
        vec![
            started(1),
            trust(2, json!(["a"])),
            started(2),
            trust(3, json!(["b"])),
            started(3),
        ],
    );
    let page = d.page();
    start(&page);
    drop(page);
    let back = d.page();
    let tree = back.draw();
    assert!(all(&tree).says("2 / 3：#2 のレビューを用意しています…"));
    // Neither its menu nor the buttons of what it has yet to do can be pressed.
    assert!(!all(&tree).menu(MENU).unwrap().0);
    assert_eq!(back.dialogs(), [TRUST]);
    back.press("信頼して起動する");
    assert!(all(&back.draw()).says("3 / 3：#3 のレビューを用意しています…"));
    // The end comes while no page is open, only the panel of one of them.
    d.gives(
        "detail",
        json!({ "pr": pr(7), "body": "", "comments": [], "commentsMore": 0, "checks": [] }),
    );
    let panel = d.panel();
    drop(back);
    panel.press("信頼して起動する");
    let page = d.page();
    let text = "3 件のうち 3 件でレビューを始めました。";
    assert!(all(&page.draw()).says(text));
    page.press("結果を見る");
    assert_eq!(page.dialogs(), [ENDED]);
    // Seen once.
    assert!(!all(&d.page().draw()).says(text));
}

#[test]
fn started_on_two_screens_it_runs_once() {
    let d = desk(2);
    let (page, other) = (d.page(), d.page());
    pick(&page);
    pick(&other);
    let (one, two) = (starts(&page), starts(&other));
    page.view.handle(one).unwrap();
    other.view.handle(two).unwrap();
    d.host.run_tasks();
    assert_eq!(d.calls("create").len(), 2);
    assert_eq!(
        (page.dialogs(), other.dialogs()),
        (vec![ENDED.into()], vec![ENDED.into()])
    );
}

#[test]
fn a_press_in_a_dialog_that_is_gone_does_nothing_to_the_one_in_its_place() {
    let d = desk(2);
    let page = d.page();
    pick(&page);
    let old = starts(&page);
    page.press("やめる");
    page.send(action("batch-pick m1 速く 見る"));
    page.tick("batch-tick 1", Some(&url(1)), false);
    page.send(old);
    page.send(action("batch-close 1"));
    assert_eq!((page.dialogs(), d.calls("create").len()), (vec![CHOICE.to_owned()], 0));
    page.press("2 件のレビューを始める");
    assert_eq!(d.calls("create").len(), 2);
}
