// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What plugin API 2.1 added for the daemon part, on the fake host: the images of GitHub (WIT
// github.read-attachment), the files of the repositories (files), a session's conversation (sessions.messages) and a
// question to a copy of a session (sessions.ask-copy).
#![cfg(feature = "daemon")]

use std::time::Duration;

use gasho_plugin::daemon::files::{self, FileKind};
use gasho_plugin::daemon::github::{self, Attachment};
use gasho_plugin::daemon::sessions::{self, AskOptions, Message};
use gasho_plugin::testing::{FakeHost, block_on};
use gasho_plugin::time::sleep;
use gasho_plugin::{ExecError, PluginError};

const PUBLIC: &str = "https://github.com/user-attachments/assets/00000000-0000-4000-8000-000000000001";
const PRIVATE: &str = "https://github.com/user-attachments/assets/00000000-0000-4000-8000-000000000002";

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

// ---- images ----

#[test]
fn an_image_is_read_or_is_for_anyone_or_fails() {
    let host = FakeHost::new();
    host.on_read_attachment(|url| match url {
        PUBLIC => Ok(None),
        PRIVATE => Ok(Some(Attachment {
            media_type: "image/png".into(),
            data: vec![0x89, b'P'],
        })),
        _ => Err(ExecError {
            for_person: true,
            ..ExecError::exited(1, "", "")
        }),
    });
    assert_eq!(block_on(github::read_attachment(PUBLIC)), Ok(None));
    let image = block_on(github::read_attachment(PRIVATE)).unwrap().unwrap();
    assert_eq!((image.media_type.as_str(), image.data.len()), ("image/png", 2));
    assert!(block_on(github::read_attachment("https://example.com/a.png")).is_err());
    assert_eq!(host.attachments_read(), [PUBLIC, PRIVATE, "https://example.com/a.png"]);
}

// ---- files ----

#[test]
fn the_files_of_a_repository_are_read() {
    let host = FakeHost::new();
    host.now(5_000)
        .repository("/r")
        .repository_file("/r/src/a.rs", "fn a() {}\n")
        .repository_folder("/r/empty")
        .repository_link("/r/link", "src/a.rs");

    let a = block_on(files::stat("/r/src/a.rs")).unwrap().unwrap();
    assert_eq!((a.kind, a.size, a.modified), (FileKind::File, 10, 5_000));
    assert_eq!(block_on(files::stat("/r/src")).unwrap().unwrap().kind, FileKind::Folder);
    // A link itself, and nothing.
    assert_eq!(block_on(files::stat("/r/link")).unwrap().unwrap().kind, FileKind::Link);
    assert_eq!(block_on(files::stat("/r/none")), Ok(None));

    let names = |path: &str| -> Vec<(String, FileKind)> {
        let entries = block_on(files::read_folder(path)).unwrap();
        entries.into_iter().map(|e| (e.name, e.kind)).collect()
    };
    assert_eq!(
        names("/r"),
        [
            (".git".into(), FileKind::Folder),
            ("empty".into(), FileKind::Folder),
            ("link".into(), FileKind::Link),
            ("src".into(), FileKind::Folder)
        ]
    );
    assert_eq!(names("/r/empty"), []);

    assert_eq!(block_on(files::read_text("/r/link")).as_deref(), Ok("fn a() {}\n"));
    assert_eq!(
        block_on(files::real_path("/r/src/../link")).as_deref(),
        Ok("/r/src/a.rs")
    );
    assert!(block_on(files::read_text("/r/src")).is_err());
    assert!(block_on(files::read_text("/r/none")).is_err());
    assert!(block_on(files::read_folder("/r/src/a.rs")).is_err());
    assert_eq!(host.files_read()[0], "/r/src/a.rs");
}

#[test]
fn a_file_written_anew_has_another_stamp() {
    let host = FakeHost::new();
    host.repository("/r").repository_file("/r/a", "1");
    let stamp = || block_on(files::stat("/r/a")).unwrap().unwrap().stamp;
    let first = stamp();
    assert_eq!(stamp(), first);
    // Of the same size, at the same time.
    host.repository_file("/r/a", "2");
    assert_ne!(stamp(), first);
    host.remove_repository_file("/r/a");
    assert_eq!(block_on(files::stat("/r/a")), Ok(None));
}

