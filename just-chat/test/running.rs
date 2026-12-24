// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The methods that run the sessions of chats: `start`, `reopen` and `end`.

use std::cell::Cell;
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::sessions::{LaunchError, LaunchOptions, Resumed, Session, Started};
use gasho_plugin::daemon::{Call, DaemonPlugin};
use gasho_plugin::futures::future::{join, select};
use gasho_plugin::testing::{FakeHost, Started as Begun};
use gasho_plugin::time::sleep;
use gasho_plugin_just_chat::JustChat;
use serde_json::{Value, json};

/// 2026-12-24 09:00 in Japan.
const NOW: u64 = 1_798_070_400_000;

type Answer = Result<Value, PluginError>;

const REMOVING: &str = "このチャットは、削除の途中です。";

async fn call(method: &str, params: Value) -> Answer {
    let answer = JustChat::call(method.into(), params.to_string(), Call::default()).await?;
    Ok(serde_json::from_str(&answer).unwrap())
}

/// Calls a method, and waits for its answer.
fn ask(host: &FakeHost, method: &str, params: Value) -> Answer {
    host.run_until(call(method, params))
}

/// Calls a method, and runs it to where it waits for a session.
fn begin(host: &FakeHost, call: impl Future<Output = Answer> + 'static) -> Begun<Answer> {
    let begun = host.start(call);
    host.run_tasks();
    begun
}

fn chats(host: &FakeHost) -> Vec<Value> {
    let list = ask(host, "list", Value::Null).unwrap();
    list["chats"].as_array().unwrap().clone()
}

fn session(id: &str, previous_ids: &[&str]) -> Session {
    Session {
        id: id.into(),
        profile: Some("chat".into()),
        previous_ids: previous_ids.iter().map(|i| (*i).into()).collect(),
        ..Session::default()
    }
}

fn why(answer: Answer) -> String {
    match answer {
        Err(PluginError::User(why)) => why,
        other => panic!("{other:?} is not for the person"),
    }
}

fn new_host() -> FakeHost {
    let host = FakeHost::new();
    host.now(NOW).answers_after(Duration::from_secs(1));
    host.on_start(|_| {
        Ok(Started {
            id: "s1".into(),
            warning: None,
        })
    });
    host.on_resume(|_| {
        Ok(Resumed {
            id: "s2".into(),
            warning: None,
        })
    });
    host.on_remove_session(|_| Ok(()));
    host
}

/// A chat of the list with this session, which was not started a moment ago.
fn kept(host: &FakeHost, session: Option<&str>) -> Value {
    let id = ask(host, "create", json!({ "agent": "claude", "model": "opus" })).unwrap()["id"].clone();
    if let Some(session) = session {
        ask(host, "attach", json!({ "id": id, "sessionId": session })).unwrap();
    }
    id
}

#[test]
fn start_makes_a_chat_and_starts_its_session_as_a_chat_in_its_folder() {
    let host = new_host();
    host.on_start(|_| {
        Ok(Started {
            id: "s1".into(),
            warning: Some("既定のモデルが使えません。".into()),
        })
    });
    let started = ask(&host, "start", json!({ "agent": "claude", "model": "opus" })).unwrap();
    let chat = &started["chat"];
    assert_eq!(chat["sessionId"], "s1");
    assert_eq!(started["warning"], "既定のモデルが使えません。");
    assert_eq!(&chats(&host)[..], std::slice::from_ref(chat));
    let cwd = chat["cwd"].as_str().unwrap();
    assert!(Path::new(cwd).is_dir());
    let launched = LaunchOptions {
        agent: Some("claude".into()),
        model: Some("opus".into()),
        profile: Some("chat".into()),
        trust: true,
        tables: true,
        ..LaunchOptions::new(cwd)
    };
    assert_eq!(host.launches(), [launched]);

    // The Gasho server's defaults for the others.
    host.on_launch(|_| Ok("s2".into()));
    let started = ask(&host, "start", json!({ "agent": "codex" })).unwrap();
    assert_eq!(started.get("warning"), None);
    let last = host.launches().pop().unwrap();
    assert_eq!(
        (last.agent.as_deref(), last.model, last.effort),
        (Some("codex"), None, None)
    );
}

