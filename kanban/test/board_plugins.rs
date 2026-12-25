// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The board plugins as the component runs them, where the samples do not reach: one that never ends, commands it may
//! not run, a file saved while the board shows, the clocks changing for summer time, and a rebase that stopped.

use std::cell::RefCell;
use std::fs;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gasho_plugin::daemon::process::Output;
use gasho_plugin::daemon::{Call, DaemonPlugin, github};
use gasho_plugin::testing::{FakeHost, RunCall};
use gasho_plugin::{ExecError, PluginError};
use gasho_plugin_kanban::Kanban;
use serde_json::{Value, json};

mod zone;

use zone::{TOKYO, Zone};

const STATE: &str = r#"export const state = () => ({ column: "agent" });"#;
/// 2026-12-24T03:04:05Z
const NOW: u64 = 1_798_081_445_000;

fn out(text: &str) -> Result<Output, ExecError> {
    Ok(Output {
        stdout: text.into(),
        stderr: String::new(),
    })
}

fn git(ran: &RunCall, zone: &Zone) -> Result<Output, ExecError> {
    if let Some(times) = zone::times_of(ran, zone) {
        return times;
    }
    match ran.args[2..].iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["rev-parse", "--git-common-dir"] => out("/r/main/.git\n"),
        ["rev-parse", "--absolute-git-dir"] => out("/r/main/.git/worktrees/wt\n"),
        ["worktree", ..] => out(
            "worktree /r/main\nHEAD a0\nbranch refs/heads/main\n\nworktree /r/wt-1\nHEAD a1\nbranch refs/heads/feat/1-a\n\nworktree /r/wt-2\nHEAD a2\ndetached\n",
        ),
        ["remote", ..] => out("https://github.com/o/r.git\n"),
        ["branch", ..] => out("(no branch, rebasing feat/2-b)\nrefs/heads/feat/2-b\n"),
        _ => panic!("no answer for git {:?}", ran.args),
    }
}

/// The host of a working server with the repository o/r, and `files` in the board plugins' folder.
fn server_in(zone: &'static Zone, files: &[(&str, &str)]) -> FakeHost {
    let host = FakeHost::new();
    host.now(NOW).folders(&["/r/main"]);
    for (name, text) in files {
        save(&host, name, text);
    }
    host.on_run(move |ran| match ran.command.as_str() {
        "git" => git(ran, zone),
        "ps" if ran.options.cwd.as_deref() == Some("/etc") => Err(ExecError {
            message: "コマンドに渡せる環境変数は、LANG だけです。渡せない環境変数：HOME".into(),
            exit_code: None,
            for_person: true,
            ..ExecError::exited(1, "", "")
        }),
        "ps" => out("  1 init\n"),
        other => panic!("ran {other}"),
    });
    host.on_github(|asked| {
        let answer = match asked.args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
            ["api", "rate_limit"] => json!({}),
            ["api", ..] => json!({ "data": { "repository": { "nameWithOwner": "o/r" } } }),
            _ => json!([]),
        };
        Ok(github::Output {
            stdout: answer.to_string(),
            stderr: String::new(),
        })
    });
    Kanban::init().unwrap();
    host.run_tasks();
    host
}

fn server(files: &[(&str, &str)]) -> FakeHost {
    server_in(&TOKYO, files)
}

fn save(host: &FakeHost, name: &str, text: &str) {
    let file = format!("{}/plugins/{name}", host.data_dir());
    fs::create_dir_all(file.rsplit_once('/').unwrap().0).unwrap();
    fs::write(file, text).unwrap();
}

fn call(host: &FakeHost, method: &str, params: Value) -> Result<Value, String> {
    let gave = host.run_until(Kanban::call(method.into(), params.to_string(), Call::default()));
    match gave {
        Ok(text) => Ok(serde_json::from_str(&text).unwrap()),
        Err(PluginError::User(m)) => Err(m),
        Err(PluginError::Internal(m)) => panic!("{method}: {m}"),
    }
}

fn watch(host: &FakeHost, plugin: &str) -> Value {
    let params = json!({ "paths": ["/r/main"], "plugins": { "/r/main": plugin } });
    call(host, "watch", params).unwrap();
    // The reading it starts, with the `fetch`.
    host.run_tasks();
    call(host, "board", Value::Null).unwrap()
}

