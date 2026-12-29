// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the buttons of a pull request do, on its row and in its panel: make its review worktree on a working server, start
//! a session there and send the chosen template; open the worktree it has, or start a new session there; send the Agent in
//! its worktree what "マージしてもらう", "差し戻す" or "修正してもらう" asks; and remove its review worktree. The daemon part
//! does each of them, from what it reads of GitHub itself; here they are put in order, and the person is asked in between
//! (questions.rs). The page stays where it is, so that the person can go on to other pull requests: a notice says how it
//! went. The work goes on when its view is left.

use std::cell::RefCell;
use std::cmp::Reverse;

use gasho_plugin::daemons::{self, CallOptions};
use gasho_plugin::text::from_json;
use gasho_plugin::tree::UiEvent;
use gasho_plugin::view::{Notice, NoticeTone, Screen, Session};
use gasho_plugin::{PluginError, part_static};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::hub::at_work::Hold;
use crate::hub::listing::{CleanupKind, Item, Pr, PrWorktree, Spot};
use crate::hub::lists;
use crate::hub::progress::{AskKind, can_push, is_in};
use crate::hub::questions::{self, About, Answer, Removal, folder_name};
use crate::hub::templates::{self, Template};
use crate::hub::told;
use crate::hub::work::{Underway, mark_asked};

/// The names of the actions. After each: the address of the pull request, the id of the working server, and for some, the
/// name of a template or what is asked, with a space between them.
pub const CREATE: &str = "pr-create";
pub const OPEN: &str = "pr-open";
pub const NEW: &str = "pr-new";
pub const REVIEW: &str = "pr-review";
pub const ASK: &str = "pr-ask";
pub const REMOVE: &str = "pr-remove";
/// The button of a notice: the id of the working server, and of the session.
const SESSION: &str = "session-open";

pub const CANNOT_LAUNCH: &str = "この working server では、Gasho からセッションを起動できません。";

part_static! {
    /// How many buttons are starting a session, or making the worktree to start it in. Opening a session leaves the page,
    /// and the questions still to come would wait unseen till the person is back: while one is starting, a session started
    /// by another is not opened.
    static STARTING: RefCell<usize> = RefCell::default();
}

struct Starting;

impl Starting {
    fn new() -> Self {
        STARTING.with(|s| *s.borrow_mut() += 1);
        Self
    }
}

impl Drop for Starting {
    fn drop(&mut self) {
        STARTING.with(|s| *s.borrow_mut() -= 1);
    }
}

/// The sessions Gasho started in a folder (or below it) of a working server, the one used last first: only these open in
/// Gasho.
pub fn sessions_in<'a>(sessions: &'a [Session], machine: &str, dir: &str) -> Vec<&'a Session> {
    let is_there = |s: &&Session| s.managed && s.machine == machine && is_in(&s.cwd, dir);
    let mut found: Vec<&Session> = sessions.iter().filter(is_there).collect();
    found.sort_by_key(|s| Reverse(s.last_activity_at.or(s.started_at)));
    found
}

fn last_used(machine: &str, dir: &str) -> Option<String> {
    let sessions = daemons::sessions();
    sessions_in(&sessions, machine, dir).first().map(|s| s.id.clone())
}

impl AskKind {
    /// As the daemon part's `ask` names it.
    pub fn id(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::SendBack => "sendBack",
            Self::Fix => "fix",
        }
    }
}

/// What the daemon part's `start` gives.
#[derive(Deserialize)]
#[serde(untagged)]
enum Start {
    Fork {
        fork: Fork,
    },
    Trust {
        trust: Trust,
    },
    #[serde(rename_all = "camelCase")]
    Started {
        session_id: String,
        #[serde(default)]
        trusted: bool,
        warning: Option<String>,
    },
}

#[derive(Deserialize)]
struct Fork {
    path: String,
    files: Vec<String>,
    title: String,
    author: Option<String>,
}

#[derive(Deserialize)]
struct Trust {
    path: String,
    warnings: Vec<String>,
}

