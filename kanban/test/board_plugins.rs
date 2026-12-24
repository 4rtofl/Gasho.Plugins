// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The board plugins as the component runs them, where the samples do not reach: one that never ends, commands it may
//! not run, a file saved while the board shows, the clocks changing for summer time, and a rebase that stopped.

use std::fs;
use std::time::Instant;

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
            message: "この場所ではコマンドを動かせません。".into(),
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
        ("cwd/index.ts", &run("ps", r#"{ cwd: "/etc" }"#)),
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
