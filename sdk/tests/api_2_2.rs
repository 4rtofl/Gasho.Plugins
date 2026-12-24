// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What plugin API 2.2 added besides the views (view.rs, parts_2.rs), on the fake host: for the daemon part and for the
// hub part.
#![cfg(any(feature = "daemon", feature = "hub"))]

use std::time::Duration;

use gasho_plugin::testing::{FakeHost, block_on};
use gasho_plugin::view::Session;

fn session() -> Session {
    Session {
        id: "s1".into(),
        title: Some("API 2.2 の SDK".into()),
        started_at: Some(1_000),
        last_activity_at: Some(2_000),
        pending_inputs: 1,
        background: 2,
        awaiting: Some("CI の終わり".into()),
        previous_ids: vec!["s0".into()],
        model: Some("opus".into()),
        ..Default::default()
    }
}

#[cfg(feature = "daemon")]
mod daemon {
    use super::*;
    use gasho_plugin::ExecError;
    use gasho_plugin::daemon::github::{self, Attachment, WriteOptions};
    use gasho_plugin::daemon::sessions::{self, LaunchError, LaunchOptions, Started};
    use gasho_plugin::daemon::worktrees::{self, RemoveOptions, RemoveUnusedError, Removed};

    #[test]
    fn a_session_tells_its_title_and_what_it_does() {
        let host = FakeHost::new();
        host.sessions(&[session()]);
        assert_eq!(sessions::get("s1"), Some(session()));
    }

    #[test]
    fn a_session_is_started_with_what_did_not_work() {
        let host = FakeHost::new();
        host.on_start(|o| match o.model.as_deref() {
            Some("none") => Ok(Started {
                id: "s2".into(),
                warning: Some("モデル none はありません。".into()),
            }),
            _ => Ok(Started {
                id: "s1".into(),
                warning: None,
            }),
        });
        let options = LaunchOptions {
            model: Some("none".into()),
            tables: true,
            ..LaunchOptions::new("/r")
        };
        let started = block_on(sessions::start(options.clone())).unwrap();
        assert_eq!(started.warning.as_deref(), Some("モデル none はありません。"));
        // launch is start without the warning: both are kept in one list.
        assert_eq!(block_on(sessions::launch(LaunchOptions::new("/r"))), Ok("s1".into()));
        assert_eq!(host.launches(), [options, LaunchOptions::new("/r")]);
        let _host = FakeHost::new();
        let refused = block_on(sessions::start(LaunchOptions::new("/r")));
        assert!(matches!(refused, Err(LaunchError::Failed(why)) if why.contains("session.launch")));
    }

    #[test]
    fn a_worktree_is_removed_only_when_it_is_not_used() {
        let host = FakeHost::new();
        host.on_remove_unused_worktree(|call| match call.path.as_str() {
            "/used" => Err(RemoveUnusedError::InUse("s1 が作業中です".into())),
            _ => Ok(Removed {
                sessions: vec!["s1".into()],
                warning: None,
            }),
        });
        let hour = Duration::from_secs(3600);
        let remove = |path: &str| block_on(worktrees::remove_unused(path, RemoveOptions::default(), hour));
        assert_eq!(remove("/w").unwrap().sessions, ["s1"]);
        assert_eq!(remove("/used"), Err(RemoveUnusedError::InUse("s1 が作業中です".into())));
        let calls = host.removed_unused_worktrees();
        assert_eq!((calls[0].path.as_str(), calls[0].unused_for), ("/w", hour));
        assert!(host.removed_worktrees().is_empty());
        let _host = FakeHost::new();
        let refused = remove("/w");
        assert!(matches!(refused, Err(RemoveUnusedError::Failed(why)) if why.contains("worktree.remove")));
    }

