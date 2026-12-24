// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What plugin API 2.1 added for the daemon part, on the fake host: the images of GitHub (WIT
// github.read-attachment), the files of the repositories (files), a session's conversation (sessions.messages) and a
// question to a copy of a session (sessions.ask-copy).
#![cfg(feature = "daemon")]

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use gasho_plugin::daemon::files::{self, FileKind};
use gasho_plugin::daemon::github::{self, Attachment};
use gasho_plugin::daemon::images;
use gasho_plugin::daemon::sessions::{self, AskOptions, Message};
use gasho_plugin::testing::{FakeHost, block_on};
use gasho_plugin::time::sleep;
use gasho_plugin::{ExecError, PluginError};
use serde_json::json;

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
            src: "gasho-asset:machine-1/abc".into(),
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

#[test]
fn the_images_not_for_anyone_are_copied_for_a_screen() {
    let host = FakeHost::new();
    host.on_read_attachment(|url| match url {
        PUBLIC => Ok(None),
        PRIVATE => Ok(Some(Attachment {
            media_type: "image/png".into(),
            data: vec![1, 2, 3, 0xff],
            src: "gasho-asset:machine-1/abc".into(),
        })),
        _ => Err(ExecError::exited(1, "", "it is a video")),
    });
    let of = |n: usize| format!("https://github.com/user-attachments/assets/00000000-0000-4000-8000-{n:012}");
    // The same address in other letters is another text to the screen, and one to GitHub.
    let shouted = PRIVATE.replace("https://github.com/user", "HTTPS://GitHub.com/User");
    let not_images = [
        "https://example.com/a.png".into(),
        format!("{PRIVATE}?x"),
        PRIVATE[..PRIVATE.len() - 1].into(),
    ];
    let urls = json!([
        PRIVATE,
        PUBLIC,
        of(3),
        not_images,
        not_images[0],
        not_images[1],
        not_images[2],
        5,
        PRIVATE,
        shouted
    ]);
    let copy = "data:image/png;base64,AQID/w==";
    assert_eq!(
        block_on(images::copies(&urls)).unwrap(),
        json!({ PRIVATE: copy, shouted: copy })
    );
    assert_eq!(host.attachments_read(), [PRIVATE, PUBLIC, &of(3), PRIVATE]);
    let log = &host.logs()[0].1;
    assert!(log.starts_with(&format!("could not copy the image {}", of(3))), "{log}");

    assert_eq!(block_on(images::copies(&json!([]))).unwrap(), json!({}));
    for no_list in [json!(null), json!({}), json!(PRIVATE)] {
        assert_eq!(
            block_on(images::copies(&no_list)),
            Err(PluginError::user("画像の指定が正しくありません。"))
        );
    }
}