#[derive(Deserialize)]
pub struct Created {
    pub path: String,
    /// False: it was there already.
    pub created: bool,
    /// How it was made otherwise than usual (detached HEAD, another folder name…).
    pub note: Option<String>,
}

#[derive(Deserialize)]
pub struct Sent {
    #[serde(default)]
    queued: bool,
    pub warning: Option<String>,
    unfollowed: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MergeOptions {
    method: String,
    delete_branch: bool,
}

pub struct Started {
    pub id: String,
    /// The person's yes was needed to trust the folder.
    pub trusted: bool,
    pub warning: Option<String>,
}

/// Why no session started.
pub enum NotStarted {
    /// The person said no to a fork's code.
    Fork,
    /// The person said no to trusting the folder.
    Trust,
    Failed(String),
}

/// How the person is asked about a folder Claude Code does not trust.
#[derive(Clone, Copy, Default)]
pub struct Trusting {
    /// One it has no warnings about is trusted without asking.
    pub quietly: bool,
    /// What else a yes means.
    pub note: Option<&'static str>,
}

/// A pull request on a working server, and the view a button of it was pressed in.
#[derive(Clone)]
pub struct Job {
    pub instance: String,
    pub pr: Pr,
    pub spot: Spot,
}

/// `4rtofl/app#7`
fn name(pr: &Pr) -> String {
    format!("{}#{}", pr.repo, pr.number)
}

impl Job {
    fn session_action(&self, id: &str) -> String {
        format!("{SESSION} {} {id}", self.spot.machine)
    }

    fn tell(&self, text: &str) {
        told::notify(&self.instance, text, Notice::default());
    }

    fn fail(&self, text: &str) {
        told::notify(&self.instance, text, Notice::default().tone(NoticeTone::Error));
    }

    /// With a button that opens the session.
    fn tell_of(&self, id: &str, text: &str, tone: NoticeTone) {
        let notice = Notice::default()
            .tone(tone)
            .action("セッションを開く", self.session_action(id));
        told::notify(&self.instance, text, notice);
    }

    /// Calls a method of the daemon part for the pull request; the error is for the person. `summary`: what is done, for the
    /// operations log.
    async fn call<T: DeserializeOwned>(&self, method: &str, more: Value, summary: Option<String>) -> Result<T, String> {
        let Pr { repo, number, url, .. } = &self.pr;
        let mut params = json!({ "repo": repo, "number": number, "url": url });
        if let (Some(all), Value::Object(more)) = (params.as_object_mut(), more) {
            all.extend(more);
        }
        let options = CallOptions {
            summary,
            ..CallOptions::default()
        };
        let machine = &self.spot.machine;
        let out = daemons::call_with(machine, method, &params.to_string(), options).await;
        let read =
            |text: String| from_json(&text).map_err(|e| PluginError::internal(format!("{method} of {machine}: {e}")));
        out.and_then(read).map_err(|e| lists::why(&e))
    }

    /// Makes its review worktree, or finds the one it has.
    pub async fn create(&self) -> Result<Created, String> {
        let summary = format!("{} のレビュー用の worktree を作る", name(&self.pr));
        let made = self.call("create", json!({}), Some(summary)).await;
        lists::outdated(&self.spot.machine);
        made
    }

