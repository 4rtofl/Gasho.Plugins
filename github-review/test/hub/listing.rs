// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The rows the page makes of the lists of the working servers.

use gasho_plugin_github_review::hub::listing::{Item, Listing, SEARCH_LIMIT, merge_ordered, page_items};
use serde_json::{Value, json};

/// A pull request of o/r, as a daemon part gives it.
fn pr(number: u32, over: Value) -> Value {
    let mut pr = json!({
        "repo": "o/r", "number": number, "title": format!("t{number}"), "url": format!("https://github.com/o/r/pull/{number}"),
        "state": "open", "labels": [], "comments": 0, "branch": format!("feat/{number}"),
    });
    pr.as_object_mut().unwrap().extend(over.as_object().unwrap().clone());
    pr
}

fn listing(over: Value) -> Listing {
    serde_json::from_value(over).unwrap()
}

fn at(primary: &str) -> Value {
    json!({ "place": { "primary": primary } })
}

/// The number of a row, with the working servers it is on.
fn places(items: &[Item]) -> Vec<(u32, Vec<(&str, &str)>)> {
    items
        .iter()
        .map(|i| {
            let spots = i.spots.iter();
            (
                i.pr.number,
                spots.map(|s| (s.machine.as_str(), s.place.primary.as_str())).collect(),
            )
        })
        .collect()
}

#[test]
fn working_servers_that_watch_different_repositories_make_one_list_in_one_order_up_to_the_limit() {
    let of = |n: u32, primary: &str| {
        let mut over = at(primary);
        over["order"] = json!(-f64::from(n));
        pr(n, over)
    };
    // 7 and 3 are mine, watched on A only; 5 on B only; 6 is watched on both.
    let a = listing(json!({ "requested": [of(7, "/a/r"), of(6, "/a/r"), of(3, "/a/r")] }));
    let b = listing(json!({ "requested": [of(6, "/b/r"), of(5, "/b/r")] }));
    let page = page_items(&[("A", &a), ("B", &b)], "");
    let want = vec![
        (7, vec![("A", "/a/r")]),
        (6, vec![("A", "/a/r"), ("B", "/b/r")]),
        (5, vec![("B", "/b/r")]),
        (3, vec![("A", "/a/r")]),
    ];
    assert_eq!(places(&page.requested), want);

    // A review worktree of it on the working server that does not watch it is still a place to open it.
    let a = listing(json!({ "requested": [of(7, "/a/r")] }));
    let there = json!({ "place": { "primary": "/b/r", "worktree": { "path": "/b/review-7", "review": true } } });
    let b = listing(
        json!({ "repos": [{ "repo": "o/r", "watched": false, "prs": [], "total": 0, "kept": [pr(7, there)] }] }),
    );
    let seen = page_items(&[("A", &a), ("B", &b)], "");
    assert_eq!(places(&seen.requested), [(7, vec![("A", "/a/r"), ("B", "/b/r")])]);

    // 50 on each, 25 of them the same: 75 in all, 50 shown, and what is left of them counted with what GitHub left out.
    let run = |from: u32, primary: &str| (0..50).map(|i| of(from - i, primary)).collect::<Vec<_>>();
    let a = listing(json!({ "requested": run(200, "/a/r"), "requestedMore": 3 }));
    let b = listing(json!({ "requested": run(175, "/b/r"), "requestedMore": 8 }));
    let full = page_items(&[("A", &a), ("B", &b)], "");
    assert_eq!(full.requested.len(), SEARCH_LIMIT);
    assert_eq!(full.requested[0].pr.number, 200);
    assert_eq!(full.requested[49].pr.number, 151);
    assert_eq!(full.requested_more, 8 + 25);

    // Rows of a working server that gives no order keep the order of each list.
    assert_eq!(merge_ordered(&[vec![1, 2], vec![3]], |_| None), [1, 2, 3]);
    let ranked = merge_ordered(&[vec![(0, 2)], vec![(1, 1)], vec![(2, 2)]], |(_, r)| Some(f64::from(r)));
    assert_eq!(ranked, [(1, 1), (0, 2), (2, 2)]);
}