#[test]
fn the_copies_of_one_answer_have_a_limit() {
    let host = FakeHost::new();
    // 8 MB is 11.2 million characters: a second does not fit, and a small one after it does.
    host.on_read_attachment(|url| {
        let len = if url.ends_with('3') { 1 } else { 8 << 20 };
        Ok(Some(Attachment {
            media_type: "image/gif".into(),
            data: vec![0; len],
            src: "gasho-asset:machine-1/abc".into(),
        }))
    });
    host.answers_after(secs(1));
    let of = |n: usize| format!("https://github.com/user-attachments/assets/00000000-0000-4000-8000-{n:012}");
    let urls = json!((1..=3).map(of).collect::<Vec<_>>());
    let copies = host.run_until(async move { images::copies(&urls).await }).unwrap();
    let kept: Vec<&String> = copies.as_object().unwrap().keys().collect();
    assert_eq!(kept, [&of(1), &of(3)]);
    assert_eq!(copies[of(3)], "data:image/gif;base64,AA==");

    // 50 at most, 4 at a time: 13 s, by an answer a second.
    let host = FakeHost::new();
    host.on_read_attachment(|_| Ok(None)).answers_after(secs(1));
    let began = gasho_plugin::time::now();
    let urls = json!((0..60).map(of).collect::<Vec<_>>());
    host.run_until(async move { images::copies(&urls).await }).unwrap();
    assert_eq!(host.attachments_read().len(), 50);
    assert_eq!(gasho_plugin::time::now() - began, 13_000);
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

// ---- files on disk ----

/// A new folder in the system's temporary folder, its links followed; removed with what it holds.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("gasho-plugin-api-2-1-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir.canonicalize().unwrap())
    }

    fn path(&self, inside: &str) -> String {
        self.0.join(inside).to_str().unwrap().to_owned()
    }

    fn write(&self, inside: &str, text: impl AsRef<[u8]>) {
        let path = self.0.join(inside);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// git in the folder `inside`, with no settings but these.
    fn git(&self, inside: &str, args: &[&str]) {
        let out = Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.com",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(["-c", "init.defaultBranch=main", "-c", "protocol.file.allow=always"])
            .args(args)
            .current_dir(self.0.join(inside))
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn repository(&self, inside: &str) {
        self.write(&format!("{inside}/src/a.rs"), "fn a() {}\n");
        self.git(inside, &["init", "-q"]);
        self.git(inside, &["add", "."]);
        self.git(inside, &["commit", "-qm", "a"]);
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn repositories_that_git_made_are_read_on_disk() {
    let temp = Temp::new("git");
    temp.repository("lib");
    temp.repository("r");
    temp.git("r", &["submodule", "--quiet", "add", &temp.path("lib"), "sub"]);
    temp.git("r", &["worktree", "add", "-q", "-b", "w", &temp.path("w")]);
    let host = FakeHost::new();
    host.repositories_on_disk(&temp.0);

    let text = |inside: &str| block_on(files::read_text(&temp.path(inside)));
    assert_eq!(text("r/src/a.rs").as_deref(), Ok("fn a() {}\n"));
    assert_eq!(text("r/.git/HEAD").as_deref(), Ok("ref: refs/heads/main\n"));
    // A submodule and a worktree: their .git is a file that names their git folder, which is read too.
    assert_eq!(text("r/sub/src/a.rs").as_deref(), Ok("fn a() {}\n"));
    assert_eq!(text("r/sub/.git").as_deref(), Ok("gitdir: ../.git/modules/sub\n"));
    assert!(text("r/.git/modules/sub/HEAD").is_ok());
    assert_eq!(
        text("w/.git"),
        Ok(format!("gitdir: {}\n", temp.path("r/.git/worktrees/w")))
    );
    assert_eq!(text("r/.git/worktrees/w/HEAD").as_deref(), Ok("ref: refs/heads/w\n"));

    let entries = block_on(files::read_folder(&temp.path("r"))).unwrap();
    let names: Vec<(&str, FileKind)> = entries.iter().map(|e| (e.name.as_str(), e.kind)).collect();
    assert_eq!(
        names,
        [
            (".git", FileKind::Folder),
            (".gitmodules", FileKind::File),
            ("src", FileKind::Folder),
            ("sub", FileKind::Folder)
        ]
    );
    let a = block_on(files::stat(&temp.path("r/src/a.rs"))).unwrap().unwrap();
    assert_eq!((a.kind, a.size), (FileKind::File, 10));
    assert!(a.modified > 0);

    // What git does later is seen.
    temp.git("w", &["checkout", "-q", "-b", "later"]);
    assert_eq!(
        text("r/.git/worktrees/w/HEAD").as_deref(),
        Ok("ref: refs/heads/later\n")
    );
    assert_eq!(host.files_read()[0], temp.path("r/src/a.rs"));

    // A worktree whose folder was removed by hand: nothing is there, which stat tells and the others fail with.
    fs::remove_dir_all(temp.0.join("w")).unwrap();
    assert_eq!(block_on(files::stat(&temp.path("w/.git"))), Ok(None));
    let gone = Err(PluginError::user("ファイルがありません。"));
    assert_eq!(block_on(files::real_path(&temp.path("w/.git"))), gone);
    assert!(text("r/.git/worktrees/w/gitdir").is_ok());
}

#[test]
fn files_on_disk_have_the_rules_of_gasho_daemon() {
    let temp = Temp::new("rules");
    temp.repository("r");
    temp.write("secret", "k");
    temp.write("r/large", vec![b'a'; (1 << 20) + 1]);
    temp.write("r/most", vec![b'a'; 1 << 20]);
    temp.write("r/bytes", b"a\xff");
    let link = |to: &str, at: &str| std::os::unix::fs::symlink(to, temp.0.join(at)).unwrap();
    link("src/a.rs", "r/link");
    link("../secret", "r/out");
    link("nothing", "r/broken");
    let host = FakeHost::new();
    host.repositories_on_disk(&temp.0);

    let text = |inside: &str| block_on(files::read_text(&temp.path(inside)));
    let stat = |inside: &str| block_on(files::stat(&temp.path(inside)));
    let user = |message: &str| Err(PluginError::user(message));
    let outside = "git のリポジトリの外のファイルは、プラグインから読めません。";
    assert_eq!(text("secret"), user(outside));
    assert_eq!(text("r/out"), user(outside));
    assert_eq!(stat("secret"), Err(PluginError::user(outside)));
    assert_eq!(stat("none"), Ok(None));
    assert_eq!(text("r/none"), user("ファイルがありません。"));
    assert_eq!(text("r/broken"), user("ファイルがありません。"));
    assert_eq!(text("r/src"), user("ふつうのファイルではないので、読めません。"));
    assert_eq!(
        text("r/large"),
        user("1 MB より大きいファイルは、プラグインから読めません。")
    );
    assert_eq!(text("r/most").map(|t| t.len()), Ok(1 << 20));
    assert_eq!(text("r/bytes").as_deref(), Ok("a\u{fffd}"));
    let folder = block_on(files::read_folder(&temp.path("r/link"))).map(|_| String::new());
    assert_eq!(folder, user("フォルダーではありません。"));

    // stat tells of a link itself; the others follow it.
    assert_eq!(stat("r/link").unwrap().unwrap().kind, FileKind::Link);
    assert_eq!(text("r/link").as_deref(), Ok("fn a() {}\n"));
    assert_eq!(
        block_on(files::real_path(&temp.path("r/src/../link"))),
        Ok(temp.path("r/src/a.rs"))
    );

    // Written anew, a file has another stamp, of the same size too.
    let stamp = |inside: &str| stat(inside).unwrap().unwrap().stamp;
    let first = stamp("r/src/a.rs");
    assert_eq!(stamp("r/src/a.rs"), first);
    temp.write("r/new", "fn b() {}\n");
    fs::rename(temp.0.join("r/new"), temp.0.join("r/src/a.rs")).unwrap();
    assert_ne!(stamp("r/src/a.rs"), first);

    let failed = PluginError::user("ファイルを読めませんでした。");
    host.fail_repository_file(&temp.path("r/src/a.rs"), failed.clone());
    assert_eq!(text("r/src/a.rs"), Err(failed));
}

#[test]
fn files_on_disk_are_only_those_of_the_folders_the_test_names() {
    let temp = Temp::new("roots");
    temp.repository("r");
    temp.write("r/a/kept", "a");
    temp.write("r/b/kept", "b");
    std::os::unix::fs::symlink("../b/kept", temp.0.join("r/a/out")).unwrap();
    std::os::unix::fs::symlink("r", temp.0.join("by-link")).unwrap();
    let host = FakeHost::new();
    host.repositories_on_disk(&temp.0.join("r/a"));
    let text = |inside: &str| block_on(files::read_text(&temp.path(inside)));
    // The repository around the folder is not seen, so that a temporary folder in one is as any other.
    assert!(text("r/a/kept").is_err());
    host.repositories_on_disk(&temp.0.join("by-link"));
    // By the path as given, and by its real one.
    assert_eq!(text("by-link/b/kept").as_deref(), Ok("b"));
    assert_eq!(text("r/a/out").as_deref(), Ok("b"));
    assert_eq!(
        block_on(files::real_path(&temp.path("by-link/b"))),
        Ok(temp.path("r/b"))
    );
    // Elsewhere, there is what the test put, on no disk.
    temp.write("other/.git/HEAD", "ref: refs/heads/main\n");
    assert_eq!(block_on(files::stat(&temp.path("other"))), Ok(None));
    host.repository("/m").repository_file("/m/a", "m");
    assert_eq!(block_on(files::read_text("/m/a")).as_deref(), Ok("m"));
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
        // As gasho-daemon says it.
        let late = format!("{limit} 秒のうちに答えが返らなかったので、止めました。");
        assert_eq!(answer.take(), Some(Err(PluginError::User(late))));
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