#[test]
fn a_chat_that_could_not_be_started_leaves_nothing() {
    let host = new_host();
    host.on_start(|_| Err(LaunchError::Failed("claude が見つかりません。".into())));
    let answer = ask(&host, "start", json!({ "agent": "claude" }));
    assert_eq!(why(answer), "claude が見つかりません。");
    assert!(chats(&host).is_empty());
    let folders = fs::read_dir(Path::new(&host.data_dir()).join("chats")).unwrap();
    assert_eq!(folders.count(), 0);
}

#[test]
fn a_chat_without_a_session_is_started_by_reopen_and_stays_when_that_fails() {
    let host = new_host();
    let id = kept(&host, None);
    host.on_start(|_| Err(LaunchError::Failed("起動できませんでした。".into())));
    assert_eq!(why(ask(&host, "reopen", json!({ "id": id }))), "起動できませんでした。");
    assert_eq!(chats(&host).len(), 1);
    host.on_launch(|_| Ok("s1".into()));
    let opened = ask(&host, "reopen", json!({ "id": id })).unwrap();
    assert_eq!(opened["chat"]["sessionId"], "s1");
    assert!(host.resumes().is_empty());
}

#[test]
fn reopen_goes_on_with_a_conversation_that_gasho_no_longer_lists() {
    let host = new_host();
    let id = kept(&host, Some("gone"));
    host.on_resume(|_| {
        Ok(Resumed {
            id: "s2".into(),
            warning: Some("前のモデルでは開けませんでした。".into()),
        })
    });
    let opened = ask(&host, "reopen", json!({ "id": id })).unwrap();
    assert_eq!(opened["chat"]["sessionId"], "s2");
    assert_eq!(opened["warning"], "前のモデルでは開けませんでした。");
    assert_eq!(host.resumes(), ["gone"]);
    assert_eq!(&chats(&host)[..], std::slice::from_ref(&opened["chat"]));

    let id = kept(&host, Some("lost"));
    host.on_resume(|_| Err(PluginError::user("会話の記録がありません。")));
    assert_eq!(
        why(ask(&host, "reopen", json!({ "id": id }))),
        "会話の記録がありません。"
    );
    let chat = ask(&host, "open", json!({ "id": id })).unwrap();
    assert_eq!(chat["sessionId"], "lost");
}

#[test]
fn two_screens_at_once_start_it_once() {
    let host = new_host();
    let both = |id: &Value| {
        let ask = || call("reopen", json!({ "id": id }));
        let (a, b) = host.run_until(join(ask(), ask()));
        (a.unwrap()["chat"].clone(), b.unwrap()["chat"].clone())
    };
    let (a, b) = both(&kept(&host, Some("gone")));
    assert_eq!((&a["sessionId"], &a), (&json!("s2"), &b));
    assert_eq!(host.resumes().len(), 1);
    let (a, b) = both(&kept(&host, None));
    assert_eq!((&a["sessionId"], &a), (&json!("s1"), &b));
    assert_eq!(host.launches().len(), 1);
}

#[test]
fn a_session_that_is_listed_or_was_just_opened_is_not_opened_again() {
    let host = new_host();
    let id = kept(&host, Some("gone"));
    let reopen = || ask(&host, "reopen", json!({ "id": id })).unwrap()["chat"]["sessionId"].clone();
    assert_eq!(reopen(), "s2");
    // Gasho lists it a little later.
    host.advance(Duration::from_secs(20));
    assert_eq!(reopen(), "s2");
    assert_eq!(host.resumes().len(), 1);
    // It went on under another id.
    host.sessions(&[session("s3", &["s2"])]);
    host.advance(Duration::from_secs(60));
    assert_eq!(reopen(), "s3");
    assert_eq!(host.resumes().len(), 1);
    // It is gone again.
    host.sessions(&[]);
    assert_eq!(reopen(), "s2");
    assert_eq!(host.resumes(), ["gone", "s3"]);
}

