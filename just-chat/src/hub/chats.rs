// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The chats of all working servers: read once for all pages, each with the session that runs it, and listed by day.

use std::cmp::Reverse;
use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::daemons::{self, CallOptions, WorkingServer};
use gasho_plugin::reads::Reads;
use gasho_plugin::text::from_json;
use gasho_plugin::tree::{NodeRef, Target, Tone, Tree};
use gasho_plugin::view::Session;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::PAGE;
use super::agents::mark;

/// How often a list is read again while it is seen: the daemon part tells of no changes.
const EVERY: Duration = Duration::from_secs(10);
/// The same while a chat of it is being removed: whether it is gone, or stays after all.
const REMOVAL_CHECK: Duration = Duration::from_secs(2);

/// A chat, as the daemon part answers it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Chat {
    pub id: String,
    /// The name the person gave it.
    #[serde(default)]
    pub title: Option<String>,
    pub agent: String,
    /// JSON has it as a number that may not be whole.
    created_at: f64,
    /// None until its session was started.
    #[serde(default)]
    pub session_id: Option<String>,
    /// A screen is removing it.
    #[serde(default)]
    pub removing: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct List {
    pub chats: Vec<Chat>,
}

gasho_plugin::part_static! {
    /// By working server.
    pub static LISTS: Reads<String, List> = Reads::new(read).every(|_, list| {
        let is_removing = list.is_some_and(|l| l.chats.iter().any(|c| c.removing));
        Some(if is_removing { REMOVAL_CHECK } else { EVERY })
    });
}

async fn read(machine: String, _fresh: bool) -> Result<List, PluginError> {
    call(&machine, "list", &Value::Null, None).await
}

/// Calls a method of the daemon part. `summary`: what a method that writes is recorded as in the operations log.
pub async fn call<T: DeserializeOwned>(
    machine: &str,
    method: &str,
    params: &Value,
    summary: Option<&str>,
) -> Result<T, PluginError> {
    let options = CallOptions {
        summary: summary.map(str::to_owned),
        timeout: None,
    };
    let answer = daemons::call_with(machine, method, &params.to_string(), options).await?;
    from_json(&answer).map_err(|e| PluginError::internal(format!("{method} on {machine}: {e}")))
}

/// A chat of a working server.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ChatRef {
    pub machine: String,
    pub id: String,
}

impl ChatRef {
    pub fn target(&self) -> Target {
        Target::page(PAGE)
            .param("machine", &*self.machine)
            .param("chat", &*self.id)
    }

    pub fn params(&self) -> [(&str, &str); 2] {
        [("machine", &self.machine), ("chat", &self.id)]
    }

    /// Calls a method of the daemon part that changes this chat.
    pub async fn change<T: DeserializeOwned>(
        &self,
        method: &str,
        mut params: Value,
        summary: &str,
    ) -> Result<T, PluginError> {
        params["id"] = (&*self.id).into();
        call(&self.machine, method, &params, Some(summary)).await
    }

    /// Names it; an empty name takes its name away.
    pub async fn rename(&self, title: &str) -> Result<(), PluginError> {
        let named = self
            .change("rename", json!({ "title": title }), "チャットの名前を変える")
            .await?;
        put(&self.machine, named);
        Ok(())
    }
}

/// Shows a chat as it is now, before its list is read again.
pub fn put(machine: &str, chat: Chat) {
    let edit = |list: &mut List| match list.chats.iter_mut().find(|c| c.id == chat.id) {
        Some(kept) => *kept = chat,
        None => list.chats.push(chat),
    };
    LISTS.with(|l| l.edit(&machine.to_owned(), edit));
}

/// Takes a chat off the list, before it is read again.
pub fn take_away(at: &ChatRef) {
    LISTS.with(|l| l.edit(&at.machine, |list| list.chats.retain(|c| c.id != at.id)));
}

const UNTITLED: &str = "新しいチャット";

/// Its name: the one given, else the title its agent gave the conversation, else "新しいチャット".
fn title_of(chat: &Chat, session: Option<&Session>) -> String {
    let given = |name: &Option<String>| {
        let name = name.as_deref().map(str::trim).filter(|n| !n.is_empty());
        name.map(str::to_owned)
    };
    // gasho-daemon names a session after its first message ("<folder>-gasho" until then: the chat's id).
    let named = |s: &Session| given(&s.name).filter(|n| !n.ends_with("-gasho"));
    given(&chat.title)
        .or_else(|| given(&session?.title))
        .or_else(|| named(session?))
        .unwrap_or_else(|| UNTITLED.into())
}

pub struct Item {
    pub at: ChatRef,
    pub chat: Chat,
    /// The one that runs it now: that it was started with, or that went on from it under another id. None when Gasho
    /// does not list it.
    pub session: Option<Session>,
    pub title: String,
    /// When it was last used, else made.
    last_used: i64,
}

