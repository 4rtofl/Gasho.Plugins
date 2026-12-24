// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The list of chats of this working server (chats.json in the plugin's data-dir) and their folders
//! (<data-dir>/chats/<id>/). Each change reads the file, changes it and writes it again, whole. The file is as the
//! daemon.js of 1.2 wrote it, which may still run beside this part for a while: nothing of it is kept in memory.

use std::fs;
use std::io::ErrorKind;

use gasho_plugin::daemon::host;
use gasho_plugin::{PluginError, files, js, random_uuid, text};
use serde::{Serialize, Serializer};
use serde_json::{Value, json};

/// The agents a chat can be started with (Antigravity: on a gasho-daemon that starts it as a chat, 4rtofl/Gasho.Epic#649).
const AGENTS: [&str; 3] = ["claude", "codex", "antigravity"];
const MODELS: [&str; 5] = ["default", "opus", "fable", "sonnet", "haiku"];
const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
/// The longest title kept, in characters.
const MAX_TITLE: usize = 200;
/// How long (ms) a removal that began (`start_remove`) holds: a screen closed in the middle of it ends it neither way.
/// Longer than the Gasho server waits for the session to end (30 s), which comes between startRemove and remove.
const REMOVING_MS: f64 = 60_000.0;
pub const BEING_REMOVED: &str = "このチャットは、削除の途中です。";

pub type Answer = Result<Value, PluginError>;

/// A chat, as chats.json has it.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Chat {
    /// A UUID: also the name of its folder.
    pub id: String,
    /// The name the person gave it. None until then: the screen shows the session's title meanwhile.
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    pub agent: &'static str,
    /// What it was started with; none: the Gasho server's default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<&'static str>,
    /// When it was made (ms since the epoch).
    #[serde(serialize_with = "js_number")]
    created_at: f64,
    /// The session that runs its conversation. None until it has been started (or when starting it failed).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// When a screen began to remove it (ms since the epoch).
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "js_number_if")]
    removing_at: Option<f64>,
}

/// chats.json.
#[derive(Serialize)]
struct Kept<'a> {
    chats: &'a [Chat],
}

/// A number as JavaScript writes it: 5, not 5.0.
fn js_number<S: Serializer>(n: &f64, s: S) -> Result<S::Ok, S::Error> {
    // Up to 2^53, the whole numbers that a f64 holds exactly.
    if n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_992.0 {
        s.serialize_i64(*n as i64)
    } else {
        s.serialize_f64(*n)
    }
}

fn js_number_if<S: Serializer>(n: &Option<f64>, s: S) -> Result<S::Ok, S::Error> {
    js_number(&n.unwrap_or_default(), s)
}

fn io(e: std::io::Error) -> PluginError {
    PluginError::internal(e.to_string())
}

fn file() -> String {
    format!("{}/chats.json", host::data_dir())
}

/// The folder of a chat (whose id was checked).
fn dir_of(id: &str) -> String {
    format!("{}/chats/{id}", host::data_dir())
}

