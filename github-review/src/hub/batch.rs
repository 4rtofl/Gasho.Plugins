// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! "まとめてレビューさせる": for each pull request the person picked, one at a time (git in one clone at a time), makes its
//! review worktree on a working server, starts a session there and sends the template, as "worktree を作る" does, without
//! opening the sessions. One run for every screen: it goes on when its page is left, and the page says how far it is. Those
//! from a fork are not among them, nor those with a worktree anywhere.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;

use gasho_plugin::part_static;
use gasho_plugin::tree::{EventValue, Gap, Icon, MenuEntry, MenuText, NodeRef, Target, Tone, Tree, UiEvent};
use gasho_plugin::view::{Notice, NoticeTone};

use crate::hub::actions::{CANNOT_LAUNCH, Job, NotStarted, Trusting};
use crate::hub::at_work::{self, Hold};
use crate::hub::buttons::template_item;
use crate::hub::listing::{Item, Pr, State};
use crate::hub::questions::folder_name;
use crate::hub::servers::Servers;
use crate::hub::templates::{self, Template};
use crate::hub::told;
use crate::hub::work::{Underway, WORK, mark_asked};

/// Chooses from the menu: the id of the working server and the name of the template come after it.
const PICK: &str = "batch-pick";
/// Ticks a pull request, or takes it off: its address is the key.
const TICK: &str = "batch-tick";
const START: &str = "batch-start";
/// Closes the dialog. With the id of a choice, that of the choice; else that of the run, which goes on.
const CLOSE: &str = "batch-close";
/// Opens the dialog of the run.
const SHOW: &str = "batch-show";
/// Takes how the run went off the page.
const SEEN: &str = "batch-seen";

const TRUST_NOTE: &str = "まとめてレビューさせている途中です。一度信頼すると、このあとのフォルダーは、Claude Code が警告を出さないものだけ確かめずに信頼します。";

/// The pull requests with no worktree on any working server and a clone on `machine`.
pub fn targets(items: &[Item], machine: &str) -> Vec<Item> {
    let is_free =
        |i: &&Item| i.pr.state == State::Open && !i.pr.fork && i.spots.iter().all(|s| s.place.worktree.is_none());
    let there = |i: &Item| {
        let spot = i.spots.iter().find(|s| s.machine == machine)?.clone();
        Some(Item {
            pr: i.pr.clone(),
            spots: vec![spot],
        })
    };
    items.iter().filter(is_free).filter_map(there).collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    Waiting,
    Working,
    Done,
    Skipped,
    Failed,
}

#[derive(Clone, Debug)]
struct Step {
    pr: Pr,
    state: Stage,
    /// Why it was skipped or failed; of one done, what did not go as asked in sending (the effort level, say).
    text: Option<String>,
    /// It was sent, but not quite as asked.
    warned: bool,
    /// The session started for it.
    session: Option<String>,
}

/// The run there is, or was last.
struct Run {
    machine: String,
    steps: Vec<Step>,
    running: bool,
    /// How it went, once it ended, until a page showed it.
    unseen: Option<(String, NoticeTone)>,
}

part_static! {
    static RUN: RefCell<Option<Run>> = RefCell::default();
}

/// What the person chose from the menu of a page, before it starts.
struct Choice {
    /// Its presses name it: one of a dialog that is gone is not about the one in its place.
    id: u32,
    machine: String,
    template: Template,
    targets: Vec<Item>,
    picked: BTreeSet<String>,
}

/// What a review page shows of it.
#[derive(Default)]
pub struct Batch {
    last: Cell<u32>,
    choice: RefCell<Option<Choice>>,
    /// The dialog of the run is open.
    is_open: Cell<bool>,
}

fn is_running() -> bool {
    RUN.with(|r| r.borrow().as_ref().is_some_and(|r| r.running))
}

