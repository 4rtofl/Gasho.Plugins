// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The panel 「覗く」 of a session (README.md「出すとき」): a question (optional) and 「覗く」, and the answers of the peeks
//! as cards, the newest first, each with the time it was peeked at. When it opens, it reads the answers kept for the
//! session (history.rs), below the peeks made meanwhile. Closing it stops its peeks that have not answered. It goes on
//! when /clear or /resume gives the session a new id, and starts again for another session.

use std::cell::RefCell;
use std::rc::Rc;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::host;
use gasho_plugin::js::trim;
use gasho_plugin::tasks::Stop;
use gasho_plugin::tree::{ButtonStyle, EventValue, FieldValue, NodeRef, Submit, SubmitOn, Tone, Tree, UiEvent};
use gasho_plugin::view::{Context, Screen, Session, View, ViewContext};

use crate::PEEKS;
use crate::clock::peeked_at;
use crate::history::history;
use crate::peek::{MAX_QUESTION, Waits, can_peek};

/// What gasho-daemon says in place of an error that is not for the person.
const FAILED: &str = "処理に失敗しました。詳しくは、working server の gasho-daemon のログを見てください。";

/// How a peek stands.
enum Said {
    /// It waits for its turn.
    Queued,
    Peeking,
    Answer {
        answer: String,
        at: i64,
    },
    Failed(String),
}

struct Card {
    /// Unlike those of the other cards.
    key: String,
    question: String,
    said: Said,
    /// Its peek, until it is over.
    peek: Option<Rc<Waits>>,
}

impl Card {
    fn is_waiting(&self) -> bool {
        matches!(self.said, Said::Queued | Said::Peeking)
    }

    /// Its peek is waited for no longer.
    fn leave(&self) {
        self.peek.iter().for_each(|p| p.leave());
    }
}

#[derive(Default)]
struct State {
    /// The newest first.
    cards: Vec<Card>,
    made: u64,
    /// Why the answers kept for the session could not be read.
    unread: Option<String>,
    /// There is something in the field.
    written: bool,
    /// The panel is closed, or shows another session.
    over: Stop,
}

impl State {
    fn is_asking(&self, question: &str) -> bool {
        self.cards.iter().any(|c| c.is_waiting() && c.question == question)
    }

    /// Its key.
    fn add(&mut self, question: String, said: Said, peek: Option<Rc<Waits>>) -> String {
        self.made += 1;
        let key = format!("peek-{}", self.made);
        let card = Card {
            key: key.clone(),
            question,
            said,
            peek,
        };
        self.cards.insert(0, card);
        key
    }

    /// Nobody waits for its peeks any more.
    fn end(&self) {
        self.over.stop();
        self.cards.iter().for_each(Card::leave);
    }
}

pub struct Panel {
    instance: String,
    context: Context,
    state: Rc<RefCell<State>>,
}

impl View for Panel {
    fn new(instance: String, context: Context) -> Self {
        let panel = Self {
            instance,
            context,
            state: Rc::default(),
        };
        panel.read();
        panel
    }

    fn update(&self, before: &ViewContext) {
        let now = self.context.get();
        let same = match (&before.session, &now.session) {
            (Some(a), Some(b)) => ids(a).any(|id| ids(b).any(|other| id == other)),
            // A session that is gone may be back.
            _ => true,
        };
        if !same {
            self.state.replace(State::default()).end();
            self.read();
        }
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let (state, context) = (self.state.borrow(), self.context.get());
        let head = t.header("覗く");
        if let Some(s) = &context.session {
            let name = s.name.as_ref().unwrap_or(&s.cwd);
            head.subtitle(format!("{} · {name}", host::machine().name));
        }
        let field = t
            .field("question", "")
            .multiline()
            .placeholder("質問（任意。空なら、いまの様子だけを聞く。⌘ + Enter で覗く）")
            .max_length(MAX_QUESTION as u32)
            .on_edit("edited")
            .key("question");
        // The same question shares the copy that is asked: a second press would add nothing. What is written is known
        // only once it is sent (`ask`).
        let nothing_to_ask = !state.written && state.is_asking("");
        let cannot = can_peek(context.session.as_ref()).err().map(why);
        let mut submit = Submit::new("覗く", "peek").icon("eye").style(ButtonStyle::Secondary);
        if nothing_to_ask || cannot.is_some() {
            submit = submit.disabled();
        }
        let form = t
            .form([field], [submit])
            .trailing([t.text("会話には何も残さず、セッションも止めない").small()])
            .submit_on(SubmitOn::ModEnter)
            .reset()
            .key("form");
        let mut shown = Vec::new();
        // Gasho shows the button for the sessions that can be peeked at, but a link opens the panel for any.
        if let Some(why) = cannot {
            shown.push(t.text(why).tone(Tone::Warning).key("cannot"));
        }
        shown.push(form);
        if let Some(why) = &state.unread {
            let text = format!("前に覗いた答えを読めませんでした（{why}）");
            shown.push(t.text(text).small().tone(Tone::Danger).key("unread"));
        }
        shown.extend(state.cards.iter().map(|c| draw(t, c, context.app.utc_offset)));
        t.column(shown)
    }