fn one_of(v: &Value, known: &[&'static str]) -> Option<&'static str> {
    known.iter().copied().find(|k| v == k)
}

fn is_id(id: &str) -> bool {
    let hex = |c: char| c.is_ascii_digit() || ('a'..='f').contains(&c);
    let mut parts = id.split('-');
    let right = [8, 4, 4, 4, 12]
        .iter()
        .all(|n| parts.next().is_some_and(|p| p.len() == *n && p.chars().all(hex)));
    right && parts.next().is_none()
}

/// A session id as gasho-daemon gives them (a UUID, a Codex thread id): a word, without "/" or "..".
fn session_id(v: &Value) -> Option<&str> {
    let word = |s: &str| s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    v.as_str().filter(|s| (1..=128).contains(&s.len()) && word(s))
}

/// A title as kept: trimmed, on one line, at most [`MAX_TITLE`] characters; none when nothing is left.
fn clean_title(v: &Value) -> Option<String> {
    let words: Vec<&str> = v.as_str()?.split(js::is_space).filter(|w| !w.is_empty()).collect();
    let title: String = words.join(" ").chars().take(MAX_TITLE).collect();
    (!title.is_empty()).then_some(title)
}

impl Chat {
    /// A chat read from the file, or none for one that is not right (it is dropped, not shown broken).
    fn read(v: &Value) -> Option<Self> {
        Some(Self {
            id: v["id"].as_str().filter(|id| is_id(id))?.to_owned(),
            title: clean_title(&v["title"]),
            agent: one_of(&v["agent"], &AGENTS)?,
            model: one_of(&v["model"], &MODELS),
            effort: one_of(&v["effort"], &EFFORTS),
            created_at: v["createdAt"].as_f64()?,
            session_id: session_id(&v["sessionId"]).map(str::to_owned),
            removing_at: v["removingAt"].as_f64(),
        })
    }

    pub fn is_removing(&self, now: u64) -> bool {
        let now = now as f64;
        self.removing_at.is_some_and(|at| at <= now && now - at < REMOVING_MS)
    }

    /// Its folder.
    pub fn dir(&self) -> String {
        dir_of(&self.id)
    }

    /// The chat as the methods answer it: with its folder, and whether a screen is removing it.
    pub fn answer(&self, now: u64) -> Value {
        let mut answer = json!(Self {
            removing_at: None,
            ..self.clone()
        });
        answer["cwd"] = self.dir().into();
        if self.is_removing(now) {
            answer["removing"] = true.into();
        }
        answer
    }
}

fn read() -> Result<Vec<Chat>, PluginError> {
    let bytes = match fs::read(file()) {
        Ok(b) => b,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(io(e)),
    };
    // Left where it is, not set aside (files::read_json): the person is told to mend it.
    let kept: Value = text::from_json(&String::from_utf8_lossy(&bytes)).map_err(|_| {
        PluginError::user(format!(
            "チャットの一覧（{}）が JSON として読めません。直すか消してください。",
            file()
        ))
    })?;
    let chats = kept["chats"].as_array().map(Vec::as_slice).unwrap_or_default();
    Ok(chats.iter().filter_map(Chat::read).collect())
}

/// Changes the list: `f` gets the chats and gives what to answer; the list it changed is written.
fn change(f: impl FnOnce(&mut Vec<Chat>) -> Answer) -> Answer {
    let mut chats = read()?;
    let answer = f(&mut chats)?;
    files::write_json(file(), &Kept { chats: &chats }).map_err(io)?;
    Ok(answer)
}

/// Where the chat `id` is in the list.
fn find(chats: &[Chat], id: &Value) -> Result<usize, PluginError> {
    let id = id.as_str().filter(|id| is_id(id));
    let id = id.ok_or_else(|| PluginError::user("チャットの ID が正しくありません。"))?;
    let at = chats.iter().position(|c| c.id == id);
    at.ok_or_else(|| PluginError::user("このチャットは見つかりません。削除されたかもしれません。"))
}

/// Changes one chat, and answers it.
fn change_one(id: &Value, now: u64, f: impl FnOnce(&mut Chat) -> Result<(), PluginError>) -> Answer {
    change(|chats| {
        let at = find(chats, id)?;
        f(&mut chats[at])?;
        Ok(chats[at].answer(now))
    })
}

pub fn not_removing(c: &Chat, now: u64) -> Result<(), PluginError> {
    if c.is_removing(now) {
        return Err(PluginError::user(BEING_REMOVED));
    }
    Ok(())
}

/// The chats, the newest first.
pub fn list(now: u64) -> Answer {
    let mut chats = read()?;
    chats.sort_by(|a, b| b.created_at.total_cmp(&a.created_at));
    let chats: Vec<Value> = chats.iter().map(|c| c.answer(now)).collect();
    Ok(json!({ "chats": chats }))
}

/// A chat, as it is kept now.
pub fn chat(id: &Value) -> Result<Chat, PluginError> {
    let mut chats = read()?;
    let at = find(&chats, id)?;
    Ok(chats.swap_remove(at))
}

/// A chat, with its folder.
pub fn open(id: &Value, now: u64) -> Answer {
    Ok(chat(id)?.answer(now))
}

/// A new chat ({ agent, model?, effort?, title? }), with its empty folder made, where its session is then started.
pub fn create(params: &Value, now: u64) -> Answer {
    let refuse = |message: &str| PluginError::user(message);
    if !params.is_object() {
        return Err(refuse("チャットの作り方が正しくありません。"));
    }
    // What is there and is none of those known is refused, null too.
    let known = |key: &str, known: &[&'static str], message: &str| match params.get(key) {
        None => Ok(None),
        Some(v) => one_of(v, known).map(Some).ok_or_else(|| refuse(message)),
    };
    let agent = one_of(&params["agent"], &AGENTS)
        .ok_or_else(|| refuse("エージェントは Claude Code・Codex・Antigravity から選んでください。"))?;
    let model = known("model", &MODELS, "モデルの指定が正しくありません。")?;
    let effort = known("effort", &EFFORTS, "effort の指定が正しくありません。")?;
    change(|chats| {
        let id = random_uuid();
        // Empty: the session's agent has nothing to read there, and may not write there either.
        fs::create_dir_all(dir_of(&id)).map_err(io)?;
        let chat = Chat {
            id,
            title: clean_title(&params["title"]),
            agent,
            model,
            effort,
            created_at: now as f64,
            session_id: None,
            removing_at: None,
        };
        let answer = chat.answer(now);
        chats.push(chat);
        Ok(answer)
    })
}

/// Keeps the session that runs a chat: the one started for it, or the id it goes on under. Not while it is removed.
pub fn attach(id: &Value, session: &Value, now: u64) -> Answer {
    let session = session_id(session).ok_or_else(|| PluginError::user("セッションの ID が正しくありません。"))?;
    change_one(id, now, |c| {
        not_removing(c, now)?;
        c.session_id = Some(session.to_owned());
        Ok(())
    })
}

/// Names a chat; an empty title takes the name away.
pub fn rename(id: &Value, title: &Value, now: u64) -> Answer {
    if !title.is_string() {
        return Err(PluginError::user("題名が正しくありません。"));
    }
    change_one(id, now, |c| {
        c.title = clean_title(title);
        Ok(())
    })
}

/// Keeps that a screen began to remove a chat, before it ends the chat's session: the other screens, which see the
/// session gone, then do not open its conversation again. It holds until remove, cancelRemove or [`REMOVING_MS`].
pub fn start_remove(id: &Value, now: u64) -> Answer {
    change_one(id, now, |c| {
        not_removing(c, now)?;
        c.removing_at = Some(now as f64);
        Ok(())
    })
}

/// Gives up a removal that began: the chat stays, and can be used as before.
pub fn cancel_remove(id: &Value, now: u64) -> Answer {
    change_one(id, now, |c| {
        c.removing_at = None;
        Ok(())
    })
}

/// Takes a chat off the list and removes its folder. Its session is to be ended first.
pub fn remove(id: &Value) -> Answer {
    change(|chats| {
        let c = chats.remove(find(chats, id)?);
        match fs::remove_dir_all(dir_of(&c.id)) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(io(e)),
            _ => {}
        }
        Ok(json!({ "id": c.id }))
    })
}