#[test]
fn end_ends_the_session_and_takes_the_chat_away() {
    let host = new_host();
    let id = kept(&host, Some("s1"));
    // Under the id it has now.
    host.sessions(&[session("s9", &["s1"])]);
    let dir = ask(&host, "open", json!({ "id": id })).unwrap()["cwd"].clone();
    assert_eq!(ask(&host, "end", json!({ "id": id })).unwrap(), json!({ "id": id }));
    assert_eq!(host.removed_sessions(), ["s9"]);
    assert!(chats(&host).is_empty());
    assert!(!Path::new(dir.as_str().unwrap()).exists());

    // One whose session Gasho lists no more has none to end; one just started has.
    host.sessions(&[]);
    let id = kept(&host, Some("gone"));
    ask(&host, "end", json!({ "id": id })).unwrap();
    assert_eq!(host.removed_sessions().len(), 1);
    let id = ask(&host, "start", json!({ "agent": "claude" })).unwrap()["chat"]["id"].clone();
    ask(&host, "end", json!({ "id": id })).unwrap();
    assert_eq!(host.removed_sessions(), ["s9", "s1"]);
}

#[test]
fn a_chat_whose_session_could_not_be_ended_stays() {
    let host = new_host();
    let id = kept(&host, Some("s1"));
    host.sessions(&[session("s1", &[])]);
    host.on_remove_session(|_| Err(PluginError::user("応答がありません。")));
    let answer = ask(&host, "end", json!({ "id": id }));
    assert_eq!(why(answer), "セッションを終了できませんでした：応答がありません。");
    let chats = chats(&host);
    assert_eq!((chats.len(), chats[0].get("removing")), (1, None));
    // It can be asked for again.
    host.on_remove_session(|_| Ok(()));
    ask(&host, "end", json!({ "id": id })).unwrap();
}

#[test]
fn a_chat_that_is_being_removed_is_not_opened_again() {
    let host = new_host();
    let id = kept(&host, Some("s1"));
    host.sessions(&[session("s1", &[])]);
    let ending = begin(&host, call("end", json!({ "id": id })));
    host.sessions(&[]);
    assert_eq!(chats(&host)[0]["removing"], true);
    let listed = begin(&host, call("reopen", json!({ "id": id })));
    assert_eq!(why(listed.take().unwrap()), REMOVING);
    assert_eq!(why(ask(&host, "end", json!({ "id": id }))), REMOVING);
    host.advance(Duration::from_secs(1));
    ending.take().unwrap().unwrap();
    assert!(host.resumes().is_empty() && host.launches().is_empty());
}

#[test]
fn a_session_opened_while_its_chat_was_removed_is_ended() {
    let host = new_host();
    let words = "チャットが削除されたので、起動したセッションを終了しました。";
    let starting = begin(&host, call("start", json!({ "agent": "claude" })));
    let id = chats(&host)[0]["id"].clone();
    ask(&host, "remove", json!({ "id": id })).unwrap();
    host.advance(Duration::from_secs(5));
    assert_eq!(why(starting.take().unwrap()), words);
    assert_eq!(host.removed_sessions(), ["s1"]);

    let id = kept(&host, Some("gone"));
    let opening = begin(&host, call("reopen", json!({ "id": id })));
    ask(&host, "startRemove", json!({ "id": id })).unwrap();
    host.on_remove_session(|_| Err(PluginError::user("応答がありません。")));
    host.advance(Duration::from_secs(5));
    let words = "チャットが削除されましたが、再開したセッションを終了できませんでした：応答がありません。";
    assert_eq!(why(opening.take().unwrap()), words);
    assert_eq!(host.removed_sessions(), ["s1", "s2"]);
}

#[test]
fn a_session_that_the_list_cannot_keep_is_ended() {
    let host = new_host();
    let id = kept(&host, Some("gone"));
    let opening = begin(&host, call("reopen", json!({ "id": id })));
    let file = Path::new(&host.data_dir()).join("chats.json");
    let before = fs::read_to_string(&file).unwrap();
    fs::write(&file, "{").unwrap();
    host.advance(Duration::from_secs(5));
    assert!(why(opening.take().unwrap()).contains("JSON として読めません"));
    assert_eq!(host.removed_sessions(), ["s2"]);
    fs::write(&file, before).unwrap();
    assert_eq!(chats(&host)[0]["sessionId"], "gone");
}

