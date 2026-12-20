// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What shows in Gasho's popup by a word selected in one of Claude's answers ("answer-selection" `meaning`): a button,
//! and once it is pressed the meaning of the word in the text around it (explain.rs), as src/web/meaning.tsx of the web
//! part of plugin API 1.
//!
//! The view's handle starts the lookup and returns: gasho-daemon waits for a handle at most 60 s, as long as Claude
//! Code may take. While it goes on, render says so; once it is done, the view is drawn again (invalidate).

use std::cell::RefCell;
use std::rc::Rc;

use gasho_plugin::PluginError;
use gasho_plugin::tree::{Gap, NodeRef, Tone, Tree, UiEvent};
use gasho_plugin::view::{Screen, View, ViewContext};

use crate::explain::{CONTEXT_MAX, explain, is_word, js_head, js_tail};

enum State {
    /// The button is not pressed yet.
    Idle,
    /// Claude Code is asked.
    Asking,
    Answer(String),
    Failed(String),
}

/// The view of a selection: the word, and the reply's text around it up to the most the setting can ask for.
pub struct Meaning {
    instance: String,
    /// None when the selection is not a word (more than 40 characters, or more than one line).
    word: Option<String>,
    before: String,
    after: String,
    state: Rc<RefCell<State>>,
}

impl View for Meaning {
    fn new(instance: String, context: ViewContext) -> Self {
        let selected = context.selected_text.unwrap_or_default();
        let word = selected.trim();
        // The text around the selection: from the app (text-before and text-after), or the reply around the word's
        // first place in it.
        let (before, after) = match (context.text_before, context.text_after, context.reply_text) {
            (Some(before), Some(after), _) => (before, after),
            (_, _, Some(reply)) => match reply.find(word).filter(|_| !word.is_empty()) {
                Some(at) => (reply[..at].to_owned(), reply[at + word.len()..].to_owned()),
                None => (String::new(), String::new()),
            },
            _ => (String::new(), String::new()),
        };
        Self {
            instance,
            word: is_word(word).then(|| word.to_owned()),
            before: js_tail(&before, CONTEXT_MAX),
            after: js_head(&after, CONTEXT_MAX),
            state: Rc::new(RefCell::new(State::Idle)),
        }
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let Some(word) = &self.word else {
            return t
                .text("40 字までの、改行の無い語を選ぶと、意味を調べられます。")
                .muted();
        };
        let retry = || t.button("もう一度調べる", "retry").icon("refresh-cw").ghost();
        match &*self.state.borrow() {
            State::Idle => t.button("意味を調べる", "ask").icon("book-open").ghost(),
            State::Asking => t.progress("意味を調べています…"),
            State::Answer(meaning) => {
                let word = t.text(word).small();
                let meaning = t.text(meaning).selectable();
                let retry = retry();
                let copy = t.button("コピー", "copy").icon("copy").ghost();
                let buttons = t.row([retry, copy]);
                t.column([word, meaning, buttons]).gap(Gap::Small)
            }
            State::Failed(why) => {
                let why = t.text(why).tone(Tone::Danger);
                t.column([why, retry()]).gap(Gap::Small)
            }
        }
    }

    async fn handle(&self, event: UiEvent, screen: Screen) -> Result<(), PluginError> {
        match event.action.as_str() {
            "ask" | "retry" => self.look_up(),
            "copy" => {
                if let State::Answer(meaning) = &*self.state.borrow() {
                    screen.copy_text(meaning);
                    screen.toast("意味をコピーしました");
                }
            }
            _ => {}
        }
        Ok(())
    }
}

impl Meaning {
    /// Starts asking Claude Code, unless it is asked already: retry asks again, and keeps nothing of the last answer.
    fn look_up(&self) {
        let Some(word) = self.word.clone() else { return };
        if matches!(*self.state.borrow(), State::Asking) {
            return;
        }
        *self.state.borrow_mut() = State::Asking;
        gasho_plugin::invalidate(&self.instance);
        let (state, instance, before, after) = (
            self.state.clone(),
            self.instance.clone(),
            self.before.clone(),
            self.after.clone(),
        );
        gasho_plugin::spawn(async move {
            let shown = match explain(&word, &before, &after).await {
                Ok(meaning) => State::Answer(meaning),
                Err(PluginError::User(why)) => State::Failed(why),
                Err(PluginError::Internal(_)) => State::Failed("意味を調べられませんでした。".into()),
            };
            *state.borrow_mut() = shown;
            gasho_plugin::invalidate(&instance);
        });
    }
}
