// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The buttons of a pull request, on its row and in its panel (what they do is in actions.rs). One for each working
//! server it is on: a menu of them when there are several.

use gasho_plugin::js;
use gasho_plugin::text::js_head;
use gasho_plugin::tree::{Align, Gap, MenuEntry, MenuItem, MenuText, NodeRef, Press, Target, Tone, Tree};
use gasho_plugin::view::Session;

use crate::hub::actions::{ASK, CANNOT_LAUNCH, CREATE, NEW, OPEN, REMOVE, REVIEW, sessions_in};
use crate::hub::at_work;
use crate::hub::listing::{Item, Pr, Spot, State};
use crate::hub::progress::AskKind;
use crate::hub::servers::Servers;
use crate::hub::templates::{self, Template};
use crate::hub::work::{Underway, Work};

/// How much of a template shows under its name in a menu, in characters.
const HINT: usize = 80;

/// The buttons of one pull request.
pub struct Buttons<'a> {
    pub item: &'a Item,
    pub work: &'a Work,
    pub servers: &'a Servers,
    /// Those of every working server.
    pub sessions: &'a [Session],
    pub templates: &'a templates::Read,
}

/// A template in a menu.
pub fn template_item(t: &Template, action: String) -> MenuItem {
    let first = t.body.lines().map(js::trim).find(|l| !l.is_empty()).unwrap_or_default();
    MenuItem::new(&t.name, action).hint(js_head(first, HINT))
}

/// A button that does something on one working server.
struct Doing<'t> {
    label: &'t str,
    icon: &'t str,
    primary: bool,
    /// Why it cannot be pressed anywhere.
    blocked: Option<&'t str>,
}

fn is_placed(s: &Spot) -> bool {
    s.place.worktree.as_ref().is_some_and(|w| !w.missing)
}