#[test]
fn files_outside_the_repositories_are_refused_as_gasho_daemon_does() {
    let host = FakeHost::new();
    host.repository("/r")
        .repository_file("/secret/key", "k")
        .repository_link("/r/out", "/secret/key")
        // A worktree: its .git is a file that names its git folder, which is one too.
        .repository_file("/r/.git/worktrees/w/HEAD", "ref: refs/heads/w\n")
        .repository_file("/r/.git/worktrees/w/commondir", "../..\n")
        .repository_file("/w/.git", "gitdir: /r/.git/worktrees/w\n")
        .repository_file("/w/a", "a");
    let outside = Err(PluginError::user(
        "git のリポジトリの外のファイルは、プラグインから読めません。",
    ));
    assert_eq!(block_on(files::read_text("/secret/key")), outside);
    assert_eq!(block_on(files::read_text("/r/out")), outside);
    assert_eq!(block_on(files::real_path("/secret")), outside);
    assert_eq!(block_on(files::stat("/secret/none")), Ok(None));
    assert_eq!(block_on(files::read_text("/w/a")).as_deref(), Ok("a"));
    assert_eq!(
        block_on(files::read_text("/r/.git/worktrees/w/HEAD")).as_deref(),
        Ok("ref: refs/heads/w\n")
    );
    assert!(block_on(files::stat("r/a")).is_err(), "a path that is not absolute");
}

#[test]
fn a_file_fails_as_the_test_says() {
    let host = FakeHost::new();
    let failed = PluginError::user("ファイルを読めませんでした。");
    host.repository("/r")
        .repository_file("/r/a", "a")
        .fail_repository_file("/r/a", failed.clone());
    assert_eq!(block_on(files::read_text("/r/a")), Err(failed.clone()));
    assert_eq!(block_on(files::stat("/r/a")), Err(failed));
    host.repository_file("/r/a", "b");
    assert_eq!(block_on(files::read_text("/r/a")).as_deref(), Ok("b"));
}

// ---- conversations ----

fn said(role: &str, text: &str) -> Message {
    Message {
        id: Some(format!("m-{text}")),
        role: role.into(),
        text: text.into(),
        at: Some(1_000),
    }
}

#[test]
fn the_end_of_a_conversation_is_read() {
    let host = FakeHost::new();
    host.on_messages(|call| match call.id.as_str() {
        "s1" => Ok(vec![said("user", "1"), said("assistant", "2"), said("user", "3")]),
        "long" => Ok((0..60).map(|n| said("user", &n.to_string())).collect()),
        _ => Err(PluginError::user("セッションがありません。")),
    });
    assert_eq!(
        block_on(sessions::messages("s1", 2)),
        Ok(vec![said("assistant", "2"), said("user", "3")])
    );
    assert_eq!(block_on(sessions::messages("long", 1_000)).unwrap().len(), 50);
    assert!(block_on(sessions::messages("s9", 2)).is_err());
    let asked: Vec<(String, u32)> = host
        .messages_read()
        .into_iter()
        .map(|c| (c.id, c.max_messages))
        .collect();
    assert_eq!(asked, [("s1".into(), 2), ("long".into(), 1_000), ("s9".into(), 2)]);
}

// ---- a question to a copy ----

