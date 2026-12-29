// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Below the setting "templates" (its JSON) on the settings screen: the templates as a list, to add, change and remove,
//! with the placeholders they can hold. Saving writes the JSON of the setting, the same for every device.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gasho_plugin::PluginError;
use gasho_plugin::hub::host;
use gasho_plugin::tree::{EventValue, FieldValue, NodeRef, Submit, Tone, Tree, UiEvent};
use gasho_plugin::view::{Context, Screen, View};
use serde_json::Value;

use crate::hub::lists::why;
use crate::hub::templates::{self, MAX_BODY, MAX_NAME, MAX_TEMPLATES, Template, as_saved, to_setting};
use crate::hub::told::{self, Told};

/// The id of the view, in gasho-plugin.json.
pub const ID: &str = "templates";
const ADD: &str = "add";
/// Of the template of the button's key.
const REMOVE: &str = "remove";
/// A field changed: its key names it.
const WRITE: &str = "write";
const SAVE: &str = "save";
const REVERT: &str = "revert";

pub struct Templates(Rc<Shown>);

struct Shown {
    instance: String,
    /// The templates as they are written now, each with a number of its own, which its fields are named by.
    draft: RefCell<Vec<(u32, Template)>>,
    next: Cell<u32>,
    /// What was saved last, as JSON: what another device saves shows here, unless this one is being changed or saved.
    base: RefCell<String>,
    is_saving: Cell<bool>,
    error: RefCell<Option<String>>,
}

impl Shown {
    fn put(&self, templates: Vec<Template>) {
        let numbered = |t| {
            self.next.set(self.next.get() + 1);
            (self.next.get(), t)
        };
        let draft = templates.into_iter().map(numbered).collect();
        self.draft.replace(draft);
    }

    fn written(&self) -> Vec<Template> {
        self.draft.borrow().iter().map(|(_, t)| t.clone()).collect()
    }

    /// A field's text: "name-3" or "body-3".
    fn write(&self, field: &str, text: String) {
        let Some((what, n)) = field.split_once('-') else {
            return;
        };
        let mut draft = self.draft.borrow_mut();
        let Some((_, template)) = draft.iter_mut().find(|(i, _)| i.to_string() == n) else {
            return;
        };
        match what {
            "name" => template.name = text,
            _ => template.body = text,
        }
    }

    async fn save(&self) {
        let written = self.written();
        let next = as_saved(&written);
        let json = to_setting(&next);
        let is_same = json == *self.base.borrow() && templates::now().problem.is_none();
        if is_same || templates::problem(&written).is_some() {
            return;
        }
        self.is_saving.set(true);
        self.error.replace(None);
        gasho_plugin::invalidate(&self.instance);
        match host::set_setting(templates::SETTING, &Value::String(json.clone())).await {
            Ok(()) => {
                self.base.replace(json);
                // What was changed since the press stays, not saved yet, also when it is back to what was saved before.
                if self.written() == written {
                    for ((_, t), saved) in self.draft.borrow_mut().iter_mut().zip(next) {
                        *t = saved;
                    }
                }
            }
            Err(e) => {
                self.error.replace(Some(why(&e)));
            }
        }
        self.is_saving.set(false);
    }
}

impl Told for Shown {
    fn changed(&self, what: &str) {
        if what != "settings" {
            return;
        }
        let saved = templates::now().templates;
        let json = to_setting(&saved);
        if json != *self.base.borrow() {
            let unchanged = to_setting(&as_saved(&self.written())) == *self.base.borrow();
            if unchanged && !self.is_saving.get() {
                self.put(saved);
            }
            self.base.replace(json);
        }
        gasho_plugin::invalidate(&self.instance);
    }
}

