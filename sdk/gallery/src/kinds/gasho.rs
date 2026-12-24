// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Gasho's own: the conversation, the terminal and the chat box of a session. Those of the lists are in Gasho's own places
//! (contributions.rs), and what came from there shows here.

use gasho_plugin::tree::{Align, NodeRef, PickerOption, Tab, Tree};

use crate::contributions;
use crate::known::title_of;
use crate::view::{Scene, session_key};

pub fn draw<'t>(t: &'t Tree, s: &Scene) -> NodeRef<'t> {
    let from_lists = contributions::events(
        t,
        "Gasho の一覧で届いた操作",
        "サイドバーのセッションや worktree を別の見出しへ動かすか、セッションのヘッダーの「押すと届く」を押すと、ここに出ます。",
    );
    let Some(session) = s.session() else {
        let empty = t
            .empty("セッションがありません")
            .body("セッションを始めると、会話とターミナルが出ます。");
        return t.column([empty.icon("terminal"), from_lists]);
    };
    let (machine, id) = (&session.machine, &session.id);
    let mut shown = Vec::new();
    // A view that is of a session shows that one.
    if s.context.session.is_none() {
        let options = s.known.sessions.iter().map(|other| {
            let option = PickerOption::new(session_key(other), title_of(other)).hint(&other.cwd);
            if other == session { option.checked() } else { option }
        });
        let picker = t.picker(title_of(session), "session", options).icon("messages-square");
        shown.push(picker.key("session"));
    }
    // Those of another session are other nodes.
    let of = |name: &str| format!("{name} {}", session_key(session));
    shown.push(
        t.tabs(
            "transcript",
            [
                Tab::new("transcript", "会話")
                    .icon("message-circle")
                    .child(t.transcript(machine, id).key(of("transcript"))),
                Tab::new("terminal", "ターミナル")
                    .icon("terminal")
                    .child(t.terminal(machine, id).on_exit("terminal-ended").key(of("terminal"))),
            ],
        )
        .key("gasho"),
    );
    shown.push(
        t.message_input(machine, id)
            .placeholder("このセッションに送る（本当に届きます）")
            .pickers()
            .on_sent("message-sent")
            .key(of("input")),
    );
    shown.push(from_lists);
    t.column(shown).align(Align::Stretch)
}