/// The button with its menu: a template for each working server that has pull requests to do and can start sessions.
pub fn menu<'t>(t: &'t Tree, items: &[Item], servers: &Servers, templates: &[Template]) -> NodeRef<'t> {
    let each = servers.ready.iter().map(|s| (s, targets(items, &s.id).len()));
    let there: Vec<_> = each.filter(|(_, n)| *n > 0).collect();
    let none = if there.is_empty() {
        Some(
            "開いている Pull request のうち、worktree の無いものがありません（fork の Pull request は対象にしません）。",
        )
    } else if templates.is_empty() {
        Some("設定で、送る指示のテンプレートを足してください。")
    } else {
        None
    };
    let has_fork = items.iter().any(|i| i.pr.fork && i.pr.state == State::Open);
    let mut entries: Vec<MenuEntry> = Vec::new();
    for (i, (server, n)) in there.iter().enumerate() {
        if i > 0 {
            entries.push(MenuEntry::Divider);
        }
        entries.push(MenuEntry::Heading(if servers.ready.len() > 1 {
            format!("{} の {n} 件に送る指示", server.name)
        } else {
            format!("開いていて worktree の無い {n} 件に送る指示")
        }));
        if has_fork {
            let text = "fork の Pull request は対象にしません。行のボタンから 1 件ずつ始めてください。";
            entries.push(MenuText::new(text).into());
        }
        if !server.can_launch {
            entries.push(MenuText::new(CANNOT_LAUNCH).tone(Tone::Warning).into());
        }
        entries.extend(templates.iter().map(|x| {
            let item = template_item(x, format!("{PICK} {} {}", server.id, x.name));
            if server.can_launch { item } else { item.disabled() }.into()
        }));
    }
    let at_work = is_running() || items.iter().any(|i| at_work::doing(&i.pr.url).is_some());
    t.menu("まとめてレビューさせる", entries)
        .icon("sparkles")
        .when(at_work || none.is_some(), NodeRef::disabled)
        .when_some(none, |b, why| b.tooltip(why))
}

/// How far the run is, or how it went until that was seen.
pub fn progress(t: &Tree) -> Option<NodeRef<'_>> {
    RUN.with(|r| {
        let r = r.borrow();
        let run = r.as_ref()?;
        let nothing: [NodeRef; 0] = [];
        if let Some((text, tone)) = &run.unseen {
            let tone = if *tone == NoticeTone::Error {
                Tone::Danger
            } else {
                Tone::Neutral
            };
            let buttons = [t.button("結果を見る", SHOW), t.button("閉じる", SEEN).ghost()];
            return Some(
                t.callout(tone, text, nothing)
                    .children([t.row(buttons).gap(Gap::Small)])
                    .key("batch"),
            );
        }
        if !run.running {
            return None;
        }
        let at = run.steps.iter().position(|s| s.state == Stage::Working)?;
        let text = format!(
            "{} / {}：#{} のレビューを用意しています…",
            at + 1,
            run.steps.len(),
            run.steps[at].pr.number
        );
        let line = t.row([t.spinner(), t.text(text), t.button("進みを見る", SHOW)]);
        Some(t.card([line.align(gasho_plugin::tree::Align::Center)]).key("batch"))
    })
}

fn label(pr: &Pr) -> String {
    format!("{}#{} {}", pr.repo, pr.number, pr.title)
}

impl Batch {
    /// The dialog: which of the pull requests to do; once started, how each of them goes.
    pub fn draw<'t>(&self, t: &'t Tree) -> Option<NodeRef<'t>> {
        if let Some(choice) = &*self.choice.borrow() {
            return Some(choice.draw(t));
        }
        if !self.is_open.get() {
            return None;
        }
        RUN.with(|r| r.borrow().as_ref().map(|run| run.draw(t)))
    }

    /// Something pressed in the page `instance`; false when `event` is of something else. `items`: those of the upper part
    /// of the page.
    pub fn handle(&self, event: &UiEvent, instance: &str, items: impl FnOnce() -> Vec<Item>) -> bool {
        let (name, rest) = event.action.split_once(' ').unwrap_or((&event.action, ""));
        let is_shown = self.choice.borrow().as_ref().is_some_and(|c| c.id.to_string() == rest);
        match name {
            PICK => {
                let (machine, template) = rest.split_once(' ').unwrap_or_default();
                let chosen = templates::now().templates.into_iter().find(|t| t.name == template);
                let targets = targets(&items(), machine);
                self.last.set(self.last.get() + 1);
                let choice = chosen.filter(|_| !targets.is_empty()).map(|template| Choice {
                    id: self.last.get(),
                    machine: machine.to_owned(),
                    template,
                    picked: targets.iter().map(|i| i.pr.url.clone()).collect(),
                    targets,
                });
                self.choice.replace(choice);
            }
            TICK if is_shown => {
                if let (Some(choice), Some(url)) = (&mut *self.choice.borrow_mut(), &event.key) {
                    if event.value == EventValue::Flag(true) {
                        choice.picked.insert(url.clone());
                    } else {
                        choice.picked.remove(url);
                    }
                }
            }
            START if is_shown => {
                if let Some(choice) = self.choice.take() {
                    start(instance, choice);
                    self.is_open.set(true);
                }
            }
            CLOSE if rest.is_empty() => self.is_open.set(false),
            CLOSE if is_shown => drop(self.choice.take()),
            SHOW => {
                self.is_open.set(true);
                seen();
            }
            SEEN => seen(),
            TICK | START | CLOSE => {}
            _ => return false,
        }
        gasho_plugin::invalidate(instance);
        true
    }
}

