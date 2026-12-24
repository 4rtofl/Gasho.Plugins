// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The parts of GitHub (gasho_plugin::gh::parts): the icons, the colours and the words of the screens in TypeScript
// (git/src/web/panels.tsx, github-implement/src/web/tabs.ts and item/, github-review/src/web/row.tsx).

use std::collections::BTreeMap;

use gasho_plugin::gh::parts::{self, Look, Post};
use gasho_plugin::gh::{Check, CheckState, CloseReason, Comment, Decision, Label, Review, ReviewState, State};
use gasho_plugin::testing::FakeHost;
use gasho_plugin::tree::{NodeRef, Tone, Tree, to_json};
use serde_json::{Value, json};

const AT: &str = "2026-12-22T16:47:39Z";
const PRIVATE: &str = "https://github.com/user-attachments/assets/6ccdf6c6-91fd-4d53-86ba-ef9e6236b80e";
const PUBLIC: &str = "https://github.com/user-attachments/assets/1b2c3d4e-0000-4000-8000-00000000abcd";
const VIDEO: &str = "https://github.com/user-attachments/assets/9f8e7d6c-0000-4000-8000-00000000abcd";

/// The nodes of what `draw` makes, on a fake host, which looks for what an app would not draw.
fn nodes(draw: impl for<'t> Fn(&'t Tree) -> NodeRef<'t>) -> Vec<Value> {
    let _host = FakeHost::new();
    let t = Tree::new();
    let root = draw(&t);
    to_json(&t.finish(root))["nodes"].as_array().unwrap().clone()
}

/// The parts of that kind, in order.
fn all(nodes: &[Value], tag: &str) -> Vec<Value> {
    let of = nodes.iter().filter(|n| n["part"]["tag"] == tag);
    of.map(|n| n["part"]["val"].clone()).collect()
}

fn texts(nodes: &[Value]) -> Vec<String> {
    let of = all(nodes, "text");
    of.iter().map(|t| t["text"].as_str().unwrap().to_owned()).collect()
}

fn look(icon: &'static str, tone: Tone, label: &'static str) -> Look {
    Look { icon, tone, label }
}

#[test]
fn an_issue_and_a_pull_request_show_how_they_stand_with_githubs_icon_colour_and_word() {
    use CloseReason::{Completed, Duplicate, NotPlanned};
    let issue = parts::issue;
    assert_eq!(issue(State::Open, None), look("circle-dot", Tone::Success, "Open"));
    // Opened again.
    assert_eq!(issue(State::Open, Some(NotPlanned)), issue(State::Open, None));
    let done = look("circle-check", Tone::Merged, "Closed");
    assert_eq!(
        (issue(State::Closed, Some(Completed)), issue(State::Closed, None)),
        (done, done)
    );
    let undone = |label| look("circle-slash", Tone::Neutral, label);
    assert_eq!(issue(State::Closed, Some(NotPlanned)), undone("Closed（対応しない）"));
    assert_eq!(issue(State::Closed, Some(Duplicate)), undone("Closed（重複）"));

    let pull = parts::pull;
    assert_eq!(
        pull(State::Open, false),
        look("git-pull-request", Tone::Success, "Open")
    );
    assert_eq!(
        pull(State::Open, true),
        look("git-pull-request-draft", Tone::Neutral, "Draft")
    );
    for is_draft in [false, true] {
        assert_eq!(pull(State::Merged, is_draft), look("git-merge", Tone::Merged, "Merged"));
        assert_eq!(
            pull(State::Closed, is_draft),
            look("git-pull-request-closed", Tone::Danger, "Closed")
        );
    }

    let of = nodes(|t| {
        let look = pull(State::Merged, false);
        t.column([t.item("題").icon(look.icon()), look.badge(t), look.text(t)])
    });
    let icon = json!({ "name": "git-merge", "tone": "merged", "label": "Merged" });
    assert_eq!(all(&of, "row")[0]["icon"], icon);
    let badge = &all(&of, "badge")[0];
    assert_eq!(
        (&badge["label"], &badge["icon"], &badge["tone"]),
        (&json!("Merged"), &json!("git-merge"), &json!("merged"))
    );
    let text = &all(&of, "text")[0];
    assert_eq!(
        (&text["text"], &text["tone"], &text["style"]),
        (&json!("Merged"), &json!("merged"), &json!("small"))
    );
}