/// Where `plugin` puts a card labelled `label`.
fn place(host: &FakeHost, plugin: &str, label: &str) -> Value {
    let version = call(host, "plugins", Value::Null).unwrap()["version"].clone();
    let card = json!({ "id": "x", "label": label, "title": label, "sessions": [] });
    let params = json!({ "version": version, "repos": [{ "path": "/r/main", "plugin": plugin, "cards": [card] }] });
    call(host, "place", params).unwrap()["repos"][0]["cards"][0].clone()
}

fn error_of(card: &Value) -> &str {
    assert_eq!(card["column"], "mine", "{card}");
    card["reason"]["error"]
        .as_str()
        .unwrap_or_else(|| panic!("no error: {card}"))
}

// 完了の条件 4
#[test]
fn a_state_that_never_ends_is_the_error_of_that_board_plugin_and_the_others_go_on() {
    let endless = [
        ("while", "while (true);"),
        ("do", "do card.n = 1; while (true)"),
        ("for", "for (;;) card.n = 1;"),
        ("nested", "for (const a of [1]) if (a) while (true) { card.n = 1 }"),
        (
            "caught",
            "while (true) try { while (true); } catch {} finally { continue }",
        ),
        (
            "arrow",
            "const f = (n) => [0, 1].forEach(() => n < 60 && f(n + 1)); f(0);",
        ),
        ("list", "const all = []; while (true) all.push([1, 2, 3]);"),
        ("text", "let s = 'x'; while (true) s += s;"),
    ];
    let files: Vec<(String, String)> = endless
        .iter()
        .map(|(name, code)| {
            (
                format!("{name}/index.ts"),
                format!("export const state = (card: any) => {{\n{code}\nreturn {{ column: \"done\" }} }};"),
            )
        })
        .chain([("good/index.ts".into(), STATE.into())])
        .collect();
    let host = server(&files.iter().map(|(n, t)| (n.as_str(), t.as_str())).collect::<Vec<_>>());
    for (name, _) in endless {
        watch(&host, name);
        let start = Instant::now();
        let card = place(&host, name, "x");
        assert!(error_of(&card).starts_with("state が失敗しました："), "{name}: {card}");
        // It is not run again at once.
        assert_eq!(place(&host, name, "x"), card);
        assert!(start.elapsed().as_secs() < 10, "{name}: {:?}", start.elapsed());
        assert_eq!(call(&host, "board", Value::Null).unwrap()["repos"][0]["plugin"], name);
        assert_eq!(place(&host, "good", "x")["column"], "agent");
    }
}

#[test]
fn a_board_plugin_that_was_stopped_runs_again_later_and_at_once_when_its_file_changes() {
    let host = server(&[(
        "a/index.ts",
        "export const state = (card: any) => { if (card.label === 'x') while (true); return { column: 'done' }; };",
    )]);
    watch(&host, "a");
    error_of(&place(&host, "a", "x"));
    error_of(&place(&host, "a", "y"));
    save(&host, "a/index.ts", STATE);
    assert_eq!(place(&host, "a", "y")["column"], "agent");
    save(
        &host,
        "a/index.ts",
        "export const state = (card: any) => { while (card.label === 'x'); return { column: 'done' }; };",
    );
    error_of(&place(&host, "a", "x"));
    host.advance(std::time::Duration::from_secs(120));
    assert_eq!(place(&host, "a", "y")["column"], "done");
}

#[test]
fn a_fetch_that_never_ends_is_the_error_of_that_board_plugin() {
    let host = server(&[
        (
            "loop/index.ts",
            &format!("export const fetch = async () => {{ for (;;) {{}} }};\n{STATE}"),
        ),
        (
            "turns/index.ts",
            &format!("export const fetch = async () => {{ for (;;) await 0; }};\n{STATE}"),
        ),
        (
            "waits/index.ts",
            &format!("export const fetch = () => new Promise(() => {{}});\n{STATE}"),
        ),
        (
            "timer/index.ts",
            &format!(
                "export const fetch = async () => {{ for (;;) await new Promise((r) => setTimeout(r, 1000)); }};\n{STATE}"
            ),
        ),
        (
            "slow/index.ts",
            &format!(
                "export const fetch = async () => {{ await new Promise((r) => setTimeout(r, 1500)); return Date.now(); }};\n{STATE}"
            ),
        ),
    ]);
    for name in ["loop", "turns", "waits", "timer"] {
        watch(&host, name);
        host.advance(std::time::Duration::from_secs(61));
        let board = call(&host, "board", Value::Null).unwrap();
        let error = board["errors"][0]["error"]
            .as_str()
            .unwrap_or_else(|| panic!("{name}: {board}"));
        assert!(
            error.starts_with(&format!("カンバン用のプラグイン（{name}）の fetch が失敗しました：")),
            "{error}"
        );
        assert!(error.contains("終わりませんでした"), "{error}");
        assert_eq!(place(&host, "slow", "x")["column"], "agent");
    }
    watch(&host, "slow");
    host.advance(std::time::Duration::from_secs(2));
    let board = call(&host, "board", Value::Null).unwrap();
    assert_eq!(board["errors"], json!([]));
    assert!(board["repos"][0]["fetched"].as_u64().unwrap() > NOW, "{board}");
}