impl View for Templates {
    fn new(instance: String, _context: Context) -> Self {
        let saved = templates::now().templates;
        let shown = Rc::new(Shown {
            instance,
            draft: RefCell::default(),
            next: Cell::new(0),
            base: RefCell::new(to_setting(&saved)),
            is_saving: Cell::new(false),
            error: RefCell::default(),
        });
        shown.put(saved);
        told::add(&shown);
        Self(shown)
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let shown = &self.0;
        let draft = shown.draft.borrow();
        let unread = templates::now().problem;
        let mut parts = Vec::new();
        if let Some(why) = &unread {
            let text = format!("{why}保存すると、下の欄のとおりに書き直します。");
            parts.push(t.text(text).small().tone(Tone::Warning));
        }
        parts.push(
            t.text("「worktree を作る」のメニューに、この順に並びます（いちばん上は「何も送らない」）。本文の {number}・{title}・{branch}・{url} は、Pull request の番号・題・head のブランチ・URL に置き換えて送ります。")
                .small(),
        );
        if draft.is_empty() {
            parts.push(t.text("テンプレートはありません。").small());
        }
        let cards = draft.iter().enumerate().map(|(i, (n, template))| {
            let i = i + 1;
            let name = t
                .field(format!("name-{n}"), format!("テンプレート {i} の名前"))
                .placeholder("名前")
                .value(template.name.as_str())
                .max_length(MAX_NAME as u32)
                .on_change(WRITE)
                .key(format!("name-{n}"));
            let body = t
                .field(format!("body-{n}"), format!("テンプレート {i} の本文"))
                .multiline()
                .placeholder("セッションに送る指示")
                .value(template.body.as_str())
                .max_length(MAX_BODY as u32)
                .on_change(WRITE)
                .key(format!("body-{n}"));
            let remove = t
                .button("消す", REMOVE)
                .icon("trash-2")
                .ghost()
                .tooltip(format!("テンプレート {i} を消す"))
                .key(format!("remove-{n}"));
            t.card([name, body, remove]).key(format!("template-{n}"))
        });
        let mut inside: Vec<NodeRef> = cards.collect();

        // A setting with what is not a template can be saved as the list shows it.
        let written = shown.written();
        let is_changed = unread.is_some() || to_setting(&as_saved(&written)) != *shown.base.borrow();
        if let Some(why) = templates::problem(&written).filter(|_| is_changed) {
            inside.push(t.text(why).small().tone(Tone::Warning));
        }
        let add = t
            .button("テンプレートを足す", ADD)
            .icon("plus")
            .when(draft.len() >= MAX_TEMPLATES, NodeRef::disabled);
        let revert = is_changed.then(|| t.button("元に戻す", REVERT).ghost());
        let saving = shown.is_saving.get();
        parts.push(
            t.form(inside, [Submit::new(if saving { "保存中…" } else { "保存" }, SAVE)])
                .trailing([Some(add), revert].into_iter().flatten())
                .when(saving, NodeRef::busy)
                .key("templates"),
        );
        if let Some(why) = &*shown.error.borrow() {
            parts.push(t.text(why).small().tone(Tone::Danger));
        }
        t.column(parts)
    }

    async fn handle(&self, event: UiEvent, _screen: Screen) -> Result<(), PluginError> {
        let shown = &self.0;
        let key = event.key.unwrap_or_default();
        match (event.action.as_str(), event.value) {
            (WRITE, EventValue::Text(text)) => shown.write(&key, text),
            (ADD, _) => {
                let mut draft = shown.draft.borrow_mut();
                if draft.len() < MAX_TEMPLATES {
                    shown.next.set(shown.next.get() + 1);
                    draft.push((shown.next.get(), Template::default()));
                }
            }
            (REMOVE, _) => {
                let n = key.trim_start_matches("remove-");
                shown.draft.borrow_mut().retain(|(i, _)| i.to_string() != n);
            }
            (REVERT, _) => shown.put(templates::now().templates),
            (SAVE, EventValue::Form(fields)) if !shown.is_saving.get() => {
                for (name, value) in fields {
                    if let FieldValue::Text(text) = value {
                        shown.write(&name, text);
                    }
                }
                shown.save().await;
            }
            _ => return Ok(()),
        }
        gasho_plugin::invalidate(&shown.instance);
        Ok(())
    }
}
