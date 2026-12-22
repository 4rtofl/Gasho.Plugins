// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// How the hub part puts the sessions of all working servers in categories (src/categories.rs): the same cases as the
// web part's test/categories.test.ts of plugin API 1, so that the sidebar lists them as it did. The sessions come as
// daemons.sessions gives them, the one used last first; a session's worktree is the one whose sessions name it.

use gasho_plugin::view::{GithubRepo, MachineInfo, Session, Worktree};
use gasho_plugin_session_list_rewind::categories::{Category, categories};

fn machine(id: &str) -> MachineInfo {
    MachineInfo {
        id: id.into(),
        name: id.into(),
    }
}

/// A worktree of `machine`: `repo` is its repository's folder, absent outside a repository; `name` its GitHub
/// repository's name.
fn worktree(m: &MachineInfo, path: &str, repo: Option<&str>, branch: Option<&str>, name: Option<&str>) -> Worktree {
    Worktree {
        machine: m.id.clone(),
        path: path.into(),
        branch: branch.map(Into::into),
        repo: repo.map(Into::into),
        github: name.map(|n| GithubRepo {
            owner: "o".into(),
            name: n.into(),
        }),
        sessions: Vec::new(),
    }
}

/// In its repository's folder, on the branch main, of the GitHub repository named after the folder.
fn repo(m: &MachineInfo, path: &str) -> Worktree {
    let name = path.rsplit('/').next().unwrap();
    worktree(m, path, Some(path), Some("main"), Some(name))
}

/// What daemons gives: the sessions as [id, worktree, last used] in any order (the host gives them the one used last
/// first), and the worktrees with the ids of their sessions.
fn context(machines: &[MachineInfo], worktrees: &[&Worktree], sessions: &[(&str, &Worktree, u64)]) -> Vec<Category> {
    let mut sorted = sessions.to_vec();
    sorted.sort_by_key(|s| std::cmp::Reverse(s.2));
    let worktrees: Vec<Worktree> = worktrees
        .iter()
        .map(|w| {
            let mut w = (*w).clone();
            w.sessions = sessions
                .iter()
                .filter(|(_, sw, _)| sw.machine == w.machine && sw.path == w.path)
                .map(|(id, _, _)| (*id).to_owned())
                .collect();
            w
        })
        .collect();
    let sessions: Vec<Session> = sorted
        .iter()
        .map(|(id, w, _)| Session {
            id: (*id).into(),
            machine: w.machine.clone(),
            agent: "claude".into(),
            cwd: w.path.clone(),
            managed: true,
            status: "idle".into(),
            ..Default::default()
        })
        .collect();
    categories(machines, &sessions, &worktrees)
}

fn ids(cs: &[Category]) -> Vec<String> {
    cs.iter()
        .map(|c| {
            let s: Vec<&str> = c.sessions.iter().map(|s| s.session_id.as_str()).collect();
            format!("{}: {}", c.title, s.join(","))
        })
        .collect()
}

fn key(w: &Worktree) -> (String, String) {
    (w.machine.clone(), w.path.clone())
}

#[test]
fn one_category_per_repository_the_one_used_last_first_and_its_sessions_too() {
    let mac = machine("mac");
    let gasho = repo(&mac, "/repos/Gasho");
    let plugins = repo(&mac, "/repos/GashoPlugins");
    let got = context(
        std::slice::from_ref(&mac),
        &[&gasho, &plugins],
        &[
            ("a", &gasho, 100),
            ("b", &plugins, 300),
            ("c", &gasho, 200),
            ("d", &plugins, 50),
        ],
    );
    assert_eq!(ids(&got), ["GashoPlugins: b,d", "Gasho: c,a"]);
    // The id stays whatever the order: the working server and the repository's folder.
    assert_eq!(
        got.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
        ["mac\u{1f}/repos/GashoPlugins", "mac\u{1f}/repos/Gasho"]
    );
    // One working server: no name after the title. The hint tells where it is.
    assert_eq!(got[0].description, None);
    assert_eq!(got[0].hint, "mac · /repos/GashoPlugins");
    // All in one worktree: no second line.
    assert!(got.iter().all(|c| c.sessions.iter().all(|s| s.description.is_none())));
}