#[test]
fn a_board_plugin_that_does_not_end_while_it_loads_is_told_as_a_problem() {
    let host = server(&[
        ("a/index.ts", &format!("{STATE}\nwhile (true);")),
        ("b/index.ts", &format!("{STATE}\nawait new Promise(() => {{}});")),
        (
            "c/index.ts",
            &format!("await new Promise((r) => setTimeout(r, 100));\n{STATE}"),
        ),
        ("d/index.ts", STATE),
    ]);
    host.advance(std::time::Duration::from_secs(60));
    let set = call(&host, "plugins", Value::Null).unwrap();
    let names: Vec<&Value> = set["plugins"].as_array().unwrap().iter().map(|p| &p["name"]).collect();
    assert_eq!(names, ["c", "d", "example"]);
    let problems: Vec<&Value> = set["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| &p["plugin"])
        .collect();
    assert_eq!(problems, ["a", "b"], "{set}");
    assert!(
        set["problems"][0]["error"]
            .as_str()
            .unwrap()
            .contains("終わりませんでした"),
        "{set}"
    );
}

// 完了の条件 3. The samples have every reason (problems.json); this is the invariant board_plugin_failure_contained.
#[test]
fn a_broken_board_plugin_says_which_file_and_why_and_the_others_go_on() {
    let host = server(&[
        ("a/index.ts", "import { x } from \"./x.ts\";\nexport const state = x;"),
        ("a/x.ts", "export const y = 1;\nenum E { A }\nexport const x = E;"),
        (
            "b/index.ts",
            "export const state = () => { throw new Error(\"boom\"); };",
        ),
        ("c/index.ts", "export const state = () => ({ column: \"nowhere\" });"),
        ("good/index.ts", STATE),
    ]);
    let set = call(&host, "plugins", Value::Null).unwrap();
    let problems = set["problems"].as_array().unwrap();
    assert_eq!(problems.len(), 1, "{set}");
    let told = ["plugin", "file", "line"].map(|k| problems[0][k].clone());
    assert_eq!(told, [json!("a"), json!("a/x.ts"), json!(2)]);
    assert!(problems[0]["error"].as_str().unwrap().contains("enum"), "{set}");

    watch(&host, "good");
    for (plugin, why) in [
        ("a", "enum"),
        ("b", "boom"),
        ("c", "nowhere"),
        ("none", "none/index.ts"),
    ] {
        let card = place(&host, plugin, "x");
        assert!(error_of(&card).contains(why), "{plugin}: {card}");
    }
    assert_eq!(place(&host, "good", "x")["column"], "agent");
}

// 完了の条件 5
#[test]
fn exec_tells_why_it_cannot_run_a_command() {
    let run = |command: &str, options: &str| {
        format!(
            "export const fetch = async (_: any, {{ exec }}: any) => (await exec(\"{command}\", [], {options})).stdout;\n{STATE}"
        )
    };
    let host = server(&[
        ("curl/index.ts", &run("curl", "{}")),
        ("gh/index.ts", &run("gh", "{}")),
        ("path/index.ts", &run("/bin/ps", "{}")),
        ("cwd/index.ts", &run("ps", r#"{ cwd: "/etc", env: { HOME: "/" } }"#)),
        ("ps/index.ts", &run("ps", "{}")),
    ]);
    let error = |name: &str| {
        let board = watch(&host, name);
        board["errors"][0]["error"]
            .as_str()
            .unwrap_or_else(|| panic!("{name}: {board}"))
            .to_owned()
    };
    for command in ["curl", "path"] {
        let told = error(command);
        assert!(
            told.starts_with(&format!("カンバン用のプラグイン（{command}）の fetch が失敗しました：")),
            "{told}"
        );
        for allowed in ["git", "gasho-daemon", "ps", "lsof"] {
            assert!(told.contains(allowed), "{told}");
        }
    }
    assert!(error("gh").contains("github.read"));
    let told = error("cwd");
    // The host's own words come first: the folder may be right, and something else not.
    assert!(
        told.contains("失敗しました：コマンドに渡せる環境変数は、LANG だけです。渡せない環境変数：HOME"),
        "{told}"
    );
    assert!(told.contains("/etc") && told.contains("cwd"), "{told}");
    let board = watch(&host, "ps");
    assert_eq!(
        (&board["errors"], &board["repos"][0]["fetched"]),
        (&json!([]), &json!("  1 init\n"))
    );
}

// 完了の条件 6: what the web part asks for every few seconds while it shows (board.test.tsx) has the file just saved.
#[test]
fn a_file_saved_is_read_at_the_next_asking() {
    let host = server(&[("a/index.ts", STATE), ("a/lib.ts", "export const n = 1;")]);
    watch(&host, "a");
    let first = call(&host, "plugins", Value::Null).unwrap();
    assert_eq!(call(&host, "plugins", Value::Null).unwrap(), first);

    save(
        &host,
        "a/index.ts",
        &format!("import {{ n }} from \"./lib.ts\";\nexport const fetch = async () => n;\n{STATE}"),
    );
    let second = call(&host, "plugins", Value::Null).unwrap();
    assert_ne!(second["version"], first["version"]);
    // The new `fetch` runs now, not in a minute.
    host.run_tasks();
    let board = call(&host, "board", Value::Null).unwrap();
    assert_eq!(
        (&board["repos"][0]["fetched"], &board["pluginsVersion"]),
        (&json!(1), &second["version"])
    );

    save(&host, "a/lib.ts", "export const n = 22;");
    let board = call(&host, "board", Value::Null).unwrap();
    assert_ne!(board["pluginsVersion"], second["version"]);

    save(&host, "a/lib.ts", "export const n = ;");
    let set = call(&host, "plugins", Value::Null).unwrap();
    assert_eq!(
        (&set["problems"][0]["file"], &set["problems"][0]["line"]),
        (&json!("a/lib.ts"), &json!(1))
    );
    save(&host, "b/index.ts", STATE);
    fs::remove_dir_all(format!("{}/plugins/a", host.data_dir())).unwrap();
    let set = call(&host, "plugins", Value::Null).unwrap();
    assert_eq!(
        (&set["names"], &set["problems"]),
        (&json!(["b", "example"]), &json!([]))
    );
}

// 完了の条件 7
#[test]
fn what_it_keeps_is_written_as_the_typescript_wrote_it() {
    let host = server(&[(
        "a/index.ts",
        &format!(
            "export const fetch = async (_: any, {{ store }}: any) => store.set({{ b: 1.5, a: [\"日本\", null] }});\n{STATE}"
        ),
    )]);
    watch(&host, "a");
    call(
        &host,
        "block",
        json!({ "primary": "/r/main", "path": "/r/wt-1", "note": "x" }),
    )
    .unwrap();
    call(&host, "rememberChat", json!({ "plugin": "a", "sessionId": "s1" })).unwrap();
    let read = |name: &str| fs::read_to_string(format!("{}/{name}", host.data_dir())).unwrap();
    assert_eq!(
        read("watched.json"),
        "{\n  \"paths\": [\n    \"/r/main\"\n  ],\n  \"plugins\": {\n    \"/r/main\": \"a\"\n  }\n}\n"
    );
    assert_eq!(
        read("blocked.json"),
        format!(
            "{{\n  \"blocked\": [\n    {{\n      \"primary\": \"/r/main\",\n      \"path\": \"/r/wt-1\",\n      \"note\": \"x\",\n      \"at\": {NOW}\n    }}\n  ]\n}}\n"
        )
    );
    assert_eq!(read("chats.json"), "{\n  \"a\": \"s1\"\n}\n");
    // The first 16 digits of the SHA-256 of "/r/main".
    let stores = fs::read_dir(format!("{}/stores/a", host.data_dir())).unwrap();
    let stores: Vec<_> = stores.map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
    assert_eq!(stores, ["16a20f5ba01c0c22.json"]);
    assert_eq!(
        read(&format!("stores/a/{}", stores[0])),
        "{\"path\":\"/r/main\",\"value\":{\"b\":1.5,\"a\":[\"日本\",null]}}\n"
    );
}

// 完了の条件 8: as Node.js 24 writes them with TZ=America/New_York.
#[test]
fn a_date_is_in_the_working_servers_time_zone_through_summer_time() {
    // From March 2024 to November 2027.
    static NEW_YORK: Zone = Zone(
        -5 * 3600,
        &[
            (1_710_054_000, -4 * 3600),
            (1_730_613_600, -5 * 3600),
            (1_741_503_600, -4 * 3600),
            (1_762_063_200, -5 * 3600),
            (1_772_953_200, -4 * 3600),
            (1_793_512_800, -5 * 3600),
            (1_805_007_600, -4 * 3600),
            (1_825_567_200, -5 * 3600),
        ],
    );
    let code = r#"
        const options = { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" } as const;
        export const state = ({ label }: { label: string }) => {
            const d = new Date(label);
            return { column: "mine", reason: [d.toLocaleString("ja-JP", options), d.toLocaleString("en-US"), d.getHours()].join(" | ") };
        };"#;
    let host = server_in(&NEW_YORK, &[("a/index.ts", code)]);
    watch(&host, "a");
    for (at, text) in [
        ("2026-03-08T06:59:59Z", "3/8 01:59 | 3/8/2026, 1:59:59 AM | 1"),
        ("2026-03-08T07:00:00Z", "3/8 03:00 | 3/8/2026, 3:00:00 AM | 3"),
        ("2026-11-01T05:59:59Z", "11/1 01:59 | 11/1/2026, 1:59:59 AM | 1"),
        ("2026-11-01T06:00:00Z", "11/1 01:00 | 11/1/2026, 1:00:00 AM | 1"),
        ("2026-07-01T12:00:00Z", "7/1 08:00 | 7/1/2026, 8:00:00 AM | 8"),
        // Far from now: by the offset of that day in a year near now.
        ("2019-07-01T12:00:00Z", "7/1 08:00 | 7/1/2019, 8:00:00 AM | 8"),
        ("2045-01-01T12:00:00Z", "1/1 07:00 | 1/1/2045, 7:00:00 AM | 7"),
    ] {
        assert_eq!(place(&host, "a", at)["reason"]["text"], text, "{at}");
    }
}

#[test]
fn the_repositories_are_listed_again_at_once_when_the_folders_change() {
    let host = server(&[]);
    let options = json!([{ "path": "/r/main", "github": "o/r" }]);
    assert_eq!(call(&host, "options", Value::Null).unwrap(), options);
    host.folders(&[]);
    assert_eq!(call(&host, "options", Value::Null).unwrap(), json!([]));
}

#[test]
fn a_worktree_whose_rebase_stopped_keeps_its_branch() {
    let host = server(&[("a/index.ts", STATE)]);
    let board = watch(&host, "a");
    assert_eq!(
        board["repos"][0]["worktrees"],
        json!([{ "path": "/r/wt-1", "branch": "feat/1-a", "head": "a1" }, { "path": "/r/wt-2", "branch": "feat/2-b", "head": "a2", "detached": true, "rebasing": true }])
    );
}

/// Answers git as before, but for the commands of the first of `fails`, which are stopped for taking too long.
fn slow_git(host: &FakeHost, fails: &Rc<RefCell<Vec<&'static str>>>) {
    let fails = fails.clone();
    host.on_run(move |ran| match fails.borrow().first() {
        Some(what) if ran.args.join(" ").contains(what) => Err(ExecError::killed("git")),
        _ => git(ran, &TOKYO),
    });
}

fn told_and_listed_again(fails: &'static str) {
    let host = server(&[("a/index.ts", STATE)]);
    watch(&host, "a");
    let failing = Rc::new(RefCell::new(vec![fails]));
    slow_git(&host, &failing);
    let read = || {
        call(&host, "board", Value::Null).unwrap();
        host.run_tasks();
        call(&host, "board", Value::Null).unwrap()
    };
    // The list kept is older than 5 minutes.
    host.advance(Duration::from_secs(400));
    let board = read();
    assert_eq!(
        board["errors"][0]["error"], "Git の情報を読めませんでした：git が時間内に終わりませんでした。",
        "{fails}: {board}"
    );
    // What was read before stays on the board.
    assert_eq!(board["repos"][0]["repo"], "o/r");

    failing.borrow_mut().clear();
    host.advance(Duration::from_secs(60));
    assert_eq!(read()["errors"], json!([]), "{fails}");
}

#[test]
fn a_git_that_fails_while_the_repositories_are_listed_is_told_and_they_are_listed_again() {
    for fails in [
        "rev-parse --git-common-dir",
        "worktree list --porcelain",
        "remote get-url",
    ] {
        // A thread is a daemon part of its own.
        let told = std::thread::spawn(move || told_and_listed_again(fails)).join();
        told.unwrap_or_else(|why| std::panic::resume_unwind(why));
    }
}

#[test]
fn a_repository_that_git_could_not_tell_of_cannot_be_chosen_and_why_is_told() {
    let host = server(&[]);
    let failing = Rc::new(RefCell::new(vec!["remote get-url"]));
    slow_git(&host, &failing);
    let params = json!({ "paths": ["/r/main"] });
    assert_eq!(
        call(&host, "watch", params.clone()).unwrap_err(),
        "Git の情報を読めませんでした：git が時間内に終わりませんでした。"
    );
    failing.borrow_mut().clear();
    call(&host, "watch", params).unwrap();
}

/// How often the folders were listed.
fn listings(host: &FakeHost) -> usize {
    let first = |ran: &RunCall| ran.args.join(" ") == "-C /r/main rev-parse --git-common-dir";
    host.runs().iter().filter(|ran| first(ran)).count()
}

/// A folder on a mount that does not answer: git there is stopped after 15 seconds, each time.
fn with_a_dead_folder(host: &FakeHost) {
    host.folders(&["/r/main", "/r/dead"]);
    host.on_run(|ran| match ran.args.get(1).map(String::as_str) {
        Some("/r/dead") => Err(ExecError::killed("git")),
        _ => git(ran, &TOKYO),
    });
}

#[test]
fn a_folder_that_never_answers_does_not_have_the_others_listed_at_every_reading() {
    let host = server(&[("a/index.ts", STATE)]);
    with_a_dead_folder(&host);
    let mut read = watch(&host, "a")["updatedAt"].as_u64();
    let before = listings(&host);
    for _ in 0..4 {
        host.advance(Duration::from_secs(60));
        call(&host, "board", Value::Null).unwrap();
        host.run_tasks();
        let board = call(&host, "board", Value::Null).unwrap();
        assert_eq!(board["errors"], json!([]));
        assert!(board["updatedAt"].as_u64() > read, "{board}");
        read = board["updatedAt"].as_u64();
    }
    assert_eq!(listings(&host), before);
    host.advance(Duration::from_secs(61));
    call(&host, "board", Value::Null).unwrap();
    host.run_tasks();
    assert_eq!(listings(&host), before + 1);
}

#[test]
fn a_repository_that_was_offered_is_chosen_at_once_beside_a_folder_that_never_answers() {
    let host = server(&[]);
    with_a_dead_folder(&host);
    let offered = call(&host, "options", Value::Null).unwrap();
    assert_eq!(offered, json!([{ "path": "/r/main", "github": "o/r" }]));
    host.advance(Duration::from_secs(60));
    call(&host, "watch", json!({ "paths": ["/r/main"] })).unwrap();
    assert_eq!(listings(&host), 1);
    // The one that git cannot tell of: listed again once, and no more.
    let error = call(&host, "watch", json!({ "paths": ["/r/main", "/r/dead"] })).unwrap_err();
    assert_eq!(
        error,
        "Git の情報を読めませんでした：git が時間内に終わりませんでした。"
    );
    assert_eq!(listings(&host), 2);
}

fn code_of(column: &str, key: &str) -> String {
    format!(
        "export const fetch = async () => ({{ {key}: \"{key}\" }});
export const state = (card: any, info: any) => ({{ column: \"{column}\", reason: `${{card.label}} ${{info?.{key}}}` }});
export const headings = (repo: any, info: any) => [{{ label: repo.repo, text: info?.{key} }}];"
    )
}

#[test]
fn a_board_that_keeps_the_version_before_gets_its_code_with_what_its_fetch_gave() {
    let host = server(&[("flow/index.ts", &code_of("review", "one"))]);
    let one = watch(&host, "flow")["pluginsVersion"].clone();
    let shown = |version: &Value| {
        let card = json!({ "id": "x", "label": "wt-1", "title": "", "sessions": [] });
        let params = json!({ "version": version, "repos": [{ "path": "/r/main", "plugin": "flow", "cards": [card] }] });
        let repo = call(&host, "place", params).unwrap()["repos"][0].clone();
        json!([
            repo["cards"][0]["column"],
            repo["cards"][0]["reason"]["text"],
            repo["headings"][0]["text"]
        ])
    };
    assert_eq!(shown(&one), json!(["review", "wt-1 one", "one"]));

    save(&host, "flow/index.ts", &code_of("agent", "two"));
    let two = call(&host, "board", Value::Null).unwrap()["pluginsVersion"].clone();
    assert_ne!(one, two);
    host.run_tasks();
    assert_eq!(shown(&two), json!(["agent", "wt-1 two", "two"]));
    assert_eq!(shown(&one), json!(["review", "wt-1 one", "one"]));
    // A version this process never had (gasho-daemon started again): the plugins as they are now.
    assert_eq!(shown(&json!("gone")), json!(["agent", "wt-1 two", "two"]));
}

/// The answers to `calls` made at once.
fn at_once(host: &FakeHost, calls: Vec<(&str, Value)>) -> Vec<Value> {
    let started: Vec<_> = calls
        .into_iter()
        .map(|(method, params)| host.start(Kanban::call(method.into(), params.to_string(), Call::default())))
        .collect();
    host.advance(Duration::from_secs(5));
    let answers = started.iter().map(|s| s.take().expect("an answer").unwrap());
    answers.map(|text| serde_json::from_str(&text).unwrap()).collect()
}

#[test]
fn what_is_kept_at_once_leaves_the_files_whole_with_the_last_of_it() {
    let host = server(&[("a/index.ts", STATE)]);
    let read = |name: &str| -> Value {
        serde_json::from_str(&fs::read_to_string(format!("{}/{name}", host.data_dir())).unwrap()).unwrap()
    };
    // Each `watch` lists the repositories, and waits for git.
    host.answers_after(Duration::from_millis(5));
    let names: Vec<String> = (0..20).map(|n| format!("p{n}")).collect();
    let watch = |name: &String| ("watch", json!({ "paths": ["/r/main"], "plugins": { "/r/main": name } }));
    let boards = at_once(&host, names.iter().map(watch).collect());
    let chosen: Vec<&Value> = boards.iter().map(|b| &b["plugins"]["/r/main"]).collect();
    assert_eq!(chosen, names.iter().collect::<Vec<_>>());
    assert_eq!(
        read("watched.json"),
        json!({ "paths": ["/r/main"], "plugins": { "/r/main": "p19" } })
    );

    let remember = |name: &String| {
        (
            "rememberChat",
            json!({ "plugin": name, "sessionId": format!("of {name}") }),
        )
    };
    at_once(&host, names.iter().map(remember).collect());
    let kept: serde_json::Map<String, Value> = names.iter().map(|n| (n.clone(), format!("of {n}").into())).collect();
    assert_eq!(read("chats.json"), Value::Object(kept));

    let left = fs::read_dir(host.data_dir())
        .unwrap()
        .map(|f| f.unwrap().file_name().into_string().unwrap());
    let mut left: Vec<String> = left.collect();
    left.sort();
    assert_eq!(left, ["chats.json", "plugins", "watched.json"]);
}

/// The daemon part before this one may still write while this one starts.
#[test]
fn a_card_blocked_by_another_process_stays_when_a_done_one_is_dropped() {
    let host = server(&[("a/index.ts", STATE)]);
    watch(&host, "a");
    call(
        &host,
        "block",
        json!({ "primary": "/r/main", "path": "/r/wt-1", "note": "" }),
    )
    .unwrap();
    let file = format!("{}/blocked.json", host.data_dir());
    let record = |path: &str| json!({ "primary": "/r/main", "path": path, "note": "", "at": 1 });
    fs::write(
        &file,
        json!({ "blocked": [record("/r/wt-1"), record("/r/wt-2")] }).to_string(),
    )
    .unwrap();
    // /r/wt-1 is gone.
    host.on_run(|ran| match ran.args.get(2).map(String::as_str) {
        Some("worktree") => {
            out("worktree /r/main\nHEAD a0\nbranch refs/heads/main\n\nworktree /r/wt-2\nHEAD a2\nbranch refs/heads/b\n")
        }
        _ => git(ran, &TOKYO),
    });
    host.advance(Duration::from_secs(60));
    call(&host, "board", Value::Null).unwrap();
    host.run_tasks();
    let board = call(&host, "board", Value::Null).unwrap();
    assert_eq!(board["blocked"], json!([record("/r/wt-2")]));
    let kept: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(kept, json!({ "blocked": [record("/r/wt-2")] }));
}

#[test]
fn a_date_in_the_forms_of_git_and_ps_is_read() {
    let host = server(&[(
        "a/index.ts",
        r#"export const state = ({ label }: any) => {
            const d = new Date(label);
            const same = d instanceof Date && d.constructor === Date && Date.parse(label) === d.getTime() && Object.prototype.toString.call(d) === "[object Date]";
            return { column: "mine", reason: `${same} ${d.toISOString()}` };
        };"#,
    )]);
    watch(&host, "a");
    for (text, at) in [
        ("2026-12-24T12:00:00+09:00", "2026-12-24T03:00:00.000Z"),
        ("2026-12-24 12:00:00 +0900", "2026-12-24T03:00:00.000Z"),
        ("Thu Dec 24 12:00:00 2026", "2026-12-24T03:00:00.000Z"),
        ("Thu Dec  3 12:00:00 2026 +0000", "2026-12-03T12:00:00.000Z"),
        ("2026/12/24", "2026-12-23T15:00:00.000Z"),
    ] {
        assert_eq!(
            place(&host, "a", text)["reason"]["text"],
            format!("true {at}"),
            "{text}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_board_plugin_whose_file_is_a_link_that_leads_nowhere_is_told_not_left_out() {
    let host = server(&[("a/index.ts", "import { n } from \"./b.ts\";\nexport const state = n;")]);
    let plugins = format!("{}/plugins", host.data_dir());
    fs::create_dir_all(format!("{plugins}/linked")).unwrap();
    // What is outside of the data-dir is not there for a component.
    std::os::unix::fs::symlink("/nowhere/index.ts", format!("{plugins}/linked/index.ts")).unwrap();
    std::os::unix::fs::symlink("/nowhere/b.ts", format!("{plugins}/a/b.ts")).unwrap();
    let set = call(&host, "plugins", Value::Null).unwrap();
    assert_eq!(set["names"], json!(["a", "example", "linked"]));
    let told: Vec<_> = set["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| [&p["file"], &p["error"]])
        .collect();
    let error = json!(
        "リンクの先を読めません。カンバンのデータのフォルダーの外へのシンボリックリンクは使えないので、ファイルを置き場に写してください。"
    );
    assert_eq!(told, [[&json!("a/b.ts"), &error], [&json!("linked/index.ts"), &error]]);
}

/// The build of the tests takes far more of the stack than the component, whose own is for the released gasho-daemon to
/// tell of.
#[test]
fn a_file_nested_too_deep_is_a_problem_of_that_board_plugin() {
    let thread = std::thread::Builder::new().stack_size(256 * 1024 * 1024);
    let told = thread.spawn(nested_too_deep).unwrap().join();
    told.unwrap_or_else(|why| std::panic::resume_unwind(why));
}

fn nested_too_deep() {
    let nested = |open: &str, close: &str, n: usize| {
        format!("{STATE}\nexport const deep = {}1{};", open.repeat(n), close.repeat(n))
    };
    // Unclosed brackets that are none: in texts, comments and regular expressions.
    let texts = "const t = [\"(((\", '[[[', `{{{${1}`, /[(]\\(\"/]; // (((\n".repeat(100);
    let texts = format!("{STATE}\n{}", texts.replace("const t", "var t"));
    let host = server(&[
        ("few/index.ts", &nested("[", "]", 40)),
        ("many/index.ts", &nested("1 + ", "", 400)),
        ("texts/index.ts", &texts),
        ("x-lists/index.ts", &nested("[", "]", 5000)),
        ("x-more/index.ts", &nested("1 + ", "", 1000)),
        ("x-objects/index.ts", &nested("{a:", "}", 100)),
        ("x-texts/index.ts", &nested("`${", "}`", 100)),
    ]);
    let set = call(&host, "plugins", Value::Null).unwrap();
    let problems = set["problems"].as_array().unwrap();
    let files: Vec<&Value> = problems.iter().map(|p| &p["file"]).collect();
    let deep = [
        "x-lists/index.ts",
        "x-more/index.ts",
        "x-objects/index.ts",
        "x-texts/index.ts",
    ];
    assert_eq!(files, deep, "{set}");
    for p in problems {
        assert!(
            p["error"].as_str().unwrap().contains("入れ子が深すぎる") && p["line"] == 2,
            "{p}"
        );
    }
    for name in ["few", "many", "texts"] {
        watch(&host, name);
        assert_eq!(place(&host, name, "x")["column"], "agent", "{name}");
    }
}