    #[test]
    fn a_change_of_github_says_what_it_is_in_the_operations_log() {
        let host = FakeHost::new();
        host.on_github(|call| match call.args[2].as_str() {
            "17" => Ok(github::Output {
                stdout: String::new(),
                stderr: String::new(),
            }),
            _ => Err(ExecError::exited(1, "", "not found")),
        });
        let edit = |n: &str| ["issue", "edit", n, "--add-label", "bug"].map(str::to_owned).to_vec();
        block_on(github::write_noted(
            "#17 のラベルを変える",
            edit("17"),
            WriteOptions::repo("o/r"),
        ))
        .unwrap();
        block_on(github::write(edit("17"), WriteOptions::repo("o/r"))).unwrap();
        assert!(
            block_on(github::write_noted(
                "#18 のラベルを変える",
                edit("18"),
                WriteOptions::repo("o/r")
            ))
            .is_err()
        );
        let summaries: Vec<Option<String>> = host.github_calls().into_iter().map(|c| c.summary).collect();
        let noted = |s: &str| Some(s.to_owned());
        assert_eq!(
            summaries,
            [noted("#17 のラベルを変える"), None, noted("#18 のラベルを変える")]
        );
        assert!(host.github_calls().iter().all(|c| c.write));
        assert_eq!(
            host.operations(),
            [
                "#17 のラベルを変える",
                "gh issue edit 17 --add-label bug",
                "#18 のラベルを変える"
            ]
        );
    }

    #[test]
    fn an_image_of_a_private_repository_has_a_src_for_the_views() {
        let host = FakeHost::new();
        host.on_read_attachment(|url| {
            Ok(url.ends_with("private").then(|| Attachment {
                media_type: "image/png".into(),
                data: vec![1],
                src: "gasho-asset:machine-1/abc".into(),
            }))
        });
        let image = block_on(github::read_attachment("https://github.com/private"))
            .unwrap()
            .unwrap();
        assert_eq!(image.src, "gasho-asset:machine-1/abc");
        // Only what a view takes, without its bytes: the URL itself for one that anyone may read.
        let src = |url: &str| block_on(github::attachment_src(url)).unwrap();
        assert_eq!(src("https://github.com/private"), "gasho-asset:machine-1/abc");
        assert_eq!(src("https://github.com/public"), "https://github.com/public");
    }
}

#[cfg(feature = "hub")]
mod hub {
    use super::*;
    use gasho_plugin::PluginError;
    use gasho_plugin::daemons::{self, Agent, AgentModel, CallOptions, WorkingServer};
    use gasho_plugin::hub::host;
    use serde_json::json;

    #[test]
    fn a_working_server_tells_its_agents_and_their_models() {
        let fake = FakeHost::new();
        let server = WorkingServer {
            online: true,
            agents: vec![Agent {
                id: "claude".into(),
                status: "available".into(),
                can_launch: true,
                operations: vec!["model".into()],
                models: vec![AgentModel {
                    id: "opus".into(),
                    name: "Opus".into(),
                    efforts: vec!["low".into(), "high".into()],
                    default_effort: Some("high".into()),
                }],
            }],
            profiles: vec!["chat".into()],
            ..Default::default()
        };
        fake.working_servers(std::slice::from_ref(&server))
            .sessions(&[session()]);
        assert_eq!(daemons::all(), [server]);
        assert_eq!(daemons::sessions(), [session()]);
    }

    #[test]
    fn a_call_says_what_it_does_and_how_long_it_may_take() {
        let fake = FakeHost::new();
        fake.on_daemon_call(|_| Ok("{}".into()));
        let options = CallOptions {
            summary: Some("#17 のラベルを変える".into()),
            timeout: Some(Duration::from_secs(5)),
        };
        block_on(daemons::call_with("m", "label", "{}", options.clone())).unwrap();
        block_on(daemons::call("m", "list", "{}")).unwrap();
        let calls = fake.daemon_calls();
        assert_eq!((calls[0].method.as_str(), &calls[0].options), ("label", &options));
        assert_eq!(calls[1].options, CallOptions::default());
        assert_eq!(fake.operations(), ["#17 のラベルを変える"]);
    }

    #[test]
    fn a_setting_of_the_hub_part_is_set() {
        let fake = FakeHost::new();
        fake.settings(json!({ "names": [], "limit": 5 }));
        block_on(host::set_setting("names", &json!(["a"]))).unwrap();
        assert_eq!(host::settings()["names"], json!(["a"]));
        assert_eq!(fake.settings_set(), [("names".to_owned(), json!(["a"]))]);
        fake.on_set_setting(|name, _| Err(PluginError::user(format!("{name} は変えられません。"))));
        let refused = block_on(host::set_setting("limit", &json!("x")));
        assert_eq!(refused, Err(PluginError::user("limit は変えられません。")));
        assert_eq!(host::settings()["limit"], json!(5));
    }
}