    /// Starts a session in its worktree `path`, asking the person first when it is a fork's code, or when Claude Code does
    /// not trust the folder yet. What they saw goes with their yes: when there is more by then, they are asked again.
    /// `ask`: what it is started to be asked, when that goes by a verdict: none starts for one that changed.
    pub async fn start(
        &self,
        hold: &Hold,
        path: &str,
        trusting: Trusting,
        ask: Option<&Value>,
    ) -> Result<Started, NotStarted> {
        let mut params = ask.map_or_else(|| json!({}), |ask| json!({ "ask": ask }));
        loop {
            hold.say(format!("{} でセッションを起動しています…", folder_name(path)));
            let summary = format!("{} の worktree でセッションを起動する", name(&self.pr));
            let start = self.call("start", params.clone(), Some(summary)).await;
            match start.map_err(NotStarted::Failed)? {
                Start::Started {
                    session_id,
                    trusted,
                    warning,
                } => {
                    return Ok(Started {
                        id: session_id,
                        trusted,
                        warning,
                    });
                }
                Start::Fork { fork } => {
                    hold.say("");
                    let about = About::Fork {
                        number: self.pr.number,
                        title: fork.title,
                        author: fork.author,
                        path: fork.path,
                        files: fork.files.clone(),
                    };
                    if questions::ask(about).await == Answer::No {
                        return Err(NotStarted::Fork);
                    }
                    params["fork"] = json!(fork.files);
                }
                Start::Trust { trust } => {
                    if !(trusting.quietly && trust.warnings.is_empty()) {
                        hold.say("");
                        let about = About::Trust {
                            path: trust.path,
                            warnings: trust.warnings.clone(),
                            note: trusting.note,
                        };
                        if questions::ask(about).await == Answer::No {
                            return Err(NotStarted::Trust);
                        }
                    }
                    params["trust"] = json!(trust.warnings);
                }
            }
        }
    }

    /// [`Job::start`] for a button: why none started is told.
    async fn start_or_tell(&self, hold: &Hold, path: &str, ask: Option<&Value>) -> Option<Started> {
        let _starting = Starting::new();
        match self.start(hold, path, Trusting::default(), ask).await {
            Ok(started) => return Some(started),
            Err(NotStarted::Fork) => self.tell(&self.not_started(path)),
            Err(NotStarted::Trust) => {}
            Err(NotStarted::Failed(why)) => self.fail(&why),
        }
        None
    }

    pub fn not_started(&self, path: &str) -> String {
        format!(
            "#{} のセッションは起動していません。worktree（{}）はそのまま残しています。",
            self.pr.number,
            folder_name(path)
        )
    }

    /// Sends a session the review of the pull request, by the template.
    pub async fn send_review(&self, id: &str, template: &Template) -> Result<Sent, String> {
        let summary = format!("{} のレビューの指示を送る", name(&self.pr));
        let params = json!({ "sessionId": id, "template": template.body });
        self.call("review", params, Some(summary)).await
    }

    /// Sends a session just started the review, and tells how that went: `done` when all did. `notes`: what to say after it.
    async fn review(&self, hold: &Hold, started: &Started, template: &Template, done: &str, note: &str) {
        let t = &template.name;
        hold.say(format!("「{t}」を送っています…"));
        match self.send_review(&started.id, template).await {
            Err(why) => {
                let text = format!("セッションは起動しましたが、「{t}」を送れませんでした：{why}{note}");
                self.tell_of(&started.id, &text, NoticeTone::Error);
            }
            Ok(sent) => {
                mark_asked(&self.pr, Underway::Review, gasho_plugin::time::now());
                match sent.warning {
                    Some(warning) => {
                        let text = format!("「{t}」を送りました。{warning}{note}");
                        self.tell_of(&started.id, &text, NoticeTone::Error);
                    }
                    None => self.tell_of(&started.id, &format!("{done}{note}"), NoticeTone::Info),
                }
            }
        }
    }

    /// Makes the review worktree, starts a session there and sends the template (none for "何も送らない"). When the worktree
    /// turns out to be there already, it takes the Gasho session used last there (or starts one) and sends nothing.
    async fn create_and_start(&self, hold: &Hold, template: Option<Template>) {
        // Counted as a whole, so that no moment between making the worktree and starting its session goes uncounted.
        let _starting = Starting::new();
        let n = self.pr.number;
        hold.say(format!("#{n} のレビュー用の worktree を作っています…"));
        let made = match self.create().await {
            Ok(made) => made,
            Err(why) => return self.fail(&why),
        };
        if !made.created {
            let id = match last_used(&self.spot.machine, &made.path) {
                Some(id) => Some(id),
                None => self.start_or_tell(hold, &made.path, None).await.map(|s| s.id),
            };
            if let Some(id) = id {
                let folder = folder_name(&made.path);
                let text = format!("#{n} のレビュー用の worktree はもうありました（{folder}）。");
                self.tell_of(&id, &text, NoticeTone::Info);
            }
            return;
        }
        let Some(started) = self.start_or_tell(hold, &made.path, None).await else {
            if let Some(note) = made.note {
                self.fail(&format!(
                    "#{n} のレビュー用の worktree を作りましたが、セッションを起動しませんでした。 {note}"
                ));
            }
            return;
        };
        let notes = started.warning.iter().chain(&made.note);
        let note: String = notes.map(|note| format!(" {note}")).collect();
        match template {
            Some(t) => {
                let done = format!("#{n} のセッションを起動し、「{}」を送りました。", t.name);
                self.review(hold, &started, &t, &done, &note).await;
            }
            None => {
                let text = format!("#{n} のセッションを起動しました。{note}");
                self.tell_of(&started.id, &text, NoticeTone::Info);
            }
        }
    }