impl Buttons<'_> {
    fn pr(&self) -> &Pr {
        &self.item.pr
    }

    fn is_off(&self) -> bool {
        at_work::doing(&self.pr().url).is_some()
    }

    /// The spots with a worktree that is there.
    fn placed(&self) -> Vec<&Spot> {
        self.item.spots.iter().filter(|s| is_placed(s)).collect()
    }

    fn action(&self, name: &str, spot: &Spot, more: &str) -> String {
        format!("{name} {} {} {more}", self.pr().url, spot.machine)
    }

    fn can_launch(&self, spot: &Spot) -> bool {
        self.servers.can_launch(&spot.machine)
    }

    fn last_used(&self, spot: &Spot) -> Option<&Session> {
        let dir = &spot.place.worktree.as_ref()?.path;
        sessions_in(self.sessions, &spot.machine, dir).first().copied()
    }

    /// A worktree with no Gasho session is of use only where Gasho can start one.
    fn can_open(&self, spot: &Spot) -> bool {
        self.can_launch(spot) || self.last_used(spot).is_some()
    }

    /// Those of a row. `fresh`: "新たにセッションを作成する" in place of "開く".
    pub fn of_row<'t>(&self, t: &'t Tree, fresh: bool) -> Vec<NodeRef<'t>> {
        let placed = self.placed();
        let mut out = Vec::new();
        if placed.is_empty() {
            out.push(self.create(t));
        } else {
            out.extend(self.ask(t));
            out.push(if fresh {
                let doing = Doing::new("新たにセッションを作成する", "square-plus");
                self.at_spots(t, doing, &placed, |s| {
                    (self.can_launch(s), self.action(NEW, s, "").into())
                })
            } else {
                self.at_spots(t, Doing::new("開く", "folder-open"), &placed, |s| {
                    let press: Press = match self.last_used(s) {
                        Some(x) => Target::session(&x.machine, &x.id).into(),
                        None => self.action(OPEN, s, "").into(),
                    };
                    (self.can_open(s), press)
                })
            });
            out.extend(self.review(t));
        }
        // Those made for the review, and one of any name that a merge asked to clean up.
        let made = |s: &&Spot| {
            let p = &s.place;
            p.worktree.as_ref().is_some_and(|w| w.review || p.cleanup.is_some())
        };
        let review: Vec<&Spot> = self.item.spots.iter().filter(made).collect();
        if !review.is_empty() {
            out.push(self.at_spots(t, Doing::new("片付ける", "trash-2"), &review, |s| {
                (true, self.action(REMOVE, s, "").into())
            }));
        }
        out
    }

    /// Those of the panel, which ask an Agent for something.
    pub fn of_panel<'t>(&self, t: &'t Tree) -> Vec<NodeRef<'t>> {
        if self.placed().is_empty() {
            return Vec::new();
        }
        self.ask(t).into_iter().chain(self.review(t)).collect()
    }

    /// What is being done to it since a button was pressed.
    pub fn doing<'t>(&self, t: &'t Tree) -> Option<NodeRef<'t>> {
        let text = at_work::doing(&self.pr().url).filter(|text| !text.is_empty())?;
        Some(
            t.row([t.spinner(), t.text(text).small()])
                .gap(Gap::Small)
                .align(Align::Center),
        )
    }

    /// "レビューする" is there for it: my own open one with a worktree, with a template to send.
    fn can_review(&self) -> bool {
        let pr = self.pr();
        pr.own && pr.state == State::Open && !self.placed().is_empty() && !self.templates.templates.is_empty()
    }

    fn create<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let spots: Vec<&Spot> = self.item.spots.iter().collect();
        let several = spots.len() > 1;
        self.template_menu(t, "worktree を作る", "folder-git-2", CREATE, &spots, |name| {
            if several {
                format!("{name} に作り、送る指示")
            } else {
                "作ってセッションを起動し、送る指示".into()
            }
        })
    }

    /// "レビューする" on my own open pull request with a worktree (the one I made it in): a new session in it gets the
    /// template. Not there while something goes on in the worktree, nor while the verdict calls for "修正してもらう": the
    /// review to act on is there already.
    fn review<'t>(&self, t: &'t Tree) -> Option<NodeRef<'t>> {
        let asks_to_fix = self.work.ask.is_some_and(|a| a.kind == AskKind::Fix);
        if !self.can_review() || self.work.shown.is_some() || asks_to_fix {
            return None;
        }
        let spots = self.placed();
        let several = spots.len() > 1;
        Some(
            self.template_menu(t, "レビューする", "scan-search", REVIEW, &spots, |name| {
                if several {
                    format!("{name} の worktree で新しいセッションを起動し、送る指示")
                } else {
                    "worktree で新しいセッションを起動し、送る指示".into()
                }
            }),
        )
    }

    /// "マージしてもらう", "差し戻す" or "修正してもらう", as the verdict calls for; while a session works in the worktree, what
    /// it does, in place of the buttons that ask an Agent for something: what they send would come on top of that work.
    fn ask<'t>(&self, t: &'t Tree) -> Option<NodeRef<'t>> {
        if let Some(shown) = self.work.shown
            && (self.work.ask.is_some() || self.can_review())
        {
            return Some(running(t, shown, self.work.going.is_some()));
        }
        let ask = self.work.ask?;
        let icon = match ask.kind {
            AskKind::Merge => "git-merge",
            AskKind::SendBack => "undo-2",
            AskKind::Fix => "wrench",
        };
        let doing = Doing {
            primary: true,
            blocked: ask.blocked,
            ..Doing::new(ask.kind.label(), icon)
        };
        Some(self.at_spots(t, doing, &self.placed(), |s| {
            (self.can_open(s), self.action(ASK, s, ask.kind.id()).into())
        }))
    }

    /// A button for one working server, or a menu of them. `press`: whether it can be pressed there, and what it does.
    fn at_spots<'t>(
        &self,
        t: &'t Tree,
        doing: Doing,
        spots: &[&Spot],
        press: impl Fn(&Spot) -> (bool, Press),
    ) -> NodeRef<'t> {
        let is_off = self.is_off() || doing.blocked.is_some();
        let button = if let [only] = spots {
            let (usable, press) = press(only);
            let why = doing.blocked.or((!usable).then_some(CANNOT_LAUNCH));
            t.button(doing.label, press)
                .when(is_off || !usable, NodeRef::disabled)
                .when_some(why, |b, why| b.tooltip(why))
        } else {
            let entries = spots.iter().map(|s| {
                let (usable, press) = press(s);
                let item = MenuItem::new(self.servers.name_of(&s.machine), press);
                if usable {
                    item
                } else {
                    item.disabled().hint(CANNOT_LAUNCH)
                }
            });
            t.menu(doing.label, entries)
                .when(is_off, NodeRef::disabled)
                .when_some(doing.blocked, |b, why| b.tooltip(why))
        };
        button.icon(doing.icon).when(doing.primary, NodeRef::primary)
    }

    /// A menu of the templates to send to a session started on each of `spots`: for `CREATE`, "何も送らない" first.
    fn template_menu<'t>(
        &self,
        t: &'t Tree,
        label: &str,
        icon: &str,
        action: &str,
        spots: &[&Spot],
        heading: impl Fn(&str) -> String,
    ) -> NodeRef<'t> {
        let mut entries: Vec<MenuEntry> = Vec::new();
        if let Some(problem) = &self.templates.problem {
            entries.push(MenuText::new(problem).tone(Tone::Warning).into());
        }
        for (i, s) in spots.iter().enumerate() {
            if i > 0 {
                entries.push(MenuEntry::Divider);
            }
            entries.push(MenuEntry::Heading(heading(self.servers.name_of(&s.machine))));
            let usable = self.can_launch(s);
            if !usable {
                entries.push(MenuText::new(CANNOT_LAUNCH).tone(Tone::Warning).into());
            }
            let nothing = (action == CREATE).then(|| MenuItem::new("何も送らない", self.action(action, s, "")));
            let all = self.templates.templates.iter();
            let each = all.map(|x| template_item(x, self.action(action, s, &x.name)));
            entries.extend(
                nothing
                    .into_iter()
                    .chain(each)
                    .map(|item| if usable { item } else { item.disabled() }.into()),
            );
        }
        t.menu(label, entries)
            .icon(icon)
            .primary()
            .when(self.is_off() || spots.is_empty(), NodeRef::disabled)
    }
}