#[test]
fn the_worktrees_of_a_repository_are_one_category_and_then_each_session_tells_its_worktrees_branch() {
    let mac = machine("mac");
    let gasho = repo(&mac, "/repos/Gasho");
    let feat = worktree(
        &mac,
        "/tmp/wt/feat",
        Some("/repos/Gasho"),
        Some("feat/x"),
        Some("Gasho"),
    );
    let detached = worktree(&mac, "/tmp/wt/detached", Some("/repos/Gasho"), None, Some("Gasho"));
    let got = context(
        std::slice::from_ref(&mac),
        &[&feat, &gasho, &detached],
        &[("a", &feat, 300), ("b", &gasho, 200), ("c", &detached, 100)],
    );
    assert_eq!(ids(&got), ["Gasho: a,b,c"]);
    // HEAD detached: the folder's name.
    assert_eq!(
        got[0]
            .sessions
            .iter()
            .map(|s| s.description.as_deref())
            .collect::<Vec<_>>(),
        [Some("feat/x"), Some("main"), Some("detached")]
    );
    // "＋" starts in the main worktree (the repository's folder), even though another was used last.
    assert_eq!(got[0].launch, Some(key(&gasho)));
}

#[test]
fn without_its_main_worktree_a_bare_repository_the_categorys_plus_starts_in_the_worktree_used_last() {
    let mac = machine("mac");
    let a = worktree(&mac, "/srv/app/a", Some("/srv/app.git"), Some("a"), Some("app"));
    let b = worktree(&mac, "/srv/app/b", Some("/srv/app.git"), Some("b"), Some("app"));
    let got = context(std::slice::from_ref(&mac), &[&a, &b], &[("x", &a, 1), ("y", &b, 2)]);
    assert_eq!(got[0].launch, Some(key(&b)));
    assert_eq!(got[0].title, "app");
}

#[test]
fn a_repository_not_on_github_is_named_after_its_folder() {
    let mac = machine("mac");
    let local = worktree(&mac, "/srv/tool/x", Some("/srv/tool"), Some("x"), None);
    let got = context(std::slice::from_ref(&mac), &[&local], &[("x", &local, 1)]);
    assert_eq!(got[0].title, "tool");
}

#[test]
fn a_bare_repository_not_on_github_is_named_after_its_folder_without_the_git() {
    let mac = machine("mac");
    let a = worktree(&mac, "/srv/app/a", Some("/srv/app.git"), Some("a"), None);
    let got = context(std::slice::from_ref(&mac), &[&a], &[("x", &a, 1)]);
    assert_eq!(got[0].title, "app");
}

#[test]
fn outside_a_repository_one_category_per_folder_named_after_it() {
    let mac = machine("mac");
    let scratch = worktree(&mac, "/home/me/scratch", None, None, None);
    let notes = worktree(&mac, "/home/me/notes", None, None, None);
    let got = context(
        std::slice::from_ref(&mac),
        &[&scratch, &notes],
        &[("a", &scratch, 2), ("b", &notes, 1), ("c", &scratch, 3)],
    );
    assert_eq!(ids(&got), ["scratch: c,a", "notes: b"]);
    assert_eq!(got[0].launch, Some(key(&scratch)));
}

#[test]
fn the_same_repository_on_two_working_servers_is_two_categories_with_the_servers_name() {
    let mac = machine("mac");
    let ubuntu = machine("ubuntu");
    let gasho = repo(&mac, "/repos/Gasho");
    let there = repo(&ubuntu, "/repos/Gasho");
    let got = context(&[mac, ubuntu], &[&gasho, &there], &[("a", &gasho, 1), ("b", &there, 2)]);
    assert_eq!(
        got.iter()
            .map(|c| (c.title.as_str(), c.description.as_deref(), ids(std::slice::from_ref(c))))
            .collect::<Vec<_>>(),
        [
            ("Gasho", Some("ubuntu"), vec!["Gasho: b".to_owned()]),
            ("Gasho", Some("mac"), vec!["Gasho: a".to_owned()]),
        ]
    );
    assert_ne!(got[0].id, got[1].id);
}

#[test]
fn a_registered_repository_without_a_session_has_its_category_after_the_others_for_its_plus() {
    let mac = machine("mac");
    let gasho = repo(&mac, "/repos/Gasho");
    // The worktrees daemons gives without sessions are those of the repositories registered with a working server.
    let daichoo = repo(&mac, "/repos/Daichoo");
    let daichoo_x = worktree(
        &mac,
        "/repos/Daichoo-x",
        Some("/repos/Daichoo"),
        Some("x"),
        Some("Daichoo"),
    );
    let got = context(
        std::slice::from_ref(&mac),
        &[&gasho, &daichoo, &daichoo_x],
        &[("a", &gasho, 1)],
    );
    assert_eq!(ids(&got), ["Gasho: a", "Daichoo: "]);
    assert_eq!(got[1].launch, Some(key(&daichoo)));
}