#[test]
fn what_the_reviews_come_to_and_what_one_says_have_their_words() {
    let decisions = [Decision::Approved, Decision::ChangesRequested, Decision::ReviewRequired].map(parts::decision);
    assert_eq!(
        decisions.map(|l| l.label),
        ["承認済み", "修正の依頼あり", "レビュー待ち"]
    );
    assert_eq!(decisions.map(|l| l.tone), [Tone::Success, Tone::Warning, Tone::Neutral]);
    let reviews = [
        (ReviewState::Approved, "承認", Tone::Success),
        (ReviewState::ChangesRequested, "修正を依頼", Tone::Warning),
        (ReviewState::Commented, "レビューのコメント", Tone::Neutral),
        (ReviewState::Dismissed, "取り消されたレビュー", Tone::Neutral),
        (ReviewState::Pending, "未送信のレビュー", Tone::Neutral),
    ];
    for (state, label, tone) in reviews {
        assert_eq!((parts::review(state).label, parts::review(state).tone), (label, tone));
    }
}

#[test]
fn a_label_has_the_colour_it_has_on_github() {
    let of = |name: &str, color: Option<&str>| Label {
        name: name.into(),
        color: color.map(Into::into),
    };
    let labels = [of("bug", Some("d73a4a")), of("plain", None)];
    let shown = nodes(|t| t.row(parts::labels(t, &labels)));
    let badges = all(&shown, "badge");
    assert_eq!(
        (&badges[0]["label"], &badges[0]["color"]),
        (&json!("bug"), &json!("#d73a4a"))
    );
    assert_eq!(
        (&badges[1]["label"], &badges[1]["color"]),
        (&json!("plain"), &Value::Null)
    );
    assert_eq!((&shown[0]["key"], &shown[1]["key"]), (&json!("bug"), &json!("plain")));
}

fn comment(body: &str) -> Comment {
    Comment {
        author: Some("hubot".into()),
        created_at: AT.into(),
        body: body.into(),
        url: Some("https://github.com/o/r/issues/1#issuecomment-1".into()),
        minimized: false,
    }
}

#[test]
fn a_comment_shows_who_wrote_it_when_and_its_text_with_the_copies_of_its_images() {
    let body = format!("見た目：\n\n![一覧]({PRIVATE})\n\n![公開]({PUBLIC})");
    let c = comment(&body);
    let images = BTreeMap::from([
        (PRIVATE.to_owned(), "attachment:1".to_owned()),
        ("https://other".into(), "x".into()),
    ]);
    let shown = nodes(|t| {
        let copy = t.button("返信", "reply").ghost();
        let post = Post::comment(&c)
            .says("がコメント")
            .images(&images)
            .avatar(Some("https://a/b.png"));
        post.head([t.badge("bot")])
            .trailing([copy])
            .children([t.text("👍 2")])
            .draw(t)
    });
    assert_eq!(texts(&shown), ["👍 2", "hubot", "がコメント"]);
    assert_eq!(
        all(&shown, "time")[0],
        json!({ "at": 1_797_958_059_000_u64, "format": "relative" })
    );
    let text = &all(&shown, "markdown")[0];
    assert_eq!(
        (&text["text"], &text["images"]),
        (&json!(body), &json!([[PRIVATE, "attachment:1"]]))
    );
    assert_eq!(all(&shown, "image")[0]["round"], true);
    assert_eq!(all(&shown, "badge")[0]["label"], "bot");
    let buttons = all(&shown, "button");
    assert_eq!(
        (&buttons[0]["label"], &buttons[1]["tooltip"]),
        (&json!("返信"), &json!("GitHub で開く"))
    );
    assert_eq!(buttons[1]["press"]["val"]["val"], json!(c.url));
    let root = shown.last().unwrap();
    assert_eq!((&root["part"]["tag"], &root["key"]), (&json!("card"), &json!(c.url)));
}

