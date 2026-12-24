// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The sessions started and the instructions sent from the cards' menus. It goes on however the person leaves the board:
//! what comes of it is told where it was asked for, or in another board that is open. In a worktree, one at a time, in
//! the order they were picked; a folder that is not trusted is asked about, one question after the other.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::daemons::{self, CallOptions};
use gasho_plugin::text::from_json;
use gasho_plugin::tree::{NodeRef, Tone, Tree};
use gasho_plugin::view::{Notice, NoticeTone, Screen};
use serde_json::json;

use crate::card::Done;
use crate::hub::boards;
use crate::hub::page::Action;

/// A session takes a while to start, and those asked for before are waited for on the working server.
const TIMEOUT: Duration = Duration::from_secs(120);

/// A worktree: the working server's id, and the path.
pub type Place = (String, String);

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// Starts a session, and opens it.
    Start,
    /// Sends the instruction `n` of the card `card`, which showed as `hash` with the name `name`.
    Send {
        card: String,
        n: usize,
        hash: String,
        name: String,
        /// The worktree had no session of Gasho's when it was picked.
        starts: bool,
    },
}

#[derive(Clone, Debug)]
pub struct Job {
    pub place: Place,
    /// The card's.
    pub label: String,
    pub what: What,
    /// The view it was picked in.
    pub instance: String,
}

impl Job {
    /// What the card says while it goes on.
    fn doing(&self) -> &'static str {
        match self.what {
            What::Start | What::Send { starts: true, .. } => "セッションを起動しています…",
            What::Send { .. } => "指示を送っています…",
        }
    }

    /// What the screen says when it begins.
    fn begins(&self) -> String {
        match &self.what {
            What::Send {
                name, starts: false, ..
            } => format!("{} に「{name}」を送っています…", self.label),
            _ => format!("{} でセッションを起動しています…", self.label),
        }
    }

    fn starts(&self) -> bool {
        matches!(self.what, What::Start | What::Send { starts: true, .. })
    }
}

/// Whether the agent may trust the folder of a job.
#[derive(Clone, Debug)]
pub struct Question {
    pub n: u64,
    pub job: Job,
    pub warnings: Vec<String>,
}

#[derive(Default)]
struct Line {
    /// Under way, or asked about.
    now: Option<Job>,
    next: VecDeque<Job>,
}

gasho_plugin::part_static! {
    static LINES: RefCell<BTreeMap<Place, Line>> = RefCell::default();
    static QUESTIONS: RefCell<(u64, VecDeque<Question>)> = RefCell::default();
}

/// Does `job` once those picked before it in its worktree are done.
pub fn add(job: Job) {
    let first = LINES.with(|l| {
        let mut l = l.borrow_mut();
        let line = l.entry(job.place.clone()).or_default();
        if line.now.is_some() {
            line.next.push_back(job.clone());
            return false;
        }
        line.now = Some(job.clone());
        true
    });
    if first {
        say(&job.instance, &job.begins(), Notice::default());
        gasho_plugin::spawn(go_on(job, false));
    }
    boards::draw_all();
}

/// What goes on in the worktree `place`.
pub fn doing(place: &Place) -> Option<&'static str> {
    LINES.with(|l| l.borrow().get(place)?.now.as_ref().map(Job::doing))
}

/// Does `job`, then those picked after it.
async fn go_on(mut job: Job, mut trust: bool) {
    loop {
        match call(&job, trust).await {
            Ok(Done::NeedsTrust { needs_trust }) => {
                ask(job, needs_trust);
                return;
            }
            Ok(Done::Session { session_id, warning }) => done(&job, &session_id, warning),
            Err(e) => say(
                &job.instance,
                &for_person(&e),
                Notice::default().tone(NoticeTone::Error),
            ),
        }
        let Some(next) = next(&job.place) else { return };
        (job, trust) = (next, false);
    }
}

/// The one after the job that ended in `place`.
fn next(place: &Place) -> Option<Job> {
    let next = LINES.with(|l| {
        let mut l = l.borrow_mut();
        let line = l.get_mut(place)?;
        line.now = line.next.pop_front();
        let next = line.now.clone();
        if next.is_none() {
            l.remove(place);
        }
        next
    });
    boards::draw_all();
    next
}

pub fn for_person(e: &PluginError) -> String {
    match e {
        PluginError::User(m) => m.clone(),
        PluginError::Internal(_) => "処理に失敗しました".into(),
    }
}

