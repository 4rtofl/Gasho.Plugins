// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The conversations of 「プラグインを作る」: with Claude Code about a board plugin, in a Gasho session of the board
//! plugins' folder (where AGENTS.md tells how to write one). The one last used for each board plugin is kept in chats.json
//! of the kanban's data-dir, by its session's id; the conversation itself is Claude Code's, on the working server. One
//! whose session ended is opened again where it was. For one board plugin, one thing at a time, whichever screen asked.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use gasho_plugin::PluginError;
use gasho_plugin::daemon::host::{self, LogLevel};
use gasho_plugin::daemon::sessions::{self, InputOptions, LaunchError, LaunchOptions, Session, Started};
use gasho_plugin::files::write_json;
use gasho_plugin::text::{from_json, js_len};
use gasho_plugin::time::now;
use serde_json::{Map, Value};

use crate::card::{Chat, ChatState, Done, Made, RepoChange, Watched, new_plugin_problem};
use crate::daemon::board::is_plugin_name;
use crate::daemon::lock::{Lock, Turn};
use crate::daemon::{folder, hold, reader};

/// A session just started or opened again is among Gasho's a little later (ms).
const STARTING_MS: u64 = 30_000;
/// A question of Claude's left unanswered that long (ms) is no work.
const WAITING_MS: u64 = 10 * 60_000;

/// A session started or opened again here.
struct Begun {
    at: u64,
    /// It came among Gasho's.
    listed: bool,
}

gasho_plugin::part_static! {
    static LINES: RefCell<HashMap<String, Lock>> = RefCell::default();
    /// By their ids.
    static BEGUN: RefCell<HashMap<String, Begun>> = RefCell::default();
}

// ---- which conversation is each board plugin's ----

fn file() -> PathBuf {
    Path::new(&host::data_dir()).join("chats.json")
}

fn is_session(id: &str) -> bool {
    (1..=200).contains(&js_len(id))
}

/// { plugin: sessionId }: as the file has it now. A broken file is taken for none.
pub fn all() -> Map<String, Value> {
    let read = std::fs::read(file()).ok();
    let read = read.and_then(|b| from_json::<Value>(&String::from_utf8_lossy(&b)).ok());
    let Some(Value::Object(mut chats)) = read else {
        return Map::new();
    };
    chats.retain(|name, id| is_plugin_name(name) && id.as_str().is_some_and(is_session));
    chats
}

/// Keeps `session` as the conversation of `plugin`, or forgets the plugin's when there is none; all of them.
fn keep(plugin: &str, session: Option<&str>) -> Result<Map<String, Value>, PluginError> {
    let mut next = all();
    match session {
        Some(id) => drop(next.insert(plugin.into(), id.into())),
        None => drop(next.shift_remove(plugin)),
    }
    write_json(file(), &next).map_err(|e| PluginError::user(format!("会話を覚えられませんでした：{e}")))?;
    Ok(next)
}

/// Keeps { plugin, sessionId }, or forgets the plugin's without `sessionId`: what the kanban's screen asked before 1.5.
#[cfg(not(target_family = "wasm"))]
pub fn remember(params: &Value) -> Result<Map<String, Value>, PluginError> {
    let plugin = params["plugin"].as_str().filter(|p| is_plugin_name(p));
    let session = params.get("sessionId");
    let Some(plugin) = plugin.filter(|_| session.is_none_or(|s| s.as_str().is_some_and(is_session))) else {
        return Err(PluginError::user("覚える会話の指定が正しくありません。"));
    };
    keep(plugin, session.and_then(Value::as_str))
}

/// The session that runs the conversation `id` now: that one, or the one that went on from it under another id (/clear).
fn session_of(id: &str, sessions: &[Session]) -> Option<Session> {
    let same = sessions.iter().find(|s| s.id == id);
    let next = || sessions.iter().find(|s| s.previous_ids.iter().any(|p| p == id));
    same.or_else(next).cloned()
}

fn state_of(id: &str) -> ChatState {
    BEGUN.with(|b| match b.borrow().get(id) {
        Some(b) if now().saturating_sub(b.at) < STARTING_MS => ChatState::Starting,
        Some(b) if !b.listed => ChatState::Unlisted,
        _ => ChatState::Gone,
    })
}

