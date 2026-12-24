// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The agents of chats: their names, and where a chat of each can be started.

use gasho_plugin::daemons::WorkingServer;
use gasho_plugin::tree::Icon;

pub struct ChatAgent {
    /// Also the name of its mark among the icons.
    pub id: &'static str,
    pub name: &'static str,
    /// What the button that starts a chat of it calls it: by its models' name.
    pub start_name: &'static str,
    /// What a new chat starts with, rather than the default of the Gasho server.
    pub model: Option<&'static str>,
}

const fn agent(id: &'static str, name: &'static str, start_name: &'static str) -> ChatAgent {
    ChatAgent {
        id,
        name,
        start_name,
        model: None,
    }
}

pub const AGENTS: [ChatAgent; 3] = [
    ChatAgent {
        model: Some("opus"),
        ..agent("claude", "Claude Code", "Claude")
    },
    agent("codex", "Codex", "GPT"),
    agent("antigravity", "Antigravity", "Gemini"),
];

pub fn find(id: &str) -> Option<&'static ChatAgent> {
    AGENTS.iter().find(|a| a.id == id)
}

/// The name of the agent `id`; one this version does not know has its id.
pub fn name_of(id: &str) -> &str {
    find(id).map_or(id, |a| a.name)
}

pub fn mark(id: &str) -> Icon {
    let known = find(id).map_or("message-circle", |a| a.id);
    Icon::new(known).label(name_of(id))
}

/// Why the working server cannot start a chat of the agent; none when it can. The screen puts the name of its button
/// before it, so that it does not name the agent again. One that does not tell its agents runs only Claude Code.
pub fn problem(server: &WorkingServer, id: &str) -> Option<&'static str> {
    if server.agents.is_empty() {
        let why = "この working server の gasho-daemon は、このエージェントを起動できません。";
        return (id != "claude").then_some(why);
    }
    let Some(agent) = server.agents.iter().find(|a| a.id == id) else {
        return Some("この working server に入っていません。");
    };
    if agent.status == "loginRequired" {
        return Some("ログインが要ります。");
    }
    if !agent.can_launch {
        return Some("この working server では起動できません。");
    }
    // The others are started as chats by every gasho-daemon that starts chats.
    if id == "antigravity" && !agent.operations.iter().any(|o| o == "chat") {
        return Some("この working server の gasho-daemon は、このエージェントのチャットに対応していません。");
    }
    None
}
