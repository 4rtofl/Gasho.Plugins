// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The events that came, as they came: JSON in the shape of Gasho's protocol (`tree::event_to_json`).

use std::collections::VecDeque;

use gasho_plugin::text::{js_head, js_len};
use gasho_plugin::tree::{NodeRef, Tree, UiEvent, event_to_json};

/// How many are kept, and how much of each is shown.
const KEPT: usize = 10;
const SHOWN: usize = 10_000;

#[derive(Default)]
pub struct Events {
    /// How many came, those no longer kept too.
    pub count: u32,
    /// The newest first.
    newest: VecDeque<String>,
}

impl Events {
    pub fn add(&mut self, event: &UiEvent) {
        let json = event_to_json(event);
        let mut text = serde_json::to_string_pretty(&json).unwrap_or_else(|_| json.to_string());
        if js_len(&text) > SHOWN {
            text = js_head(&text, SHOWN) + "…";
        }
        self.count += 1;
        self.newest.push_front(text);
        self.newest.truncate(KEPT);
    }

    pub fn draw<'t>(&self, t: &'t Tree, title: &str, none: &str) -> NodeRef<'t> {
        let code = |text: &String| t.code(text.as_str()).language("json").max_lines(20);
        let Some(latest) = self.newest.front() else {
            return t.section(title, [t.text(none).muted()]).key(title);
        };
        let mut shown = vec![code(latest)];
        if self.newest.len() > 1 {
            let before = self.newest.iter().skip(1).map(code);
            shown.push(t.disclosure("その前の操作", before).key("before"));
        }
        t.section(title, shown)
            .trailing([t.badge(self.count.to_string())])
            .key(title)
    }
}