    /// "レビューする" on my own pull request, whose worktree is there already (the one I made it in): a new session there,
    /// apart from the one that made the changes.
    async fn review_in(&self, hold: &Hold, wt: &PrWorktree, template: Template) {
        let Some(started) = self.start_or_tell(hold, &wt.path, None).await else {
            return;
        };
        let note = started.warning.iter().map(|w| format!(" {w}")).collect::<String>();
        let done = format!(
            "#{} のレビューのセッションを起動し、「{}」を送りました。",
            self.pr.number, template.name
        );
        self.review(hold, &started, &template, &done, &note).await;
    }

    /// Opens the Gasho session used last in the worktree (`last`), or one started there.
    async fn open(&self, hold: &Hold, wt: &PrWorktree, last: bool) {
        let there = last.then(|| last_used(&self.spot.machine, &wt.path)).flatten();
        let (id, warning) = match there {
            Some(id) => (id, None),
            None => match self.start_or_tell(hold, &wt.path, None).await {
                Some(started) => (started.id, started.warning),
                None => return,
            },
        };
        if let Some(warning) = warning {
            self.tell_of(&id, &warning, NoticeTone::Warning);
        }
        let folder = folder_name(&wt.path);
        let others = STARTING.with(|s| *s.borrow() > 0);
        match gasho_plugin::screen_of(&self.instance).filter(|_| !others) {
            Some(screen) => screen.open_session(&self.spot.machine, &id),
            None if others => {
                let text = format!(
                    "{folder} のセッションを開けます。ほかのセッションの起動中だったので、このページのままにしました。"
                );
                self.tell_of(&id, &text, NoticeTone::Info);
            }
            None => self.tell_of(&id, &format!("{folder} のセッションを開けます。"), NoticeTone::Info),
        }
    }

    /// Sends the Agent in the worktree what a button asks, in the Gasho session used last there, or one started there. A
    /// session at work gets it once it is done.
    async fn ask(&self, hold: &Hold, wt: &PrWorktree, kind: AskKind) {
        let follow = match kind {
            AskKind::Merge => Some(CleanupKind::Merge),
            AskKind::SendBack => Some(CleanupKind::SendBack),
            AskKind::Fix => None,
        };
        let mut cleanup = false;
        if let Some(follow) = follow {
            let steps = match self.steps(follow).await {
                Ok(steps) => steps,
                Err(why) => return self.fail(&why),
            };
            let about = About::Ask {
                kind: follow,
                number: self.pr.number,
                title: self.pr.title.clone(),
                worktree: wt.clone(),
                steps,
                cannot: cannot_clean(follow, wt, &self.spot.place.primary),
            };
            match questions::ask(about).await {
                Answer::No => return,
                Answer::Yes { cleanup: wanted } => cleanup = wanted,
            }
        }
        let mut asked = json!({ "kind": kind.id(), "sha": self.pr.mark.as_ref().map(|m| &m.sha) });
        let id = match last_used(&self.spot.machine, &wt.path) {
            Some(id) => id,
            None => match self.start_or_tell(hold, &wt.path, Some(&asked)).await {
                Some(started) => started.id,
                None => return,
            },
        };
        let label = kind.label();
        hold.say(format!("「{label}」を送っています…"));
        asked["sessionId"] = json!(id);
        asked["cleanup"] = json!(cleanup);
        let then = if cleanup {
            "、終わったら worktree を片付ける"
        } else {
            ""
        };
        let done = if cleanup { "送り" } else { "送る" };
        let summary = format!("{} の「{label}」を{done}{then}", name(&self.pr));
        let sent: Sent = match self.call("ask", asked, Some(summary)).await {
            Ok(sent) => sent,
            Err(why) => return self.fail(&format!("「{label}」を送れませんでした：{why}")),
        };
        mark_asked(&self.pr, Underway::Asked(kind), gasho_plugin::time::now());
        if follow.is_some() {
            lists::outdated(&self.spot.machine);
        }
        let text = if sent.queued {
            format!("「{label}」を送りました。セッションの作業が終わってから入力されます。")
        } else {
            format!("「{label}」をセッションに送りました。")
        };
        match sent.warning {
            Some(warning) => self.tell_of(&id, &format!("{text}{warning}"), NoticeTone::Error),
            None => self.tell_of(&id, &text, NoticeTone::Info),
        }
        if let Some(why) = sent.unfollowed {
            self.fail(&format!(
                "指示は送りましたが、終わったら片付けるように覚えられませんでした：{why}"
            ));
        }
    }

