// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The cards of a working server, and the columns its board plugins put them in (the method `cards`).

use gasho_plugin_kanban::card::{Card, Column, Mark, Reason};
use serde_json::{Value, json};

mod server;

use server::{Repo, call, card, cards, labels, managed, pr, repo, save, server, session};

fn column(c: &Card) -> &'static str {
    c.column.id()
}

fn reason(c: &Card) -> (Option<&str>, Option<&str>) {
    let reason = c.reason.as_ref();
    (reason.map(|r| r.text.as_str()), reason.and_then(|r| r.error.as_deref()))
}

#[test]
fn a_worktree_without_a_pull_request_a_pull_request_without_a_worktree_and_the_primary_checkout_only_when_needed() {
    let mut r = Repo {
        trees: vec![("/r/wt-a", "a", Some("feat/2-a")), ("/r/wt-b", "b", Some("feat/3-b"))],
        open: vec![pr(9, "feat/9-c", "C")],
        closed: vec![pr(4, "feat/3-b", "B")],
        ..repo("r")
    };
    r.open[0]["isDraft"] = true.into();
    r.open[0]["updatedAt"] = "2026-01-01T00:00:00Z".into();
    r.closed[0]["state"] = "MERGED".into();
    r.closed[0]["headRefOid"] = "b".into();
    let host = server(&[r], &[]);
    let shown = |c: &Card| {
        let pr = c.state.pr.as_ref();
        json!([
            c.state.label,
            c.state.title,
            c.state.issue,
            pr.map(|p| &p.state),
            pr.map(|p| p.draft),
            column(c)
        ])
    };
    let now = cards(&host);
    assert_eq!(
        now.cards.iter().map(shown).collect::<Vec<_>>(),
        [
            json!(["wt-a", "feat/2-a", 2, null, null, "mine"]),
            json!(["wt-b", "B", 3, "merged", false, "mine"]),
            json!(["PR #9", "C", 9, "open", true, "mine"]),
        ]
    );
    assert_eq!(
        (now.watched.clone(), now.read.clone()),
        (vec!["/r/r".into()], vec!["/r/r".into()])
    );
    assert_eq!(now.updated_at, Some(server::NOW));

    // The primary checkout shows while a session there works or awaits an answer; an idle one does not bring it.
    host.sessions(&[session("s", "/r/r", "idle")]);
    assert_eq!(labels(&cards(&host)), ["wt-a", "wt-b", "PR #9"]);
    host.sessions(&[managed("s", "/r/r/src", "busy", 1)]);
    let busy = cards(&host);
    let primary = card(&busy, "r");
    assert!(primary.state.primary);
    assert_eq!(primary.state.sessions[0].session_id, "s");
    assert!(primary.state.sessions[0].managed);
}

#[test]
fn a_fork_s_pull_request_and_one_merged_before_are_not_the_worktree_s_and_a_review_worktree_has_the_one_it_is_for() {
    let mut r = Repo {
        trees: vec![
            ("/r/wt-b", "new", Some("feat/3-b")),
            ("/r/review-8", "c", Some("feat/8-c")),
        ],
        // From my fork's main: not the primary checkout's.
        open: vec![pr(9, "main", "t")],
        closed: vec![pr(4, "feat/3-b", "B")],
        reviews: json!({ "pr8": { "number": 8, "title": "Someone's", "url": "https://github.com/o/r/pull/8", "state": "OPEN", "isDraft": true } }),
        ..repo("r")
    };
    r.open[0]["isCrossRepository"] = true.into();
    r.closed[0]["state"] = "MERGED".into();
    r.closed[0]["headRefOid"] = "old".into();
    let host = server(&[r], &[]);
    host.sessions(&[session("s", "/r/r", "busy")]);
    let shown = |c: &Card| {
        let pr = c.state.pr.as_ref();
        json!([
            c.state.label,
            c.state.title,
            pr.map(|p| p.number),
            pr.map(|p| &p.state),
            pr.map(|p| p.draft),
            c.state.review
        ])
    };
    assert_eq!(
        cards(&host).cards.iter().map(shown).collect::<Vec<_>>(),
        [
            json!(["wt-b", "feat/3-b", null, null, null, false]),
            json!(["review-8", "Someone's", 8, "open", true, true]),
            json!(["r", "main", null, null, null, false]),
            json!(["PR #9", "t", 9, "open", false, false]),
        ]
    );
}

