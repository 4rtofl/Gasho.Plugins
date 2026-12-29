// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The two parts of the review page, with its counts, its notes and why something could not be read.

use std::rc::Rc;

use gasho_plugin::tree::{Tree, WitTree, to_json};
use gasho_plugin_github_review::hub::lists::Source;
use gasho_plugin_github_review::hub::page::Page;
use gasho_plugin_github_review::hub::servers::{Server, Servers};
use gasho_plugin_github_review::hub::templates::Read;
use serde_json::{Value, json};

use crate::drawn::all;

const UPPER: &str = "レビューを頼まれた Pull request と自分の Pull request";
const LOWER: &str = "対象リポジトリの Pull request";

pub fn pr(repo: &str, number: u32) -> Value {
    json!({
        "repo": repo, "number": number, "title": format!("{repo} の {number}"), "url": format!("https://github.com/{repo}/pull/{number}"),
        "state": "open", "author": "octocat", "createdAt": "2026-11-17T12:00:00Z", "comments": 2, "branch": format!("feat/{number}"),
        "labels": [{ "name": "bug", "color": "d73a4a" }], "checks": "success", "review": "review_required",
        "place": { "primary": "/work/app" },
    })
}

fn source(name: &str) -> Source {
    Source {
        server: Server {
            id: format!("id-{name}"),
            name: name.into(),
            can_launch: true,
        },
        ..Source::default()
    }
}

/// A working server whose list came.
fn listed(name: &str, list: Value) -> Source {
    let listing: gasho_plugin_github_review::hub::listing::Listing = serde_json::from_value(list).unwrap();
    Source {
        watched: Some(listing.watched.clone()),
        listing: Some(Rc::new(listing)),
        ..source(name)
    }
}

fn failed(name: &str, watched: Option<&[&str]>) -> Source {
    Source {
        error: Some("API rate limit exceeded".into()),
        watched: watched.map(|w| w.iter().map(|p| (*p).to_owned()).collect()),
        ..source(name)
    }
}

fn page(sources: Vec<Source>) -> Page {
    Page {
        servers: Servers {
            ready: sources.iter().map(|s| s.server.clone()).collect(),
            others: Vec::new(),
        },
        sources,
        sessions: Vec::new(),
        templates: Read::default(),
        query: "is:open".into(),
        now: 1_795_143_600_000,
        utc_offset: 540,
        narrow: false,
    }
}

fn draw(page: &Page) -> WitTree {
    let t = Tree::new();
    t.finish(page.draw(&t))
}

#[test]
fn both_parts_say_how_many_there_are_and_how_many_more() {
    let mut nowhere = pr("x/y", 4);
    nowhere["place"] = Value::Null;
    let mut kept = pr("4rtofl/lib", 3);
    kept["place"] = json!({ "primary": "/work/lib", "worktree": { "path": "/work/review-3", "review": true } });
    let list = json!({
        "watched": ["/work/app"], "requested": [pr("4rtofl/app", 7), nowhere], "requestedMore": 5,
        "repos": [
            { "repo": "4rtofl/app", "watched": true, "prs": [pr("4rtofl/app", 8), pr("4rtofl/app", 7)], "total": 60, "kept": [] },
            { "repo": "4rtofl/empty", "watched": true, "prs": [], "total": 0, "kept": [] },
            { "repo": "4rtofl/lib", "watched": false, "prs": [], "total": 0, "kept": [kept] },
        ],
    });
    let page = page(vec![listed("mac", list)]);
    let tree = draw(&page);
    let upper = all(&tree).section(UPPER);
    assert_eq!(
        upper.rows().iter().map(|r| r.0).collect::<Vec<_>>(),
        ["4rtofl/app の 7"]
    );
    assert!(upper.says("1 件"));
    assert!(upper.says("ほかに、clone が Claude Code の信頼しているフォルダーに無いリポジトリの 1 件は、worktree を作れないので出していません。"));
    assert!(
        upper.says(
            "まだ読んでいないものが 5 件あります（clone があるかは分かりません）。検索の語で絞り込んでください。"
        )
    );

    let lower = all(&tree).section(LOWER);
    let rows: Vec<_> = lower.rows().iter().map(|r| r.0).collect();
    assert_eq!(rows, ["4rtofl/app の 8", "4rtofl/app の 7", "4rtofl/lib の 3"]);
    assert!(lower.says("3 件"));
    assert!(lower.says("ほかに 58 件あります。検索の語で絞り込んでください。"));
    assert!(
        lower
            .section("4rtofl/empty")
            .says("検索の語に合う Pull request はありません。")
    );
    assert!(
        lower
            .section("4rtofl/lib")
            .says("対象リポジトリではありませんが、Pull request の worktree があります")
    );
}