#[test]
fn a_pull_request_listed_by_several_working_servers_shows_once_and_one_without_a_clone_anywhere_is_left_out() {
    // Both working servers watch o/r: what GitHub found there counts once.
    let a = listing(json!({
        "watched": ["/a/r"],
        "requested": [pr(1, at("/a/r")), pr(4, json!({ "repo": "x/y" }))],
        "requestedMore": 5,
        "repos": [{ "repo": "o/r", "watched": true, "prs": [pr(1, at("/a/r")), pr(2, at("/a/r"))], "total": 60, "kept": [] }],
    }));
    let worktree = |n: u32, path: &str| json!({ "place": { "primary": "/b/r", "worktree": { "path": path, "branch": format!("feat/{n}"), "review": true } } });
    let mut merged = worktree(3, "/b/review-3");
    merged["state"] = json!("merged");
    let b = listing(json!({
        "watched": ["/b/r"],
        "requested": [pr(1, worktree(1, "/b/review-1"))],
        "requestedMore": 5,
        "repos": [{ "repo": "O/R", "watched": true, "prs": [pr(2, at("/b/r"))], "total": 60, "kept": [pr(3, merged)] }],
    }));
    let page = page_items(&[("A", &a), ("B", &b)], "is:open");
    assert_eq!(places(&page.requested), [(1, vec![("A", "/a/r"), ("B", "/b/r")])]);
    let paths: Vec<_> = page.requested[0]
        .spots
        .iter()
        .map(|s| s.place.worktree.as_ref().map(|w| w.path.as_str()))
        .collect();
    assert_eq!(paths, [None, Some("/b/review-1")]);
    assert_eq!(page.requested[0].pr.place, None);

    let [group] = &page.groups[..] else {
        panic!("one repository")
    };
    assert_eq!((group.repo.as_str(), group.watched, group.total), ("o/r", true, 60));
    let shown: Vec<_> = group.items.iter().map(|i| (i.pr.number, i.spots.len())).collect();
    assert_eq!(shown, [(1, 2), (2, 2), (3, 1)]);
    // #4 was read but has no clone anywhere; 5 more found.
    assert_eq!(
        (page.requested_no_clone, page.requested_more, page.watched_more),
        (1, 5, 58)
    );
}

#[test]
fn the_lower_part_shows_the_newest_of_all_the_watched_repositories() {
    let many = |repo: &str, from: u32| {
        let of = |n: u32| {
            let day = 1 + n % 31;
            pr(
                n,
                json!({
                    "repo": repo, "url": format!("https://github.com/{repo}/pull/{n}"), "createdAt": format!("2026-10-{day:02}T00:00:00Z"),
                    "place": { "primary": format!("/c/{repo}") },
                }),
            )
        };
        let prs: Vec<Value> = (from..from + 30).map(of).collect();
        json!({ "repo": repo, "watched": true, "prs": prs, "total": 30, "kept": [] })
    };
    let c = listing(json!({ "repos": [many("p/a", 0), many("p/b", 30)] }));
    let page = page_items(&[("C", &c)], "");
    let shown: Vec<&Item> = page.groups.iter().flat_map(|g| &g.items).collect();
    assert_eq!((shown.len(), page.watched_more), (50, 10));
    let oldest = shown.iter().map(|i| &i.pr.created_at).min().unwrap();
    let left = c
        .repos
        .iter()
        .flat_map(|r| &r.prs)
        .filter(|p| shown.iter().all(|i| i.pr.url != p.url));
    assert!(left.into_iter().all(|p| p.created_at <= *oldest));
}

#[test]
fn the_list_of_the_daemon_part_of_another_version_still_makes_rows() {
    // 1.38.0's: neither kept, total nor hidden, and something of its own.
    let before = listing(json!({
        "watched": ["/a/r"], "requested": [pr(1, at("/a/r"))], "requestedMore": 2,
        "repos": [{ "repo": "o/r", "watched": true, "prs": [pr(1, at("/a/r"))] }], "watchedMore": 3, "errors": [],
    }));
    let page = page_items(&[("m", &before)], "is:open");
    assert_eq!((page.requested.len(), page.requested_more), (1, 2));
    assert_eq!((page.groups[0].items.len(), page.groups[0].total), (1, 0));
}

/// The lists the daemon part of the TypeScript gave (test/samples, which the daemon part in Rust gives too) are read
/// whole: what is said of a pull request there is what the page has.
#[test]
fn the_lists_recorded_of_the_daemon_part_are_read_whole() {
    let mut read = 0;
    for file in std::fs::read_dir("test/samples").unwrap() {
        let path = file.unwrap().path();
        let sample: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        for call in sample["calls"].as_array().unwrap() {
            let answer = &call["result"]["answer"];
            if call["method"] != "list" || !answer.is_object() {
                continue;
            }
            let list = listing(answer.clone());
            let requested = answer["requested"].as_array().unwrap();
            assert_eq!(list.requested.len(), requested.len(), "{path:?}");
            for (pr, raw) in list.requested.iter().zip(requested) {
                assert_eq!(pr.url, raw["url"]);
                assert_eq!(pr.mark.is_some(), raw["mark"].is_object());
                assert_eq!(pr.checks.is_some(), raw["checks"].is_string());
                assert_eq!(pr.review.is_some(), raw["review"].is_string());
                assert_eq!(pr.place.is_some(), raw["place"].is_object());
            }
            read += 1;
        }
    }
    assert!(read > 20, "only {read} lists");
}