fn seen() {
    RUN.with(|r| {
        if let Some(run) = &mut *r.borrow_mut() {
            run.unseen = None;
        }
    });
    told::tell(WORK);
}

impl Choice {
    fn draw<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let what = format!(
            "選んだ Pull request ごとに、レビュー用の worktree を作ってセッションを起動し、「{}」を送ります。セッションは開かずに、1 件ずつ進めます。",
            self.template.name
        );
        let press = |name: &str| format!("{name} {}", self.id);
        let boxes = self.targets.iter().map(|i| {
            let pr = &i.pr;
            t.checkbox("pr", label(pr), self.picked.contains(&pr.url))
                .on_change(press(TICK))
                .key(&pr.url)
                .when(pr.draft, |b| b.hint("Draft"))
        });
        let list = t.scroll(t.column(boxes), Some(LIST_HEIGHT)).key("batch-list");
        let n = self.picked.len();
        t.dialog("まとめてレビューさせますか", [t.text(what).small(), list])
            .actions([
                t.button("やめる", press(CLOSE)),
                t.button(format!("{n} 件のレビューを始める"), press(START))
                    .primary()
                    .when(n == 0, NodeRef::disabled),
            ])
            .on_close(press(CLOSE))
            .key(press("batch-choice"))
    }
}

/// How high the pull requests of the dialog may be, in pixels.
const LIST_HEIGHT: u32 = 400;

impl Stage {
    fn icon(self) -> Icon {
        let (name, tone, label) = match self {
            Self::Waiting => ("clock", Tone::Neutral, "待っています"),
            Self::Working => ("circle-dashed", Tone::Neutral, "用意しています"),
            Self::Done => ("check", Tone::Success, "レビューを始めました"),
            Self::Skipped => ("ban", Tone::Neutral, "飛ばしました"),
            Self::Failed => ("circle-alert", Tone::Danger, "できませんでした"),
        };
        Icon::new(name).tone(tone).label(label)
    }
}

impl Run {
    fn draw<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let (heading, what) = if self.running {
            (
                "まとめてレビューさせています",
                "1 件ずつ、worktree を作ってセッションを起動し、指示を送っています。閉じても、ほかの画面に移っても続けます。フォルダーを信頼するかは、このページで聞きます。ほかの画面にいるあいだは、このページに戻るまで待ちます。",
            )
        } else {
            (
                "まとめてレビューさせました",
                "終わりました。始めたセッションは、ここかサイドバーから開けます。",
            )
        };
        let rows = self.steps.iter().map(|s| {
            let tone = match s.state {
                Stage::Failed => Tone::Danger,
                Stage::Done => Tone::Warning,
                _ => Tone::Neutral,
            };
            let open = s.session.as_ref().map(|id| {
                t.button("開く", Target::session(&self.machine, id))
                    .icon("external-link")
                    .ghost()
            });
            let works = (s.state == Stage::Working).then(|| t.spinner());
            let text = s.text.as_ref().map(|text| t.text(text).small().tone(tone));
            t.item(label(&s.pr))
                .wrap()
                .icon(s.state.icon())
                .children(text)
                .trailing(works.into_iter().chain(open))
                .key(&s.pr.url)
        });
        let list = t.scroll(t.rows(rows), Some(LIST_HEIGHT)).key("batch-list");
        t.dialog(heading, [t.text(what).small(), list])
            .actions([t.button("閉じる", CLOSE)])
            .on_close(CLOSE)
            .key("batch-run")
    }

    fn summary(&self) -> (String, NoticeTone) {
        let count = |state| self.steps.iter().filter(|s| s.state == state).count();
        let warned = self.steps.iter().filter(|s| s.warned).count();
        let (done, skipped, failed) = (count(Stage::Done), count(Stage::Skipped), count(Stage::Failed));
        let rest: Vec<String> = [
            (warned, "は送るときに注意が出ました"),
            (skipped, "は飛ばしました"),
            (failed, "はできませんでした"),
        ]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, what)| format!("{n} 件{what}"))
        .collect();
        let rest = if rest.is_empty() {
            String::new()
        } else {
            format!("（{}）", rest.join("、"))
        };
        let text = format!("{} 件のうち {done} 件でレビューを始めました{rest}。", self.steps.len());
        let tone = if failed > 0 || warned > 0 {
            NoticeTone::Error
        } else {
            NoticeTone::Info
        };
        (text, tone)
    }
}

/// Changes the step of a pull request.
fn change(url: &str, f: impl FnOnce(&mut Step)) {
    RUN.with(|r| {
        let mut r = r.borrow_mut();
        let step = r.as_mut().and_then(|r| r.steps.iter_mut().find(|s| s.pr.url == url));
        if let Some(step) = step {
            f(step);
        }
    });
    told::tell(WORK);
}