#[test]
fn a_repository_whose_pull_requests_give_way_to_newer_ones_says_so() {
    let many: Vec<Value> = (1..=50).map(|n| pr("4rtofl/app", n)).collect();
    let mut old = pr("4rtofl/old", 1);
    old["createdAt"] = json!("2020-01-01T00:00:00Z");
    let list = json!({ "watched": ["/a", "/b"], "repos": [
        { "repo": "4rtofl/app", "watched": true, "prs": many, "total": 50 },
        { "repo": "4rtofl/old", "watched": true, "prs": [old], "total": 1 },
    ] });
    let tree = draw(&page(vec![listed("mac", list)]));
    assert!(all(&tree).section("4rtofl/old").says("この repo の 1 件は、ほかの repo のものを先に出しているので、ここには出していません。検索の語で絞り込んでください。"));
}

#[test]
fn while_the_lists_are_read_it_says_neither_a_count_nor_that_there_is_nothing() {
    let tree = draw(&page(vec![source("mac")]));
    let shown = all(&tree);
    assert!(!shown.mentions(" 件"));
    assert!(!shown.mentions("ありません"));
    assert!(!shown.mentions("対象リポジトリを選ぶと"));
    assert_eq!(shown.texts().iter().filter(|t| **t == "読み込み中…").count(), 2);

    // The list of one working server shows while another's is read.
    let list = json!({ "watched": ["/work/app"], "requested": [pr("4rtofl/app", 7)] });
    let tree = draw(&page(vec![listed("mac", list), source("linux")]));
    assert_eq!(all(&tree).section(UPPER).rows().len(), 1);
    assert!(all(&tree).section(LOWER).says("読み込み中…"));
}

#[test]
fn with_no_repository_watched_it_offers_to_choose_some() {
    let mut page = page(vec![listed("mac", json!({}))]);
    let tree = draw(&page);
    assert!(all(&tree).says("検索の語に合う、レビューを頼まれた Pull request も、自分の Pull request もありません。"));
    assert!(all(&tree).says("対象リポジトリを選ぶと、そのリポジトリの Pull request をここに出します。"));
    assert_eq!(all(&tree).button("対象リポジトリを選ぶ"), Some(true));
    page.query.clear();
    assert!(all(&draw(&page)).says("レビューを頼まれた Pull request も、自分の Pull request もありません。"));
}

#[test]
fn it_says_why_for_each_working_server_when_none_can_read_and_offers_nothing_to_press() {
    let mut page = page(Vec::new());
    page.servers.others = vec![
        ("mac".into(), "gasho-daemon を更新してください。".into()),
        ("linux".into(), "working server がオフラインです。".into()),
    ];
    let tree = draw(&page);
    let shown = all(&tree);
    assert!(shown.says("使える working server がありません"));
    assert!(shown.says("mac：gasho-daemon を更新してください。"));
    assert!(shown.says("linux：working server がオフラインです。"));
    assert!(
        shown
            .section(LOWER)
            .says("読めませんでした（理由は上に出しています）。")
    );
    assert_eq!(shown.button("更新"), Some(false));
    assert_eq!(shown.button("対象リポジトリ"), Some(false));
}