    async fn handle(&self, event: UiEvent, _screen: Screen) -> Result<(), PluginError> {
        match (&*event.action, event.value) {
            ("edited", EventValue::Flag(written)) => self.state.borrow_mut().written = written,
            ("peek", EventValue::Form(fields)) => {
                let question = fields.into_iter().find_map(|(name, value)| match value {
                    FieldValue::Text(text) if name == "question" => Some(text),
                    _ => None,
                });
                self.state.borrow_mut().written = false;
                self.ask(trim(&question.unwrap_or_default()));
            }
            ("stop", _) => self.state.borrow_mut().cards.retain(|c| {
                let stopped = c.is_waiting() && event.key.as_ref() == Some(&c.key);
                if stopped {
                    c.leave();
                }
                !stopped
            }),
            _ => return Ok(()),
        }
        gasho_plugin::invalidate(&self.instance);
        Ok(())
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.state.borrow().end();
    }
}

impl Panel {
    /// Reads the answers kept for the session.
    fn read(&self) {
        let Some(session) = self.context.get().session.clone() else {
            return;
        };
        let (state, instance) = (self.state.clone(), self.instance.clone());
        let over = state.borrow().over.clone();
        let data_dir = PEEKS.with(|peeks| peeks.data_dir.clone());
        gasho_plugin::spawn(async move {
            if over.is_stopped() {
                return;
            }
            let kept = history(&data_dir, &session.id, &session.previous_ids);
            {
                let mut state = state.borrow_mut();
                match kept {
                    // Below the peeks made while they were not read yet: those are newer.
                    Ok(kept) => state.cards.extend(kept.into_iter().enumerate().map(|(n, p)| Card {
                        key: format!("kept-{n}"),
                        question: p.question,
                        said: Said::Answer {
                            answer: p.answer,
                            at: p.at.as_f64().unwrap_or_default() as i64,
                        },
                        peek: None,
                    })),
                    Err(e) => state.unread = Some(why(e)),
                }
            }
            gasho_plugin::invalidate(&instance);
        });
    }

    /// Peeks at the session. The answer may take longer than a press may: it is waited for in a task.
    fn ask(&self, question: &str) {
        let mut state = self.state.borrow_mut();
        if state.is_asking(question) {
            return;
        }
        let context = self.context.get();
        let asked = PEEKS.with(|peeks| peeks.ask(context.session.as_ref(), question));
        let waits = match asked {
            Ok(waits) => Rc::new(waits),
            Err(e) => {
                state.add(question.to_owned(), Said::Failed(why(e)), None);
                return;
            }
        };
        let queued = !waits.has_turn();
        let said = if queued { Said::Queued } else { Said::Peeking };
        let key = state.add(question.to_owned(), said, Some(waits.clone()));
        let (state, instance) = (self.state.clone(), self.instance.clone());
        gasho_plugin::spawn(async move {
            let now = |said: Said| {
                if let Some(card) = state.borrow_mut().cards.iter_mut().find(|c| c.key == key) {
                    card.said = said;
                    if !card.is_waiting() {
                        card.peek = None;
                    }
                }
                gasho_plugin::invalidate(&instance);
            };
            let answered = waits.unless_left(async {
                if queued {
                    waits.turn().await;
                    now(Said::Peeking);
                }
                waits.answer().await
            });
            match answered.await {
                Some(Ok(p)) => now(Said::Answer {
                    answer: p.answer,
                    at: p.at.as_f64().unwrap_or_default() as i64,
                }),
                Some(Err(e)) => now(Said::Failed(why(e))),
                None => {}
            }
        });
    }
}

/// The ids that the session's conversation has had.
fn ids(session: &Session) -> impl Iterator<Item = &String> {
    std::iter::once(&session.id).chain(&session.previous_ids)
}

/// Why something failed, for the person: what is not for them goes to the log, as gasho-daemon does with a method's.
fn why(e: PluginError) -> String {
    match e {
        PluginError::User(message) => message,
        PluginError::Internal(message) => {
            host::log(host::LogLevel::Error, &message);
            FAILED.into()
        }
    }
}

fn draw<'t>(t: &'t Tree, card: &Card, utc_offset: i32) -> NodeRef<'t> {
    let question = match &*card.question {
        "" => "いまの様子".into(),
        q => format!("質問: {q}"),
    };
    let mut head = vec![t.text(question).small()];
    if let Said::Answer { at, .. } = card.said {
        let time = peeked_at(at, gasho_plugin::time::now() as i64, utc_offset);
        head.push(t.text(format!("{time} に覗いた")).small());
    }
    let head = t.row(head).spread();
    let waits = |label: &str| {
        let stop = t.button("", "stop").icon("x").tooltip("止める").ghost();
        t.row([t.progress(label), stop.key(&card.key)]).spread()
    };
    let body = match &card.said {
        Said::Queued => waits("順番を待っています…"),
        Said::Peeking => waits("覗いています…"),
        Said::Answer { answer, .. } => t.markdown(answer),
        Said::Failed(why) => t.text(why).tone(Tone::Danger).selectable(),
    };
    t.card([head, body]).key(&card.key)
}