#[test]
fn a_comment_hidden_on_github_shows_only_that_it_is_and_one_without_a_text_says_so() {
    let hidden = Comment {
        minimized: true,
        body: "見せない".into(),
        author: None,
        ..comment("")
    };
    let shown = nodes(|t| Post::comment(&hidden).on_task("task").draw(t));
    assert_eq!(texts(&shown), ["不明", "GitHub で非表示にされたコメントです。"]);
    assert_eq!(all(&shown, "markdown"), Vec::<Value>::new());

    let blank = comment(" \n");
    assert_eq!(
        texts(&nodes(|t| Post::comment(&blank).draw(t))),
        ["hubot", "（本文なし）"]
    );
    let issue = |t: &Tree| Post::new(Some("me"), AT, "").empty("説明はありません。").draw(t).id();
    assert_eq!(texts(&nodes(|t| t.column([issue(t)]))), ["me", "説明はありません。"]);

    let tasks = comment("- [ ] 試す");
    let shown = nodes(|t| Post::comment(&tasks).on_task("task").draw(t));
    assert_eq!(all(&shown, "markdown")[0]["onTask"], "task");
}

#[test]
fn a_post_of_a_plugins_own_has_a_link_a_badge_and_links_that_stay_in_gasho_and_folds() {
    let url = "https://github.com/o/r/issues/17";
    let shown = nodes(|t| {
        let post = Post::new(Some("me"), AT, "[#17](https://github.com/o/r/issues/17) と同じ").key("1");
        let post = post
            .url(Some("https://github.com/o/r/pull/2#r1"))
            .look(parts::review(ReviewState::Approved));
        post.links([(url.to_owned(), "open-17")])
            .says("がレビュー")
            .avatar(Some("https://a/b.png"))
            .foldable()
            .draw(t)
    });
    let fold = &all(&shown, "disclosure")[0];
    assert_eq!(
        (&fold["summary"], &fold["open"], &fold["image"]),
        (&json!("me がレビュー"), &json!(true), &json!("https://a/b.png"))
    );
    assert_eq!(all(&shown, "image"), Vec::<Value>::new());
    assert_eq!(texts(&shown), Vec::<String>::new());
    assert_eq!(all(&shown, "badge")[0]["label"], "承認");
    assert_eq!(all(&shown, "button")[0]["tooltip"], "GitHub で開く");
    let links = &all(&shown, "markdown")[0]["links"];
    assert_eq!(links, &json!([[url, { "tag": "action", "val": "open-17" }]]));
}

#[test]
fn a_review_shows_what_it_decided() {
    let review = Review {
        id: Some("PRR_1".into()),
        author: Some("octocat".into()),
        submitted_at: AT.into(),
        state: ReviewState::ChangesRequested,
        body: "ここを直してください。".into(),
        bare: false,
    };
    let shown = nodes(|t| Post::review(&review).draw(t));
    let badge = &all(&shown, "badge")[0];
    assert_eq!(
        (&badge["label"], &badge["tone"]),
        (&json!("修正を依頼"), &json!("warning"))
    );
    assert_eq!(all(&shown, "markdown")[0]["text"], "ここを直してください。");
    assert_eq!(shown.last().unwrap()["key"], "PRR_1");
}