fn chat(id: &str, sessions: &[Session]) -> Chat {
    match session_of(id, sessions) {
        Some(s) => Chat {
            session_id: s.id,
            state: ChatState::Listed,
        },
        None => Chat {
            session_id: id.into(),
            state: state_of(id),
        },
    }
}

fn chat_of(plugin: &str) -> Option<Chat> {
    Some(chat(all().get(plugin)?.as_str()?, &sessions::all()))
}

/// The conversations, by their board plugins.
pub fn told() -> BTreeMap<String, Chat> {
    let sessions = sessions::all();
    let all = all().into_iter();
    all.filter_map(|(plugin, id)| Some((plugin, chat(id.as_str()?, &sessions))))
        .collect()
}

/// The board plugin whose conversation works, or asked something just before.
pub fn working() -> Option<String> {
    let sessions = sessions::all();
    let works = |id: &Value| {
        let session = id.as_str().and_then(|id| session_of(id, &sessions));
        session.is_some_and(|s| match s.status.as_str() {
            "busy" => true,
            "waiting" => s
                .last_activity_at
                .is_some_and(|at| now().saturating_sub(at) < WAITING_MS),
            _ => false,
        })
    };
    all().into_iter().find(|(_, id)| works(id)).map(|(plugin, _)| plugin)
}

/// The sessions changed: remembers those that came among Gasho's, and the id a conversation goes on under.
pub fn follow() {
    let sessions = sessions::all();
    BEGUN.with(|b| {
        for (id, begun) in b.borrow_mut().iter_mut() {
            begun.listed = begun.listed || session_of(id, &sessions).is_some();
        }
    });
    for (plugin, id) in all() {
        let was = id.as_str().unwrap_or_default();
        let Some(now) = session_of(was, &sessions).filter(|s| s.id != was) else {
            continue;
        };
        if let Err(e) = keep(&plugin, Some(&now.id)) {
            host::log(LogLevel::Warn, &format!("kanban: {}", e.message()));
        }
    }
}

fn begun(id: &str) {
    let begun = Begun {
        at: now(),
        listed: false,
    };
    BEGUN.with(|b| b.borrow_mut().insert(id.into(), begun));
}

// ---- what the panel asks ----

/// The board plugin that `params` names, and a place in its line: to take at once, before anything is waited for.
pub fn turn(params: &Value) -> Result<(String, Turn), PluginError> {
    let plugin = params["plugin"].as_str().filter(|p| is_plugin_name(p));
    let plugin = plugin.ok_or_else(|| PluginError::user("カンバン用のプラグインの指定が正しくありません。"))?;
    let turn = LINES.with(|l| l.borrow_mut().entry(plugin.into()).or_default().turn());
    Ok((plugin.into(), turn))
}

/// { name, sample, repos }: makes the folder of a new board plugin, empty or a copy of the sample, and chooses it for the
/// watched repositories of `repos` (their paths, as chosen). The board waits from now for what Claude will write in it.
pub async fn make(params: &Value) -> Result<Made, PluginError> {
    let repos: Option<Vec<&str>> = params["repos"]
        .as_array()
        .and_then(|all| all.iter().map(Value::as_str).collect());
    let (Some(name), Some(sample), Some(repos)) = (params["name"].as_str(), params["sample"].as_bool(), repos) else {
        return Err(PluginError::user("作るプラグインの指定が正しくありません。"));
    };
    if let Some(problem) = new_plugin_problem(name, folder::names().iter().chain(all().keys())) {
        return Err(PluginError::user(problem));
    }
    hold::wait(name, false);
    let made = folder::create(name, sample).await;
    let changed = made.map_err(|e| {
        hold::let_go(name);
        PluginError::user(format!("{name} を作れませんでした：{e}"))
    })?;
    reader::plugins_changed(&changed);
    let of_new = |w: &Watched| repos.contains(&w.path.as_str());
    let chosen = reader::watched().into_iter().filter(of_new);
    let plugins: BTreeMap<String, Option<String>> = chosen.map(|w| (w.path, Some(name.into()))).collect();
    if plugins.is_empty() {
        return Ok(Made::default());
    }
    let change = RepoChange {
        plugins,
        ..RepoChange::default()
    };
    let warning = reader::choose(change).await.err();
    let used = reader::watched().into_iter().filter(of_new);
    let used = used.map(|w| w.repo.unwrap_or(w.path)).collect();
    Ok(Made {
        repos: used,
        warning: warning.map(|e| e.message().into()),
    })
}