impl<'t> Doing<'t> {
    fn new(label: &'t str, icon: &'t str) -> Self {
        Self {
            label,
            icon,
            primary: false,
            blocked: None,
        }
    }
}

/// What shows in place of the buttons that ask an Agent for something. `is_going`: not only until GitHub is read again.
fn running(t: &Tree, shown: Underway, is_going: bool) -> NodeRef<'_> {
    let (text, hint) = match shown {
        Underway::Asked(AskKind::Merge) => (
            "マージしてもらっています",
            "「マージしてもらう」を頼み、worktree のセッションが作業しています",
        ),
        Underway::Asked(AskKind::SendBack) => (
            "差し戻してもらっています",
            "「差し戻す」を頼み、worktree のセッションが作業しています",
        ),
        Underway::Asked(AskKind::Fix) => (
            "修正してもらっています",
            "「修正してもらう」を頼み、worktree のセッションが作業しています",
        ),
        Underway::Review => (
            "レビューしてもらっています",
            "worktree のセッションがレビューしています。終わると、結果に合うボタンが出ます",
        ),
        Underway::Session => (
            "セッションが作業しています",
            "worktree のセッションの作業が終わると、ボタンが出ます",
        ),
    };
    let hint = if is_going {
        hint
    } else {
        "セッションの作業が終わったので、Pull request の状態を GitHub から読み直しています"
    };
    t.row([t.spinner(), t.badge(text).tooltip(hint)])
        .gap(Gap::Small)
        .align(Align::Center)
}