    /// What the Agent will do, as the question lists it.
    async fn steps(&self, kind: CleanupKind) -> Result<Vec<String>, String> {
        if kind == CleanupKind::SendBack {
            return Ok(vec![
                "レビュー結果のコメントを元に、request changes のレビューを付けます".into(),
                "自分では直さず、push もしません".into(),
            ]);
        }
        let merge: MergeOptions = self.call("mergeOptions", json!({}), None).await?;
        Ok(merge_steps(&self.pr, &merge.method, merge.delete_branch))
    }

    /// Removes the review worktree, or the one a merge asked to clean up, and its local branch, once the person agrees: the
    /// daemon part first says what would go (or why it would not), and the files git does not track go only as the person
    /// saw them listed.
    async fn remove(&self, hold: &Hold, wt: &PrWorktree) {
        let what = name(&self.pr);
        hold.say(format!("{} を片付けられるか確かめています…", folder_name(&wt.path)));
        let summary = format!("{what} のレビュー用の worktree を片付けられるか確かめる");
        let mut removal: Removal = match self.call("remove", json!({ "check": true }), Some(summary)).await {
            Ok(removal) => removal,
            Err(why) => return self.fail(&why),
        };
        loop {
            hold.say("");
            let about = About::Remove {
                machine: self.spot.machine.clone(),
                worktree: wt.clone(),
                removal: removal.clone(),
            };
            if questions::ask(about).await == Answer::No {
                return;
            }
            hold.say(format!("{} を片付けています…", folder_name(&removal.path)));
            let agreed = match &removal.token {
                Some(token) => json!({ "agreed": token }),
                None => json!({}),
            };
            let summary = format!("{what} の worktree を片付ける");
            let removed: Result<Removal, String> = self.call("remove", agreed, Some(summary)).await;
            // Files came or went since they were listed: the person sees the new list.
            if let Ok(again) = &removed
                && !again.removed
            {
                removal = again.clone();
                continue;
            }
            lists::outdated(&self.spot.machine);
            return match removed {
                Ok(removed) => self.tell(&removed_text(&removed)),
                Err(why) => self.fail(&why),
            };
        }
    }
}

fn removed_text(r: &Removal) -> String {
    let files = (r.file_count > 0).then(|| format!("git が追跡していないファイル {} 件", r.file_count));
    let branch = r.branch.as_ref().map(|b| format!("ローカルのブランチ {b} "));
    let also = match (files, branch) {
        (Some(files), Some(branch)) => format!("（{files}と、{branch}も消しました）"),
        (None, None) => String::new(),
        (files, branch) => format!("（{}も消しました）", files.or(branch).unwrap_or_default()),
    };
    format!("{} を片付けました{also}。", folder_name(&r.path))
}

/// Why the worktree cannot be removed once the merge or the send-back is done.
fn cannot_clean(kind: CleanupKind, wt: &PrWorktree, primary: &str) -> Option<&'static str> {
    if wt.path == primary {
        Some("リポジトリの本体の checkout なので、片付けません。")
    } else if kind == CleanupKind::SendBack && !wt.review {
        Some("差し戻しのあとも作業が続くので、レビュー用の worktree（review-<リポジトリ名>-<番号>）だけを片付けます。")
    } else {
        None
    }
}