/// Claude Code goes on under the id it had: the list is right as it is.
#[test]
fn a_session_opened_again_under_its_own_id_goes_on_when_the_list_cannot_be_written() {
    let host = new_host();
    host.on_resume(|id| {
        Ok(Resumed {
            id: id.into(),
            warning: Some("モデルを切り替えられませんでした".into()),
        })
    });
    let id = kept(&host, Some("gone"));
    let dir = host.data_dir();
    let may_write = |mode| fs::set_permissions(&dir, Permissions::from_mode(mode)).unwrap();
    may_write(0o555);
    let opened = ask(&host, "reopen", json!({ "id": id }));
    may_write(0o755);
    let opened = opened.unwrap();
    assert_eq!(opened["chat"]["sessionId"], "gone");
    let warning = opened["warning"].as_str().unwrap();
    assert!(warning.starts_with("モデルを切り替えられませんでした\nチャットの一覧に書けませんでした："));
    assert!(host.removed_sessions().is_empty());
    assert_eq!(chats(&host)[0]["sessionId"], "gone");
}

/// It went on before the chat was opened here: another screen or chat may show it.
#[test]
fn a_session_that_already_ran_is_never_ended_when_the_list_cannot_keep_it() {
    let host = new_host();
    let id = kept(&host, Some("s1"));
    let other = kept(&host, Some("s9"));
    // It went on under another id, which is to be kept.
    let sessions = [session("s3", &["s1"]), session("s9", &[])];
    host.sessions(&sessions);
    let dir = host.data_dir();
    let may_write = |mode| fs::set_permissions(&dir, Permissions::from_mode(mode)).unwrap();
    may_write(0o555);
    let refused = ask(&host, "reopen", json!({ "id": id }));
    let as_it_is = ask(&host, "reopen", json!({ "id": other }));
    may_write(0o755);
    assert!(refused.is_err());
    assert_eq!(as_it_is.unwrap()["chat"]["sessionId"], "s9");
    host.advance(Duration::from_secs(60));
    assert!(host.removed_sessions().is_empty() && host.resumes().is_empty());
    assert_eq!(
        ask(&host, "reopen", json!({ "id": id })).unwrap()["chat"]["sessionId"],
        "s3"
    );
}

#[test]
fn what_is_asked_for_wrongly_is_refused() {
    let host = new_host();
    let calls = Rc::new(Cell::new(0));
    let counted = calls.clone();
    host.on_launch(move |_| {
        counted.set(counted.get() + 1);
        Ok("s1".into())
    });
    why(ask(&host, "start", json!({ "agent": "gpt" })));
    for method in ["reopen", "end"] {
        assert_eq!(
            why(ask(&host, method, json!({ "id": "../x" }))),
            "チャットの ID が正しくありません。"
        );
        let missing = json!({ "id": "0b8e7c1a-1111-4222-8333-944445555661" });
        assert_eq!(
            why(ask(&host, method, missing)),
            "このチャットは見つかりません。削除されたかもしれません。"
        );
    }
    assert_eq!(calls.get(), 0);
}

#[test]
fn what_was_begun_ends_also_when_nobody_waits_for_it() {
    let host = new_host();
    let ask_and_leave = |method: &'static str, params: Value| {
        let left = async move {
            // Gone before the session is there.
            let gone = sleep(Duration::from_millis(500));
            select(Box::pin(call(method, params)), Box::pin(gone)).await;
        };
        host.run_until(left);
        host.advance(Duration::from_secs(5));
    };
    ask_and_leave("start", json!({ "agent": "claude" }));
    let chat = chats(&host).remove(0);
    assert_eq!(chat["sessionId"], "s1");
    ask_and_leave("end", json!({ "id": chat["id"] }));
    assert_eq!(host.removed_sessions(), ["s1"]);
    assert!(chats(&host).is_empty());
}