#[test]
fn what_could_not_be_read_is_said_with_the_name_of_its_working_server_when_there_are_several() {
    let errors = json!({ "watched": ["/work/app"], "errors": ["4rtofl/old: Could not resolve to a Repository"] });
    let tree = draw(&page(vec![
        listed("mac", json!({ "watched": ["/a"] })),
        listed("linux", errors.clone()),
    ]));
    assert!(all(&tree).says("読めなかったものがあります"));
    assert!(all(&tree).says("linux：4rtofl/old: Could not resolve to a Repository"));
    assert!(all(&draw(&page(vec![listed("mac", errors)]))).says("4rtofl/old: Could not resolve to a Repository"));

    // A read that failed leaves the list from before it, with why.
    let mut kept = listed("mac", json!({ "watched": ["/a"], "requested": [pr("4rtofl/app", 7)] }));
    kept.error = Some("API rate limit exceeded".into());
    let tree = draw(&page(vec![kept]));
    assert!(all(&tree).says("API rate limit exceeded"));
    assert_eq!(all(&tree).section(UPPER).rows().len(), 1);
}

#[test]
fn the_repositories_watched_are_named_when_their_list_could_not_be_read() {
    let tree = draw(&page(vec![failed("mac", Some(&["/work/app"]))]));
    assert!(
        all(&tree)
            .section(UPPER)
            .says("読めませんでした（理由は上に出しています）。")
    );
    let repo = all(&tree).section("app");
    assert!(repo.says("この対象リポジトリの Pull request を読めませんでした（理由は上に出しています）。"));
    assert!(repo.says("/work/app"));
    let several = draw(&page(vec![
        failed("mac", Some(&["/work/app"])),
        listed("linux", json!({ "watched": ["/b"] })),
    ]));
    assert!(all(&several).section("app").says("/work/app（mac）"));
    let unknown = draw(&page(vec![failed("mac", None)]));
    assert!(
        all(&unknown)
            .section(LOWER)
            .says("対象リポジトリの Pull request を読めませんでした（理由は上に出しています）。")
    );
}

/// 10,000 nodes and 4 MiB are what an app takes; a tree of more nodes fails as it is made.
#[test]
fn two_hundred_pull_requests_with_worktrees_on_two_working_servers_fit_in_a_tree() {
    let many = |machine: &str, repo: &str, from: u32| -> Vec<Value> {
        let of = |n: u32| {
            let mut pr = pr(repo, n);
            pr["title"] = json!("題".repeat(120));
            pr["fork"] = json!(true);
            pr["conflict"] = json!(true);
            pr["head"] = json!("0123456789");
            pr["mark"] = json!({ "verdict": "mergeable", "sha": "0123456789", "url": "u" });
            pr["labels"] = (0..10)
                .map(|i| json!({ "name": format!("ラベル {i}"), "color": "d73a4a" }))
                .collect();
            pr["place"] = json!({
                "primary": "/work/app", "worktree": { "path": format!("/work/{machine}/review-{n}"), "review": true },
                "cleanup": { "kind": "merge", "done": true, "problem": "変更が残っています。" },
            });
            pr
        };
        (from..from + 50).map(of).collect()
    };
    let list = |machine: &str| {
        let kept: Vec<Value> = (0..2)
            .map(|i| json!({ "repo": format!("k/{i}"), "watched": false, "kept": many(machine, &format!("k/{i}"), 1) }))
            .collect();
        let mut repos =
            vec![json!({ "repo": "4rtofl/app", "watched": true, "total": 50, "prs": many(machine, "4rtofl/app", 1) })];
        repos.extend(kept);
        listed(
            machine,
            json!({ "watched": ["/work/app"], "requested": many(machine, "4rtofl/up", 1), "repos": repos }),
        )
    };
    let tree = draw(&page(vec![list("mac"), list("linux")]));
    assert_eq!(all(&tree).rows().len(), 200);
    let bytes = to_json(&tree).to_string().len();
    assert!(bytes < 3 << 20, "{bytes} bytes, {} nodes", tree.nodes.len());
}