fn merge_steps(pr: &Pr, method: &str, delete_branch: bool) -> Vec<String> {
    let method = match method {
        "merge" => "merge（マージコミットを作る）",
        other => other,
    };
    let conflict = if can_push(pr) {
        "base とのコンフリクトがあれば取り込んで解決し、push します。解決で中身が変わったときは、マージせずにコメントします"
    } else {
        "base とのコンフリクトがあれば、マージせずに止めます（head に push できないため）"
    };
    let (approve, merge) = if pr.own {
        let merge = format!("{method} で、ブランチのルール（approve が要る）を迂回して（--admin）マージします");
        ("自分の Pull request なので、approve はしません", merge)
    } else {
        (
            "レビューの結果を元に approve します",
            format!("{method} でマージします"),
        )
    };
    let mut steps = vec![
        conflict.into(),
        "チェックが通るのを待ちます".into(),
        approve.into(),
        merge,
    ];
    if delete_branch && !pr.fork {
        steps.push(format!("GitHub の head のブランチ（{}）を消します", pr.branch));
    }
    steps
}

/// What was pressed.
enum Press {
    Create(Option<Template>),
    Open { last: bool },
    Review(Template),
    Ask(AskKind),
    Remove,
}

/// A press of a button of a pull request, in the view `instance`; false when `event` is of something else. `find`: the pull
/// request of an address, as the view shows it now.
pub fn handle(event: &UiEvent, instance: &str, screen: &Screen, find: impl FnOnce(&str) -> Option<Item>) -> bool {
    let mut words = event.action.splitn(4, ' ');
    let mut next = || words.next().unwrap_or_default();
    let (action, first, second, rest) = (next(), next(), next(), next());
    if action == SESSION {
        screen.open_session(first, second);
        return true;
    }
    let template = || templates::now().templates.into_iter().find(|t| t.name == rest);
    let press = match action {
        CREATE if rest.is_empty() => Some(Press::Create(None)),
        CREATE => template().map(|t| Press::Create(Some(t))),
        OPEN => Some(Press::Open { last: true }),
        NEW => Some(Press::Open { last: false }),
        REVIEW => template().map(Press::Review),
        ASK => [AskKind::Merge, AskKind::SendBack, AskKind::Fix]
            .into_iter()
            .find(|k| k.id() == rest)
            .map(Press::Ask),
        REMOVE => Some(Press::Remove),
        _ => return false,
    };
    let job = find(first).and_then(|item| {
        let spot = item.spots.into_iter().find(|s| s.machine == second)?;
        Some(Job {
            instance: instance.to_owned(),
            pr: item.pr,
            spot,
        })
    });
    let (Some(job), Some(press)) = (job, press) else {
        let text = "画面に出ているものから変わったので、何もしていません。もう一度試してください。";
        screen.notify(text, Notice::default().tone(NoticeTone::Error));
        return true;
    };
    // Pressed on two screens at once, it is done once.
    if let Some(hold) = Hold::take(&job.pr.url) {
        gasho_plugin::spawn(async move { job.run(&hold, press).await });
    }
    true
}

impl Job {
    async fn run(&self, hold: &Hold, press: Press) {
        let worktree = self.spot.place.worktree.as_ref();
        match (press, worktree) {
            (Press::Create(template), _) => self.create_and_start(hold, template).await,
            (Press::Open { last }, Some(wt)) => self.open(hold, wt, last).await,
            (Press::Review(template), Some(wt)) => self.review_in(hold, wt, template).await,
            (Press::Ask(kind), Some(wt)) => self.ask(hold, wt, kind).await,
            (Press::Remove, Some(wt)) => self.remove(hold, wt).await,
            (_, None) => {}
        }
    }
}