#[test]
fn headings_of_the_same_name_on_a_working_server_tell_the_folder_they_are_in() {
    let mac = machine("mac");
    let gasho = repo(&mac, "/repos/Gasho");
    // A session in the folder that holds the repository GashoPlugins and its worktrees (not a repository itself).
    let container = worktree(&mac, "/u/Project/GashoPlugins", None, None, None);
    let inner = repo(&mac, "/u/Project/GashoPlugins/GashoPlugins");
    let got = context(
        std::slice::from_ref(&mac),
        &[&container, &inner, &gasho],
        &[("a", &container, 3), ("b", &inner, 2), ("c", &gasho, 1)],
    );
    assert_eq!(
        got.iter()
            .map(|c| format!("{} {}", c.title, c.description.as_deref().unwrap_or("-")))
            .collect::<Vec<_>>(),
        ["GashoPlugins …/Project", "GashoPlugins …/GashoPlugins", "Gasho -"]
    );

    // Clones side by side in one folder, both named after the repository on GitHub: their own folders' names, without
    // the start they share: Gasho cuts the description at its end, and on a phone only its start shows.
    let descriptions = |folders: &[&str], name: &str| -> Vec<Option<String>> {
        let ws: Vec<Worktree> = folders
            .iter()
            .map(|f| worktree(&mac, f, Some(f), None, Some(name)))
            .collect();
        let ids: Vec<String> = (0..ws.len()).map(|i| format!("s{i}")).collect();
        let sessions: Vec<(&str, &Worktree, u64)> = ws
            .iter()
            .enumerate()
            .map(|(i, w)| (ids[i].as_str(), w, 10 - i as u64))
            .collect();
        context(std::slice::from_ref(&mac), &ws.iter().collect::<Vec<_>>(), &sessions)
            .into_iter()
            .map(|c| c.description)
            .collect()
    };
    let some = |v: &[&str]| v.iter().map(|s| Some((*s).to_owned())).collect::<Vec<_>>();
    assert_eq!(
        descriptions(&["/home/u/repos/Gasho", "/home/u/repos/Gasho-fork"], "Gasho"),
        some(&["…/Gasho", "…-fork"])
    );
    assert_eq!(
        descriptions(
            &["/home/u/repos/GashoPlugins", "/home/u/repos/GashoPlugins-fork"],
            "GashoPlugins"
        ),
        some(&["…/GashoPlugins", "…-fork"])
    );
    assert_eq!(
        descriptions(
            &[
                "/home/u/repos/better-worktree-list",
                "/home/u/repos/better-worktree-list-fork"
            ],
            "better-worktree-list"
        ),
        some(&["…/better-worktree-list", "…-fork"])
    );

    // On two working servers, the server's name goes after the folder, which is what tells them apart; the same name on
    // another server is told by it alone.
    let ubuntu = machine("ubuntu");
    let there = worktree(
        &ubuntu,
        "/u/Project/GashoPlugins/GashoPlugins",
        Some("/u/Project/GashoPlugins/GashoPlugins"),
        None,
        Some("GashoPlugins"),
    );
    assert_eq!(
        context(
            &[mac.clone(), ubuntu],
            &[&container, &inner, &there],
            &[("a", &container, 3), ("b", &inner, 2), ("c", &there, 1)]
        )
        .into_iter()
        .map(|c| c.description)
        .collect::<Vec<_>>(),
        some(&["…/Project · mac", "…/GashoPlugins · mac", "ubuntu"])
    );
}

#[test]
fn a_session_in_no_worktree_daemons_gives_is_left_out() {
    let mac = machine("mac");
    let gasho = repo(&mac, "/repos/Gasho");
    let mut got = context(std::slice::from_ref(&mac), &[&gasho], &[("a", &gasho, 1)]);
    assert_eq!(ids(&got), ["Gasho: a"]);
    // A Just Chat session, say, which belongs to no folder: Gasho puts it in its "その他".
    let chat = Session {
        id: "chat".into(),
        machine: "mac".into(),
        profile: Some("chat".into()),
        ..Default::default()
    };
    let mut w = gasho.clone();
    w.sessions = vec!["a".into()];
    got = categories(
        &[mac],
        &[
            chat,
            Session {
                id: "a".into(),
                machine: "mac".into(),
                ..Default::default()
            },
        ],
        &[w],
    );
    assert_eq!(ids(&got), ["Gasho: a"]);
}

#[test]
fn no_session_and_nothing_registered_no_category() {
    assert!(categories(&[machine("mac")], &[], &[]).is_empty());
}