/// How one of them ended.
struct End {
    state: Stage,
    text: Option<String>,
    warned: bool,
    session: Option<String>,
}

impl End {
    fn new(state: Stage, text: impl Into<Option<String>>) -> Self {
        Self {
            state,
            text: text.into(),
            warned: false,
            session: None,
        }
    }
}

/// Starts the run of what was picked, asked in the page `instance`. Nothing while one is running.
fn start(instance: &str, choice: Choice) {
    if is_running() {
        return;
    }
    let Choice {
        machine,
        template,
        targets,
        picked,
        ..
    } = choice;
    let targets: Vec<Item> = targets.into_iter().filter(|i| picked.contains(&i.pr.url)).collect();
    if targets.is_empty() {
        return;
    }
    let step = |i: &Item| Step {
        pr: i.pr.clone(),
        state: Stage::Waiting,
        text: None,
        warned: false,
        session: None,
    };
    let run = Run {
        machine,
        steps: targets.iter().map(step).collect(),
        running: true,
        unseen: None,
    };
    RUN.with(|r| r.replace(Some(run)));
    // The buttons of all of them are off until each is done.
    let held: Vec<(Item, Option<Hold>)> = targets
        .into_iter()
        .map(|i| {
            let hold = Hold::take(&i.pr.url);
            (i, hold)
        })
        .collect();
    let instance = instance.to_owned();
    gasho_plugin::spawn(async move {
        let mut trusting = Trusting {
            quietly: false,
            note: Some(TRUST_NOTE),
        };
        for (item, hold) in held {
            let url = item.pr.url.clone();
            change(&url, |s| s.state = Stage::Working);
            let end = match (hold, item.spots.into_iter().next()) {
                (Some(hold), Some(spot)) => {
                    let job = Job {
                        instance: instance.clone(),
                        pr: item.pr,
                        spot,
                    };
                    one(&job, &hold, &template, &mut trusting).await
                }
                _ => End::new(
                    Stage::Skipped,
                    "ほかのボタンの操作の途中だったので、飛ばしました。".to_owned(),
                ),
            };
            change(&url, |s| {
                s.state = end.state;
                s.text = end.text;
                s.warned = end.warned;
                s.session = end.session;
            });
        }
        ended();
    });
}

async fn one(job: &Job, hold: &Hold, template: &Template, trusting: &mut Trusting) -> End {
    hold.say(format!("#{} のレビューを用意しています…", job.pr.number));
    let made = match job.create().await {
        Ok(made) => made,
        Err(why) => return End::new(Stage::Failed, why),
    };
    if !made.created {
        let text = format!(
            "worktree（{}）がもうあるので、作りませんでした。",
            folder_name(&made.path)
        );
        return End::new(Stage::Skipped, text);
    }
    // How it was made otherwise than usual goes after the rest, as "worktree を作る" says it.
    let said = |texts: Vec<Option<String>>| {
        let texts: Vec<String> = texts.into_iter().chain([made.note.clone()]).flatten().collect();
        (!texts.is_empty()).then(|| texts.join(" "))
    };
    let started = match job.start(hold, &made.path, *trusting, None).await {
        Ok(started) => started,
        Err(why) => {
            let why = match why {
                NotStarted::Failed(why) => why,
                NotStarted::Fork => job.not_started(&made.path),
                NotStarted::Trust => {
                    "フォルダーを信頼しなかったので、セッションを起動しませんでした（worktree は作りました）。".into()
                }
            };
            return End::new(Stage::Failed, said(vec![Some(why)]));
        }
    };
    trusting.quietly |= started.trusted;
    let end = match job.send_review(&started.id, template).await {
        Ok(sent) => {
            mark_asked(&job.pr, Underway::Review, gasho_plugin::time::now());
            End {
                warned: sent.warning.is_some(),
                ..End::new(Stage::Done, said(vec![started.warning, sent.warning]))
            }
        }
        Err(why) => {
            let why = format!(
                "セッションは起動しましたが、「{}」を送れませんでした：{why}",
                template.name
            );
            End::new(Stage::Failed, said(vec![Some(why)]))
        }
    };
    End {
        session: Some(started.id),
        ..end
    }
}

/// Tells how the run went, on the pages open now; with none open, the next one says so.
fn ended() {
    let said = RUN.with(|r| {
        let mut r = r.borrow_mut();
        let run = r.as_mut()?;
        run.running = false;
        Some(run.summary())
    });
    if let Some((text, tone)) = said {
        let notice = Notice::default().tone(tone).action("結果を見る", SHOW);
        if !told::notify_pages(&text, &notice) {
            RUN.with(|r| {
                if let Some(run) = &mut *r.borrow_mut() {
                    run.unseen = Some((text, tone));
                }
            });
        }
    }
    told::tell(WORK);
}