impl Item {
    pub fn new(machine: &str, chat: Chat, sessions: &[Session]) -> Self {
        let session = chat.session_id.as_ref().and_then(|id| {
            let mut there = sessions.iter().filter(|s| s.machine == machine);
            let went_on = |s: &&Session| s.previous_ids.contains(id);
            there.clone().find(|s| s.id == *id).or_else(|| there.find(went_on))
        });
        let used = session.map(|s| s.last_activity_at.max(s.started_at).unwrap_or_default() as i64);
        Self {
            at: ChatRef {
                machine: machine.into(),
                id: chat.id.clone(),
            },
            title: title_of(&chat, session),
            last_used: used.unwrap_or_default().max(chat.created_at as i64),
            session: session.cloned(),
            chat,
        }
    }
}

/// Those of all working servers, the one used last first.
pub fn sorted(mut items: Vec<Item>) -> Vec<Item> {
    items.sort_by_key(|i| Reverse(i.last_used));
    items
}

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// The day by the person's clock, which is `utc_offset` minutes ahead of UTC.
fn day_of(at: i64, utc_offset: i32) -> i64 {
    (at + i64::from(utc_offset) * 60_000).div_euclid(DAY_MS)
}

/// How long it is until the next day begins.
pub fn until_tomorrow(now: i64, utc_offset: i32) -> Duration {
    let into = (now + i64::from(utc_offset) * 60_000).rem_euclid(DAY_MS);
    Duration::from_millis((DAY_MS - into) as u64)
}

const DAYS: [&str; 3] = ["今日", "昨日", "それより前"];

/// Which of `DAYS` it was.
fn when(at: i64, now: i64, utc_offset: i32) -> usize {
    (day_of(now, utc_offset) - day_of(at, utc_offset)).clamp(0, 2) as usize
}

/// What the list shows besides the chats.
pub struct Around<'a> {
    pub servers: &'a [WorkingServer],
    /// Why the chats of a working server could not be read.
    pub errors: Vec<(String, String)>,
    pub all_read: bool,
    pub open: Option<&'a ChatRef>,
    pub now: i64,
    pub utc_offset: i32,
}

/// The side of the page: the button for a new chat, and the chats.
pub fn side<'t>(t: &'t Tree, items: &[Item], around: &Around<'_>) -> NodeRef<'t> {
    let mut shown: Vec<NodeRef<'t>> = Vec::new();
    for (machine, error) in &around.errors {
        let server = around.servers.iter().find(|s| s.machine.id == *machine);
        let name = server.map_or(machine, |s| &s.machine.name);
        let text = t.text(format!("{name}：{error}")).small().tone(Tone::Danger);
        shown.push(text.key(format!("error-{machine}")));
    }
    if items.is_empty() {
        let text = if around.all_read {
            "チャットはまだありません。"
        } else {
            "読み込み中…"
        };
        shown.push(t.text(text).small().muted().key("none"));
    }
    for (n, day) in DAYS.iter().enumerate() {
        let of_day = items
            .iter()
            .filter(|i| when(i.last_used, around.now, around.utc_offset) == n);
        let rows: Vec<_> = of_day.map(|i| row(t, i, around.open)).collect();
        if !rows.is_empty() {
            shown.push(t.section(*day, [t.rows(rows)]).key(*day));
        }
    }
    let new = t
        .button("新しいチャット", Target::page(PAGE).param("new", "1"))
        .icon("square-pen")
        .key("new");
    t.column([new, t.scroll(t.column(shown), None).key("chats")])
}

fn row<'t>(t: &'t Tree, item: &Item, open: Option<&ChatRef>) -> NodeRef<'t> {
    t.item(&*item.title)
        .icon(mark(&item.chat.agent))
        .press(item.at.target())
        .key(format!("{}/{}", item.at.machine, item.at.id))
        .when(open == Some(&item.at), NodeRef::selected)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: i64 = 60 * 60 * 1000;

    #[test]
    fn a_day_is_the_persons_own() {
        // 2026-12-24 00:30 in Japan.
        let now = 1_798_039_800_000;
        let ago = |hours: i64| when(now - hours * HOUR, now, 540);
        assert_eq!([ago(0), ago(1), ago(24), ago(25)], [0, 1, 1, 2]);
        // It is still the 23rd in London.
        assert_eq!(when(now - HOUR, now, 0), 0);
        // One of a clock ahead of this one.
        assert_eq!(ago(-30), 0);
        assert_eq!(until_tomorrow(now, 540), Duration::from_secs(23 * 3600 + 1800));
    }

    #[test]
    fn a_chat_has_the_name_given_else_the_title_of_its_conversation() {
        let named = |title: Option<&str>| Chat {
            id: "c1".into(),
            title: title.map(str::to_owned),
            agent: "claude".into(),
            created_at: 0.0,
            session_id: None,
            removing: false,
        };
        let session = |title: Option<&str>, name: &str| Session {
            title: title.map(str::to_owned),
            name: Some(name.into()),
            ..Session::default()
        };
        let trip = session(Some(" 旅行の計画 "), "旅行");
        assert_eq!(title_of(&named(Some("名前")), Some(&trip)), "名前");
        assert_eq!(title_of(&named(None), Some(&trip)), "旅行の計画");
        assert_eq!(title_of(&named(None), Some(&session(None, "旅行"))), "旅行");
        assert_eq!(title_of(&named(None), Some(&session(None, "c1-gasho"))), UNTITLED);
        assert_eq!(title_of(&named(None), None), UNTITLED);
    }
}