#[test]
fn sessions_go_to_the_deepest_worktree_that_holds_their_folder_across_the_repositories() {
    let outer = Repo {
        trees: vec![("/r/wt-a", "a", Some("feat/2-a"))],
        ..repo("r")
    };
    let inner = Repo {
        trees: vec![("/r/wt-a/in/wt", "b", Some("x"))],
        ..repo("in")
    };
    let host = server(&[outer, inner], &[]);
    host.sessions(&[
        managed("a", "/r/wt-a/src", "busy", 1),
        session("b", "/r/wt-a", "unknown"),
        session("c", "/r/wt-a/in/wt", "waiting"),
        session("d", "/r/wt-another", "busy"),
    ]);
    let now = cards(&host);
    let ids = |label| -> Vec<String> {
        let sessions = &card(&now, label).state.sessions;
        sessions.iter().map(|s| s.session_id.clone()).collect()
    };
    assert_eq!(labels(&now), ["wt-a", "wt"]);
    assert_eq!((ids("wt-a"), ids("wt")), (vec!["a".to_owned()], vec!["c".to_owned()]));
}

const MINE: &str = r#"export const state = (c) => ({ column: "review", reason: ` PR #${c.pr?.number} `, actions: [{ label: " レビューする ", text: `/review ${c.pr?.number}` }] });"#;

/// The card wt-a of a repository that uses `plugin`.
fn placed(plugin: &'static str, code: &str) -> Card {
    let r = Repo {
        trees: vec![("/r/wt-a", "a", Some("feat/2-a"))],
        open: vec![pr(1, "feat/2-a", "t")],
        plugin: Some(plugin),
        ..repo("r")
    };
    let file = format!("{plugin}/index.ts");
    let files: &[(&str, &str)] = if code.is_empty() { &[] } else { &[(&file, code)] };
    let host = server(&[r], files);
    card(&cards(&host), "wt-a").clone()
}