/// Opens the conversation `id` of `plugin` again, as a new session that goes on with it.
async fn reopen(plugin: &str, id: &str) -> Result<Started, PluginError> {
    let again = sessions::resume(id).await?;
    begun(&again.id);
    keep(plugin, Some(&again.id))?;
    Ok(Started {
        id: again.id,
        warning: again.warning,
    })
}

enum Found {
    Here(Started),
    NeedsTrust(Vec<String>),
}

/// The session of the conversation of `plugin`: the one going on, the last one opened again when it ended, or a new one.
async fn session(plugin: &str, trust: bool) -> Result<Found, PluginError> {
    let here = |id: String| Found::Here(Started { id, warning: None });
    match chat_of(plugin) {
        Some(chat) if chat.state != ChatState::Gone => return Ok(here(chat.session_id)),
        Some(chat) => {
            if let Ok(again) = reopen(plugin, &chat.session_id).await {
                return Ok(Found::Here(again));
            }
        }
        None => {}
    }
    let options = LaunchOptions {
        trust,
        tables: true,
        ..LaunchOptions::new(folder::dir().to_string_lossy())
    };
    match sessions::start(options).await {
        Ok(started) => {
            begun(&started.id);
            keep(plugin, Some(&started.id))?;
            Ok(Found::Here(started))
        }
        Err(LaunchError::NeedsTrust(warnings)) => Ok(Found::NeedsTrust(warnings)),
        Err(LaunchError::Failed(why)) => Err(PluginError::user(why)),
    }
}

async fn deliver(plugin: &str, params: &Value) -> Result<Done, PluginError> {
    let text = params["text"].as_str().filter(|t| !t.is_empty());
    let text = text.ok_or_else(|| PluginError::user("送る文がありません。"))?;
    let Started { id, warning } = match session(plugin, params["trust"] == true).await? {
        Found::Here(started) => started,
        Found::NeedsTrust(needs_trust) => return Ok(Done::NeedsTrust { needs_trust }),
    };
    let sent = sessions::send_input(&id, text, InputOptions::default()).await?;
    let warnings: Vec<String> = warning.into_iter().chain(sent.warning).collect();
    Ok(Done::Session {
        session_id: id,
        warning: (!warnings.is_empty()).then(|| warnings.join("\n")),
    })
}

/// { plugin, text, trust? }: sends a message to the conversation of the board plugin. The board waits meanwhile, while
/// the person is asked whether to trust the folder too, and then for the work.
pub async fn tell(params: &Value, plugin: &str) -> Result<Done, PluginError> {
    hold::wait(plugin, false);
    let done = deliver(plugin, params).await;
    match done {
        Ok(Done::Session { .. }) => hold::wait(plugin, true),
        Ok(Done::NeedsTrust { .. }) => {}
        Err(_) => hold::let_go(plugin),
    }
    done
}

/// Opens the conversation of `plugin` again when its session ended.
pub async fn open(plugin: &str) -> Result<Done, PluginError> {
    let chat = chat_of(plugin).ok_or_else(|| PluginError::user("この会話は、もうありません。"))?;
    let session = match chat.state {
        ChatState::Gone => reopen(plugin, &chat.session_id).await?,
        _ => Started {
            id: chat.session_id,
            warning: None,
        },
    };
    Ok(Done::Session {
        session_id: session.id,
        warning: session.warning,
    })
}

/// The next message to `plugin` begins a new conversation.
pub fn forget(plugin: &str) -> Result<(), PluginError> {
    keep(plugin, None).map(drop)
}