async fn call(job: &Job, trust: bool) -> Result<Done, PluginError> {
    let (server, path) = &job.place;
    let (method, params, summary) = match &job.what {
        What::Start => (
            "start",
            json!({ "path": path, "trust": trust }),
            format!("{} でセッションを起動する", job.label),
        ),
        What::Send {
            card, n, hash, name, ..
        } => (
            "send",
            json!({ "card": card, "path": path, "n": n, "hash": hash, "trust": trust }),
            format!("{} に「{name}」を送る", job.label),
        ),
    };
    let options = CallOptions {
        summary: Some(summary),
        timeout: Some(TIMEOUT),
    };
    let text = daemons::call_with(server, method, &params.to_string(), options).await?;
    from_json(&text).map_err(|e| PluginError::internal(format!("{method}: {e}")))
}

fn done(job: &Job, session_id: &str, warning: Option<String>) {
    let open = Action::OpenSession {
        server: job.place.0.clone(),
        session: session_id.into(),
    };
    let mut notice = Notice::default().action("セッションを開く", open.to_string());
    if let Some(warning) = warning {
        notice = notice.detail(warning).tone(NoticeTone::Warning);
    }
    match &job.what {
        What::Send { name, .. } => say(
            &job.instance,
            &format!("{} に「{name}」を送りました。", job.label),
            notice,
        ),
        // Leaving the board, the question of another card still starting one would wait unseen till the person is back:
        // the board stays, and the last to start is opened.
        What::Start if others_start(job) => {
            let told = "でセッションを起動しました。ほかのカードの起動中だったので、カンバンのままにしました。";
            say(&job.instance, &format!("{} {told}", job.label), notice);
        }
        What::Start => {
            say(
                &job.instance,
                &format!("{} でセッションを起動しました。", job.label),
                notice,
            );
            if let Some(screen) = gasho_plugin::screen_of(&job.instance) {
                screen.open_session(&job.place.0, session_id);
            }
        }
    }
}

/// Another card of the same board starts a session, or asks about its folder.
fn others_start(job: &Job) -> bool {
    LINES.with(|l| {
        let l = l.borrow();
        let others = l.iter().filter(|(place, _)| **place != job.place);
        others
            .flat_map(|(_, line)| line.now.iter().chain(&line.next))
            .any(|j| j.starts() && j.instance == job.instance)
    })
}

/// The screen it was asked in, or that of another board when that one was left.
fn screen(instance: &str) -> Option<Screen> {
    let others = boards::views();
    let all = std::iter::once(instance).chain(others.iter().map(String::as_str));
    all.filter(|i| boards::is_open(i)).find_map(gasho_plugin::screen_of)
}

fn say(instance: &str, text: &str, notice: Notice) {
    if let Some(screen) = screen(instance) {
        screen.notify(text, notice);
    }
}

// ---- whether to trust a folder ----

fn ask(job: Job, warnings: Vec<String>) {
    QUESTIONS.with(|q| {
        let (last, line) = &mut *q.borrow_mut();
        *last += 1;
        line.push_back(Question {
            n: *last,
            job,
            warnings,
        });
    });
    boards::draw_all();
}

/// The question the view `instance` shows: the first one asked for in it, or in one that is there no more.
pub fn question(instance: &str) -> Option<Question> {
    QUESTIONS.with(|q| {
        let q = q.borrow();
        let mine = |q: &&Question| q.job.instance == instance || !boards::is_open(&q.job.instance);
        q.1.iter().find(mine).cloned()
    })
}

/// The person's answer to the question `n`. No: nothing that waited for the session is done.
pub fn answer(n: u64, yes: bool) {
    let question = QUESTIONS.with(|q| {
        let line = &mut q.borrow_mut().1;
        let at = line.iter().position(|q| q.n == n)?;
        line.remove(at)
    });
    // Answered in another view meanwhile.
    let Some(question) = question else { return };
    let job = question.job;
    if yes {
        say(&job.instance, &job.begins(), Notice::default());
        gasho_plugin::spawn(go_on(job, true));
    } else {
        LINES.with(|l| l.borrow_mut().remove(&job.place));
    }
    boards::draw_all();
}

/// Asks whether Claude Code may trust `folder`. `answer`: the action of a yes or a no.
pub fn trust_dialog<'t>(
    t: &'t Tree,
    folder: &str,
    warnings: &[String],
    answer: impl Fn(bool) -> String,
) -> NodeRef<'t> {
    let text = "Claude Code は、このフォルダーをまだ信頼していません。信頼すると、セッションはこのフォルダーのファイルを読み書きし、コマンドを実行できます。";
    let mut parts = vec![t.text(text), t.code(folder)];
    parts.extend(warnings.iter().map(|w| t.text(format!("・{w}")).tone(Tone::Warning)));
    let buttons = [
        t.button("やめる", answer(false)),
        t.button("信頼して起動する", answer(true)).primary(),
    ];
    let dialog = t.dialog("このフォルダーを信頼しますか", parts).actions(buttons);
    dialog.on_close(answer(false))
}