// 完了の条件 2
#[test]
fn a_card_goes_in_the_column_its_board_plugin_gives_with_its_instructions_and_in_the_first_one_when_it_fails() {
    let mine = placed("mine", MINE);
    assert_eq!((column(&mine), reason(&mine)), ("review", (Some("PR #1"), None)));
    let [action] = &mine.actions[..] else {
        panic!("{:?}", mine.actions)
    };
    assert_eq!(
        (action.label.as_str(), action.start.as_str()),
        ("レビューする", "/review 1")
    );

    let failed = |name: &'static str, code: &str| {
        let card = placed(name, code);
        assert_eq!(
            (column(&card), card.actions.len(), card.marks.len()),
            ("mine", 0, 0),
            "{name}"
        );
        let text = format!("列を決められませんでした（{name}）");
        assert_eq!(reason(&card).0, Some(text.as_str()));
        reason(&card).1.unwrap().to_owned()
    };
    // An instruction that would send nothing makes the card fail as a whole, so that the plugin's mistake shows.
    assert_eq!(
        failed(
            "blank",
            r#"export const state = () => ({ column: "agent", actions: [{ label: "送る", text: " " }] });"#
        ),
        "state が返した指示を使えません：actions のそれぞれに、空でない label と text が要ります。"
    );
    assert_eq!(
        failed("throws", r#"export const state = () => { throw new Error("boom"); };"#),
        "state が失敗しました：boom"
    );
    assert_eq!(
        failed("odd", r#"export const state = () => ({ column: "later" });"#),
        "state が知らない列を返しました：later"
    );
    // The person puts cards in Blocked, not a plugin.
    assert_eq!(
        failed("blocks", r#"export const state = () => ({ column: "blocked" });"#),
        "state が知らない列を返しました：blocked"
    );
    assert_eq!(
        failed(
            "marks",
            r#"export const state = () => ({ column: "github", marks: [{ text: " " }] });"#
        ),
        "state が返した印を使えません：marks のそれぞれに、空でない text が要ります。"
    );
    assert!(failed("empty", "export const x = 1;").contains("state"));
    assert!(failed("gone", "").contains("置き場に gone/index.ts がありません"));
}

#[test]
fn a_card_has_the_marks_its_board_plugin_gives() {
    let code = r#"export const state = () => ({ column: "github", marks: [{ text: " dev1 デプロイ中 ", detail: " since 10:00 ", active: true }, { text: "dev2", active: "yes" }] });"#;
    let mark = |text: &str, detail: Option<&str>, active| Mark {
        text: text.into(),
        detail: detail.map(Into::into),
        active,
    };
    assert_eq!(
        placed("marks", code).marks,
        [
            mark("dev1 デプロイ中", Some("since 10:00"), true),
            mark("dev2", None, false)
        ]
    );
}

#[test]
fn a_text_too_long_to_show_or_to_send_is_left_out() {
    let code = r#"const x = (n) => "x".repeat(n);
export const state = () => ({
  column: "agent",
  reason: x(2001),
  marks: [{ text: x(2001) }, { text: "a", detail: x(20001) }, { text: "b", detail: x(20000) }],
  actions: [{ label: "long", text: x(20001) }, { label: "fits", text: x(20000) }],
});"#;
    let card = placed("long", code);
    assert_eq!((column(&card), reason(&card)), ("agent", (None, None)));
    let marks: Vec<_> = card
        .marks
        .iter()
        .map(|m| (m.text.as_str(), m.detail.as_ref().map(String::len)))
        .collect();
    assert_eq!(marks, [("a", None), ("b", Some(20_000))]);
    assert_eq!(
        card.actions.iter().map(|a| a.label.as_str()).collect::<Vec<_>>(),
        ["fits"]
    );
    // The text itself stays: the hub part gets how it begins.
    assert_eq!(card.actions[0].start.len(), 200);
}

#[test]
fn a_board_plugin_gets_the_card_with_its_keys_in_the_order_they_always_had_and_what_its_fetch_gave() {
    let r = Repo {
        trees: vec![("/r/wt-a", "a", Some("feat/2-a"))],
        open: vec![{
            let mut p = pr(1, "feat/2-a", "t");
            p["updatedAt"] = "2026-01-01T00:00:00Z".into();
            p["isDraft"] = true.into();
            p
        }],
        plugin: Some("tells"),
        ..repo("r")
    };
    let code = r#"export const fetch = async () => ({ ci: "pending" });
export const state = (c, f) => ({ column: f?.ci === "pending" ? "github" : "mine", reason: JSON.stringify(c) });"#;
    let host = server(&[r], &[("tells/index.ts", code)]);
    host.sessions(&[managed("s", "/r/wt-a", "busy", 1)]);
    let now = cards(&host);
    let card = card(&now, "wt-a");
    assert_eq!(column(card), "github");
    assert_eq!(
        reason(card).0,
        Some(
            r#"{"id":"o/r:/r/wt-a","repo":"o/r","label":"wt-a","path":"/r/wt-a","branch":"feat/2-a","title":"t","issue":2,"pr":{"number":1,"url":"https://github.com/o/r/pull/1","state":"open","draft":true},"updatedAt":"2026-01-01T00:00:00Z","sessions":[{"sessionId":"s","status":"busy","managed":true}]}"#
        )
    );
}

#[test]
fn the_headings_come_from_the_board_plugins_that_have_them_or_say_why_not() {
    let with = |name, plugin| Repo { plugin, ..repo(name) };
    let state = r#"export const state = () => ({ column: "mine" });"#;
    let code = |headings: &str| format!("{state}\nexport const headings = {headings};");
    let host = server(
        &[
            with("a", Some("stacks")),
            with("b", Some("throws")),
            with("c", Some("odd")),
            with("d", Some("plain")),
            with("e", None),
        ],
        &[
            (
                "stacks/index.ts",
                &code(r#"(r) => [{ label: " dev1 ", text: `of ${r.repo}`, at: 5, active: false }]"#),
            ),
            ("throws/index.ts", &code(r#"() => { throw new Error("boom"); }"#)),
            ("odd/index.ts", &code(r#"() => [{ text: "no label" }]"#)),
            ("plain/index.ts", state),
        ],
    );
    let now = cards(&host);
    let shown: Vec<Value> = now
        .headings
        .iter()
        .map(|h| json!([h.repo, h.path, h.plugin, h.headings, h.error]))
        .collect();
    assert_eq!(
        shown,
        [
            json!(["o/a", "/r/a", "stacks", [{ "label": "dev1", "text": "of o/a", "at": 5.0 }], null]),
            json!(["o/b", "/r/b", "throws", [], "headings が失敗しました：boom"]),
            json!([
                "o/c",
                "/r/c",
                "odd",
                [],
                "headings が返した見出しを使えません：それぞれに、空でない label が要ります。"
            ]),
        ]
    );
}

// 完了の条件 10
#[test]
fn a_card_put_in_blocked_goes_there_with_what_its_board_plugin_gave_and_back_once_taken_out() {
    let r = Repo {
        trees: vec![("/r/wt-a", "a", Some("feat/2-a"))],
        open: vec![pr(9, "feat/9-c", "C")],
        plugin: Some("mine"),
        ..repo("r")
    };
    let host = server(&[r], &[("mine/index.ts", MINE)]);
    let card_a = json!({ "primary": "/r/r", "path": "/r/wt-a", "note": "レビューの返事" });
    call(&host, "block", card_a.clone()).unwrap();
    call(&host, "block", json!({ "primary": "/r/r", "pr": 9, "note": "" })).unwrap();
    let now = cards(&host);
    let a = card(&now, "wt-a");
    let blocked = a.blocked.as_ref().unwrap();
    assert_eq!((a.column, blocked.note.as_str()), (Column::Blocked, "レビューの返事"));
    assert_eq!(
        (blocked.path.as_deref(), blocked.pr, blocked.at),
        (Some("/r/wt-a"), None, server::NOW as f64)
    );
    assert_eq!(
        (a.reason.clone(), a.actions.len()),
        (
            Some(Reason {
                text: "PR #undefined".into(),
                error: None
            }),
            1
        )
    );
    assert_eq!(card(&now, "PR #9").column, Column::Blocked);
    call(&host, "unblock", card_a).unwrap();
    assert_eq!(card(&cards(&host), "wt-a").column, Column::Review);
}

// 完了の条件 11
#[test]
fn what_could_not_be_read_comes_with_the_cards() {
    let r = Repo {
        trees: vec![("/r/wt-a", "a", Some("feat/2-a"))],
        plugin: Some("broken"),
        ..repo("r")
    };
    let host = server(&[r], &[("broken/index.ts", "export const state = (")]);
    host.on_github(|_| Err(gasho_plugin::ExecError::exited(1, "", "HTTP 502: Bad Gateway")));
    call(&host, "refresh", Value::Null).unwrap();
    host.advance(std::time::Duration::from_secs(120));
    cards(&host);
    host.run_tasks();
    let now = cards(&host);
    assert_eq!(now.problems.len(), 1);
    assert_eq!(now.problems[0].plugin.as_deref(), Some("broken"));
    assert_eq!(now.errors.len(), 1);
    assert_eq!(
        (now.errors[0].path.as_str(), now.errors[0].repo.as_str()),
        ("/r/r", "o/r")
    );
    // The cards as last read stay.
    assert_eq!(labels(&now), ["wt-a"]);
}

#[test]
fn a_board_plugin_is_asked_again_only_once_what_it_gets_changed() {
    let r = Repo {
        trees: vec![("/r/wt-a", "a", Some("feat/2-a"))],
        plugin: Some("counts"),
        ..repo("r")
    };
    let code = r#"let n = 0;
export const state = (c) => ({ column: "agent", reason: String(++n) });"#;
    let host = server(&[r], &[("counts/index.ts", code)]);
    let times = || -> u32 { reason(card(&cards(&host), "wt-a")).0.unwrap().parse().unwrap() };
    let first = times();
    assert_eq!(times(), first);
    // A session's name and its last activity are nothing `state` gets.
    host.sessions(&[managed("s", "/r/wt-a", "busy", 1)]);
    let busy = times();
    assert_eq!(busy, first + 1);
    host.sessions(&[managed("s", "/r/wt-a", "busy", 2)]);
    assert_eq!(times(), busy);
    host.sessions(&[managed("s", "/r/wt-a", "waiting", 2)]);
    assert_eq!(times(), busy + 1);
    // Saved, it is another plugin.
    save(
        &host,
        "counts/index.ts",
        r#"export const state = () => ({ column: "done" });"#,
    );
    assert_eq!(column(card(&cards(&host), "wt-a")), "done");
}
