// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What shows in Gasho's popup by a word selected in one of Claude's answers ("answer-selection" `meaning`): a button,
//! and once it is pressed the meaning of the word in the text around it, as src/web/meaning.tsx of the web part of
//! plugin API 1. Both parts draw it with this code: the daemon part (feature daemon), where an app draws its tree, asks
//! Claude Code itself (explain.rs); the app part (feature app), which Gasho.GPUI runs, asks the daemon part of the
//! working server of the reply's session (its method meaning, by daemons.call).
//!
//! The view's handle starts the lookup and returns: gasho-daemon waits for a handle at most 60 s, as long as Claude
//! Code may take, and in the app the popup shows that it looks the meaning up at once, with no round trip. While it
//! goes on, render says so; once it is done, the view is drawn again (invalidate).

use std::cell::RefCell;
use std::rc::Rc;

use gasho_plugin::PluginError;
use gasho_plugin::tree::{Align, Gap, NodeRef, Tone, Tree, UiEvent};
use gasho_plugin::view::{Context, Screen, View};

use crate::text::{CONTEXT_MAX, is_word, js_head, js_tail};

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
    /// The working server of the reply's session, whose daemon part the app part asks.
    #[cfg(feature = "app")]
    machine: Option<String>,
    state: Rc<RefCell<State>>,
}

impl View for Meaning {
    fn new(instance: String, context: Context) -> Self {
        let context = context.get();
        let selected = context.selected_text.clone().unwrap_or_default();
        let word = selected.trim();
        // The text around the selection: from the app (text-before and text-after), or the reply around the word's
        // first place in it.
        let (before, after) = match (&context.text_before, &context.text_after, &context.reply_text) {
            (Some(before), Some(after), _) => (before.clone(), after.clone()),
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
            #[cfg(feature = "app")]
            machine: context.session.as_ref().map(|s| s.machine.clone()),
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
                let buttons = t.row([retry, copy]).align(Align::Start);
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
        #[cfg(feature = "app")]
        let machine = self.machine.clone();
        gasho_plugin::spawn(async move {
            #[cfg(feature = "daemon")]
            let meaning = crate::explain::explain(&word, &before, &after).await;
            #[cfg(feature = "app")]
            let meaning = ask_daemon(machine, &word, &before, &after).await;
            let shown = match meaning {
                Ok(meaning) => State::Answer(meaning),
                Err(PluginError::User(why)) => State::Failed(why),
                Err(PluginError::Internal(_)) => State::Failed("意味を調べられませんでした。".into()),
            };
            *state.borrow_mut() = shown;
            gasho_plugin::invalidate(&instance);
        });
    }
}

/// The meaning, from the method meaning of the daemon part on the working server `machine` (the app part).
#[cfg(feature = "app")]
async fn ask_daemon(machine: Option<String>, word: &str, before: &str, after: &str) -> Result<String, PluginError> {
    let Some(machine) = machine else {
        return Err(PluginError::user(
            "どのマシンの回答かが分からないため、意味を調べられませんでした。",
        ));
    };
    let params = serde_json::json!({ "word": word, "before": before, "after": after }).to_string();
    let result = gasho_plugin::daemons::call(&machine, "meaning", &params).await?;
    let result: serde_json::Value = serde_json::from_str(&result).unwrap_or_default();
    match result.get("meaning").and_then(serde_json::Value::as_str) {
        Some(meaning) => Ok(meaning.to_owned()),
        None => Err(PluginError::internal(format!("meaning on {machine} gave no meaning"))),
    }
}