#[test]
fn a_copy_of_a_session_answers_after_a_while() {
    let host = FakeHost::new();
    host.on_ask_copy(|call| {
        let prompt = call.prompt.clone();
        Ok(Box::pin(async move {
            sleep(secs(20)).await;
            match prompt.as_str() {
                "いま？" => Ok("試験を流しています。".into()),
                _ => Err(PluginError::user("答えが空でした。")),
            }
        }))
    });
    assert_eq!(sessions::can_ask_copy("s1"), Ok(()));
    let options = AskOptions {
        model: Some("haiku".into()),
        ..AskOptions::default()
    };
    let asked = sessions::ask_copy("s1", "いま？", options.clone()).unwrap();
    let copy = host.copies().remove(0);
    assert_eq!((copy.call.id.as_str(), copy.call.prompt.as_str()), ("s1", "いま？"));
    assert_eq!(copy.call.options, options);

    let answer = host.start(async move { asked.answer().await });
    host.advance(secs(19));
    assert!(!answer.is_done() && !copy.is_answered());
    host.advance(secs(1));
    assert_eq!(answer.take(), Some(Ok("試験を流しています。".into())));
    // Dropped after its answer: nothing was stopped.
    assert!(copy.is_answered() && !copy.is_stopped());

    let asked = sessions::ask_copy("s1", "", AskOptions::default()).unwrap();
    assert_eq!(
        host.run_until(asked.answer()),
        Err(PluginError::user("答えが空でした。"))
    );
}

#[test]
fn a_question_that_is_dropped_stops_the_copy() {
    let host = FakeHost::new();
    host.on_ask_copy(|_| {
        Ok(Box::pin(async {
            sleep(secs(60)).await;
            Ok("遅い答え".into())
        }))
    });
    let asked = sessions::ask_copy("s1", "?", AskOptions::default()).unwrap();
    host.advance(secs(10));
    let copy = host.copies().remove(0);
    assert!(!copy.is_stopped());
    drop(asked);
    assert!(copy.is_stopped());
    host.advance(secs(100));
    assert!(!copy.is_answered());
}

#[test]
fn a_question_is_refused_or_takes_too_long() {
    let host = FakeHost::new();
    host.on_can_ask_copy(|id| match id {
        "qwen" => Err("このセッションの写しには聞けません。".into()),
        _ => Ok(()),
    })
    .on_ask_copy(|call| match call.id.as_str() {
        "s9" => Err(PluginError::user("セッションがありません。")),
        _ => Ok(Box::pin(std::future::pending())),
    });
    let why = "このセッションの写しには聞けません。";
    assert_eq!(sessions::can_ask_copy("qwen"), Err(why.into()));
    let ask = |id: &str, options| sessions::ask_copy(id, "?", options).map(|_| ());
    assert_eq!(ask("qwen", AskOptions::default()), Err(PluginError::user(why)));
    assert_eq!(
        ask("s9", AskOptions::default()),
        Err(PluginError::user("セッションがありません。"))
    );
    assert!(host.copies().is_empty());

    // 90 s when not set; from 10 s to 110 s.
    for (timeout_ms, limit) in [(None, 90), (Some(1), 10), (Some(20_000), 20), (Some(u32::MAX), 110)] {
        let options = AskOptions {
            timeout_ms,
            ..AskOptions::default()
        };
        let asked = sessions::ask_copy("s1", "?", options).unwrap();
        let answer = host.start(async move { asked.answer().await });
        host.advance(secs(limit - 1));
        assert!(!answer.is_done(), "{timeout_ms:?}");
        host.advance(secs(1));
        assert!(
            matches!(answer.take(), Some(Err(PluginError::User(_)))),
            "{timeout_ms:?}"
        );
    }
}

#[test]
fn without_an_answer_of_the_test_they_fail_as_without_the_permission() {
    let _host = FakeHost::new();
    let e = block_on(github::read_attachment(PRIVATE)).unwrap_err();
    assert!(e.for_person && e.message.contains("github.read"), "{e:?}");
    let e = block_on(files::stat("/r")).unwrap_err();
    assert!(e.message().contains("files.read"), "{e:?}");
    let e = block_on(sessions::messages("s1", 1)).unwrap_err();
    assert!(e.message().contains("session.read"), "{e:?}");
    assert!(sessions::can_ask_copy("s1").unwrap_err().contains("session.ask"));
    let Err(e) = sessions::ask_copy("s1", "?", AskOptions::default()) else {
        panic!("asked");
    };
    assert!(e.message().contains("session.ask"), "{e:?}");
}