#[test]
fn the_images_pasted_on_github_are_found_as_markdown_draws_them_each_once_and_not_the_links_to_videos() {
    let body = [
        format!("<img width=\"600\" alt=\"ホーム\" src=\"{PRIVATE}\" />"),
        format!("![一覧]({PUBLIC})"),
        VIDEO.to_owned(),
        format!("[開く]({VIDEO})"),
        format!("![もう一度]({PRIVATE})"),
    ];
    assert_eq!(parts::attachment_urls(&body.join("\n\n")), [PRIVATE, PUBLIC]);
    let found = |text: &str| parts::attachment_urls(text).len();
    for text in [
        format!("<IMG SRC={PRIVATE}>"),
        format!("<img\n  src = '{PRIVATE}'>"),
        format!("![]( <{PRIVATE}>)"),
        format!("![題]({PRIVATE} \"説明\")"),
    ] {
        assert_eq!(found(&text), 1, "{text}");
    }
    for text in [
        format!("![一覧]({PRIVATE}0)"),
        format!("![一覧]({PRIVATE}-a)"),
        format!("<img alt=\"a\"> src=\"{PRIVATE}\""),
        format!("<image src=\"{PRIVATE}\">"),
        format!("<img data-src=\"{PRIVATE}\">").replace("data-src", "datasrc"),
        "![一覧](https://github.com/user-attachments/assets/6ccdf6c6)".into(),
    ] {
        assert_eq!(found(&text), 0, "{text}");
    }
}

fn check(name: &str, state: CheckState, started_at: Option<i64>) -> Check {
    Check {
        name: name.into(),
        state,
        url: Some(format!("https://github.com/o/r/runs/{name}")),
        description: None,
        started_at,
    }
}

#[test]
fn the_checks_are_the_last_run_of_each_name_those_that_failed_first_and_then_those_that_run() {
    use CheckState::{Cancelled, Failure, Neutral, Pending, Skipped, Success};
    let checks = [
        check("build", Success, Some(20)),
        check("skip", Skipped, Some(5)),
        // The run before the one that passed.
        check("build", Failure, Some(10)),
        check("deploy", Pending, Some(30)),
        check("lint", Cancelled, Some(1)),
        check("lint", Failure, Some(2)),
        // Run again, and not started yet.
        check("e2e", Failure, Some(40)),
        check("e2e", Pending, None),
        check("note", Neutral, Some(3)),
        check("test", Failure, Some(8)),
    ];
    let shown: Vec<_> = parts::shown_checks(&checks)
        .iter()
        .map(|c| (&*c.name, c.state))
        .collect();
    let want = [
        ("lint", Failure),
        ("test", Failure),
        ("deploy", Pending),
        ("e2e", Pending),
        ("build", Success),
        ("skip", Skipped),
        ("note", Neutral),
    ];
    assert_eq!(shown, want);

    let drawn = nodes(|t| {
        t.disclosure("チェック", [parts::checks(t, &checks)])
            .trailing(parts::check_counts(t, &checks))
    });
    let rows = all(&drawn, "row");
    assert_eq!(
        rows.iter().map(|r| r["title"].as_str().unwrap()).collect::<Vec<_>>(),
        want.map(|(name, _)| name)
    );
    let icon = json!({ "name": "circle-x", "tone": "danger", "label": "失敗" });
    assert_eq!(
        (&rows[0]["icon"], &rows[0]["press"]["val"]["val"]),
        (&icon, &json!("https://github.com/o/r/runs/lint"))
    );
    let counts: Vec<_> = all(&drawn, "badge")
        .iter()
        .map(|b| (b["label"].clone(), b["tone"].clone()))
        .collect();
    let count = |label: &str, tone: &str| (json!(label), json!(tone));
    let want = [
        count("失敗 2", "danger"),
        count("実行中 2", "warning"),
        count("成功 1", "success"),
        count("その他 2", "neutral"),
    ];
    assert_eq!(counts, want);

    let words = [Success, Failure, Pending, Skipped, Cancelled, Neutral].map(|s| parts::check(s).label);
    assert_eq!(words, ["成功", "失敗", "実行中", "スキップ", "取り消し", "中立"]);
}
