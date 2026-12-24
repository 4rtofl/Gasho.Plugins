// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What is done with the item as a whole, beside its state: closing it, opening it again, making a pull request a draft
//! or ready, locking the conversation, pinning an issue, moving it to another repository, and making the pull request
//! that reverts a merged one.

use gasho_plugin::gh::{CloseReason, State, parts};
use gasho_plugin::tree::{
    ButtonStyle, MenuEntry, MenuItem, MenuText, NodeRef, PickerOption, Submit, Target, Tone, Tree,
};
use serde_json::{Value, json};

use super::change::{Change, Made, Op};
use super::look::Scope;
use super::model::{Item, Lock, LockReason};
use super::search;
use crate::gh::Kind;

pub const CLOSE: &str = "close";
/// How an issue is closed follows.
pub const REASON: &str = "close-as";
pub const REOPEN: &str = "reopen";
pub const READY: &str = "ready";
pub const DRAFT: &str = "draft";
/// Why follows, when it is said.
pub const LOCK: &str = "lock";
pub const UNLOCK: &str = "unlock";
pub const PIN: &str = "pin";
pub const UNPIN: &str = "unpin";
/// The repository to move it to is picked, and then said again.
pub const MOVE_TO: &str = "move-to";
pub const MOVE: &str = "move";
pub const STAY: &str = "stay";
pub const REVERT: &str = "revert";
/// A button that only closes what it is in.
pub const NOTHING: &str = "nothing";

const REASONS: [(CloseReason, &str, &str); 2] = [
    (CloseReason::Completed, "完了として閉じる", "済んだ・直した・解決した"),
    (
        CloseReason::NotPlanned,
        "対応しないとして閉じる",
        "直さない・再現しない・古くなった",
    ),
];

/// As the operation "state" takes it.
fn reason_name(reason: CloseReason) -> &'static str {
    match reason {
        CloseReason::Completed => "completed",
        CloseReason::NotPlanned => "not_planned",
        CloseReason::Duplicate => "duplicate",
    }
}

pub fn reason_of(name: &str) -> Option<CloseReason> {
    let mut all = REASONS.iter().map(|(reason, ..)| *reason);
    all.find(|r| reason_name(*r) == name)
}

impl LockReason {
    const ALL: [Self; 4] = [Self::OffTopic, Self::TooHeated, Self::Resolved, Self::Spam];

    fn words(self) -> &'static str {
        match self {
            Self::OffTopic => "話題から外れている",
            Self::TooHeated => "白熱しすぎている",
            Self::Resolved => "解決した",
            Self::Spam => "スパム",
        }
    }

    /// As the operation "lock" takes it.
    fn name(self) -> &'static str {
        match self {
            Self::OffTopic => "off_topic",
            Self::TooHeated => "too_heated",
            Self::Resolved => "resolved",
            Self::Spam => "spam",
        }
    }
}

/// The buttons beside the state.
pub fn actions<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> Vec<NodeRef<'t>> {
    let mut all = Vec::new();
    let is_issue = item.kind == Kind::Issues;
    match item.state {
        State::Open if is_issue => {
            let (label, icon) = match s.looks.reason {
                CloseReason::NotPlanned => ("Issue を閉じる（対応しない）", "circle-slash"),
                _ => ("Issue を閉じる", "circle-check"),
            };
            all.push(s.does(t, label, "閉じています…", CLOSE, CLOSE).icon(icon));
            let reason = |(reason, label, hint): (CloseReason, &str, &str)| {
                MenuItem::new(label, s.to(format!("{REASON}:{}", reason_name(reason))))
                    .icon(parts::issue(State::Closed, Some(reason)).icon)
                    .hint(hint)
                    .checked(reason == s.looks.reason)
            };
            let menu = t.menu("", REASONS.map(reason)).icon("chevron-down");
            let menu = menu.tooltip("Issue の閉じ方を選ぶ");
            all.push(menu.when(s.waits(), NodeRef::disabled));
        }
        State::Open => {
            all.push(match item.draft {
                true => s.does(t, "Ready for review にする", "変えています…", READY, READY),
                false => s.does(t, "Draft に戻す", "変えています…", DRAFT, DRAFT),
            });
            let close = s.does(t, "Pull request を閉じる", "閉じています…", CLOSE, CLOSE);
            all.push(close.icon("git-pull-request-closed"));
        }
        State::Closed => {
            let (label, icon) = match item.kind {
                Kind::Issues => ("Issue を開き直す", "circle-dot"),
                Kind::Pulls => ("Pull request を開き直す", "git-pull-request"),
            };
            all.push(s.does(t, label, "開き直しています…", REOPEN, REOPEN).icon(icon));
        }
        State::Merged => {}
    }
    all.extend(lock(t, s));
    if is_issue {
        all.extend(pin(t, s, item));
        all.push(move_to(t, s));
    } else if item.state == State::Merged {
        all.push(revert(t, s));
    }
    all
}

fn lock<'t>(t: &'t Tree, s: &Scope<'_>) -> Vec<NodeRef<'t>> {
    let read = &s.page.locked;
    let Some(locked) = read.value.as_deref() else {
        let error = read.error.as_ref();
        let words = error.map(|e| t.badge("ロックの状態を読めませんでした").tooltip(e));
        return words.into_iter().collect();
    };
    if locked.locked {
        let reason = locked.reason.map(|r| format!("（{}）", r.words()));
        let badge = t
            .badge(format!("ロック中{}", reason.unwrap_or_default()))
            .tone(Tone::Warning);
        let unlock = s.does(t, "ロックを外す", "外しています…", UNLOCK, UNLOCK);
        return vec![badge.icon("lock"), unlock.icon("lock-open").ghost()];
    }
    let says = MenuText::new("ロックすると、書き込みの権限がある人だけがコメントできます。理由を選んでください。");
    let reasons = LockReason::ALL.map(|r| MenuItem::new(r.words(), s.to(format!("{LOCK}:{}", r.name()))));
    let entries: Vec<MenuEntry> = [says.into(), MenuItem::new("理由を付けない", s.to(LOCK)).into()]
        .into_iter()
        .chain(reasons.map(MenuEntry::from))
        .collect();
    let label = s.or_doing("会話をロックする", "ロックしています…", LOCK);
    let menu = t.menu(label, entries).icon("lock").ghost();
    vec![menu.when(s.waits(), NodeRef::disabled)]
}

fn pin<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> Vec<NodeRef<'t>> {
    if item.pinned {
        let unpin = s.does(t, "ピン留めを外す", "外しています…", UNPIN, UNPIN);
        return vec![t.badge("ピン留め中").icon("pin"), unpin.icon("pin-off").ghost()];
    }
    let pin = s.does(t, "ピン留めする", "ピン留めしています…", PIN, PIN);
    vec![
        pin.icon("pin")
            .ghost()
            .tooltip("repo の Issue の一覧の上に出す（3 件まで）"),
    ]
}

fn move_to<'t>(t: &'t Tree, s: &Scope<'_>) -> NodeRef<'t> {
    const NAME: &str = "別の repo に移す";
    if let Some(to) = &s.looks.moving {
        let words = format!(
            "{} を {to} に移します。移した先では番号が変わり、元に戻すにはもう一度移します（番号はまた変わります）。",
            s.id()
        );
        let actions = [t.button("移す", s.to(MOVE)).primary(), t.button("戻る", s.to(STAY))];
        return t.dialog(NAME, [t.text(words)]).actions(actions).on_close(s.to(STAY));
    }
    let read = &s.page.targets;
    let targets = read.value.iter().flat_map(|all| all.iter());
    let mut options: Vec<PickerOption> = targets.map(|repo| PickerOption::new(repo, repo)).collect();
    if read.value.as_ref().is_some_and(|all| all.is_empty()) {
        let why = "同じ owner で、Issue があり、書き込める repo だけに移せます";
        options.push(PickerOption::new("", "移せる repo がありません").hint(why).disabled());
    }
    let label = s.or_doing(NAME, "移しています…", MOVE);
    let picker = t
        .picker(label, s.to(MOVE_TO), options)
        .icon("arrow-right")
        .ghost()
        .placeholder("名前で探す")
        .on_open(s.to(search::List::Targets.on_open()))
        .when(s.waits(), NodeRef::disabled);
    search::of_read(picker, read)
}

fn revert<'t>(t: &'t Tree, s: &Scope<'_>) -> NodeRef<'t> {
    let label = s.or_doing("Revert する Pull request を作る", "作っています…", REVERT);
    let words = format!(
        "{} の変更を元に戻すコミットを新しいブランチに作り、その Pull request を開きます（GitHub の Revert ボタンと同じ）。",
        s.id()
    );
    let submits = [
        Submit::new("作る", s.to(REVERT)),
        Submit::new("やめる", s.to(NOTHING)).style(ButtonStyle::Secondary),
    ];
    let form = t.form(
        [t.checkbox("draft", "Draft で作る", false).key("revert-draft")],
        submits,
    );
    t.popover(label, [t.text(words), form])
        .icon("rotate-ccw")
        .ghost()
        .when(s.waits(), NodeRef::disabled)
}

/// Where what was made of it is, under the buttons.
pub fn made<'t>(t: &'t Tree, s: &Scope<'_>) -> Option<NodeRef<'t>> {
    let id = s.id();
    let on_github = |url: &Option<String>, label: &str| {
        let url = url.as_ref().map(|url| t.button(label, Target::url(url)));
        url.map(|button| button.icon("external-link"))
    };
    Some(match s.doing.made()? {
        Made::Moved(to, at) => {
            let number = at.number.map(|n| format!("（移した先の番号は #{n}）"));
            let number = number.unwrap_or_default();
            let words = format!("{id} を {to} に移しました{number}。この画面の番号では、もう読めません。");
            t.callout(Tone::Neutral, words, on_github(&at.url, "GitHub で開く"))
        }
        Made::Reverted(at) => {
            let number = at.number.unwrap_or_default();
            let words = format!("{id} を Revert する Pull request #{number} を作りました。");
            let here = s.place.home.target(s.repo(), Some(Kind::Pulls), number);
            let open = t.button(format!("#{number} を開く"), here);
            let github = on_github(&at.url, "GitHub").map(NodeRef::ghost);
            t.callout(Tone::Neutral, words, [open].into_iter().chain(github))
        }
    })
}

/// None: `action` is none of these, or cannot be done now.
pub fn change(s: &Scope<'_>, item: &Item, action: &str, arg: &str) -> Option<Change> {
    let id = s.id();
    let op = |name: &'static str, params: Value, summary: &str| Op::new(name, params, format!("{id} {summary}"));
    let ready = |ready: bool| match ready {
        true => op("ready", json!({ "ready": true }), "を Ready for review にする"),
        false => op("ready", json!({ "ready": false }), "を Draft に戻す"),
    };
    let reopen = || op("state", json!({ "action": "reopen" }), "を開き直す");
    let lock = |reason: Option<LockReason>, summary: &str| {
        let mut params = json!({ "lock": true });
        if let Some(reason) = reason {
            params["reason"] = reason.name().into();
        }
        op("lock", params, summary)
    };
    let unlock = || op("lock", json!({ "lock": false }), "の会話のロックを外す");
    let pin = || op("pin", json!({ "pin": true }), "をピン留めする");
    let unpin = || op("pin", json!({ "pin": false }), "のピン留めを外す");
    Some(match action {
        CLOSE if item.kind == Kind::Issues => {
            let reason = s.looks.reason;
            let words = match reason {
                CloseReason::NotPlanned => "対応しない",
                _ => "完了",
            };
            let params = json!({ "action": "close", "reason": reason_name(reason) });
            let close = op("state", params, &format!("を閉じる（{words}）"));
            Change::new(CLOSE, close, format!("閉じました（{words}）")).undo(reopen())
        }
        CLOSE => {
            let close = op("state", json!({ "action": "close" }), "を閉じる");
            Change::new(CLOSE, close, "閉じました").undo(reopen())
        }
        REOPEN => {
            let change = Change::new(REOPEN, reopen(), "開き直しました");
            let mut params = json!({ "action": "close" });
            if item.kind == Kind::Issues {
                params["reason"] = reason_name(item.state_reason.unwrap_or(CloseReason::Completed)).into();
            }
            match item.state_reason {
                // gh closes an issue as done or as not planned only: a duplicate is closed again on GitHub.
                Some(CloseReason::Duplicate) => change,
                _ => change.undo(op("state", params, "を閉じる")),
            }
        }
        READY => Change::new(READY, ready(true), "Ready for review にしました").undo(ready(false)),
        DRAFT => Change::new(DRAFT, ready(false), "Draft に戻しました").undo(ready(true)),
        LOCK => {
            let reason = LockReason::ALL.into_iter().find(|r| r.name() == arg);
            let words = reason.map(|r| format!("（{}）", r.words())).unwrap_or_default();
            let lock = lock(reason, &format!("の会話をロックする{words}"));
            Change::new(LOCK, lock, "会話をロックしました").undo(unlock())
        }
        UNLOCK => {
            let now: &Lock = s.page.locked.value.as_deref()?;
            let back = lock(now.reason, "の会話をロックし直す");
            Change::new(UNLOCK, unlock(), "会話のロックを外しました").undo(back)
        }
        PIN => Change::new(PIN, pin(), "ピン留めしました").undo(unpin()),
        UNPIN => Change::new(UNPIN, unpin(), "ピン留めを外しました").undo(pin()),
        _ => return None,
    })
}

/// Moves the issue to the repository `to`.
pub fn moves(s: &Scope<'_>, to: &str) -> Change {
    let op = Op::new("transfer", json!({ "to": to }), format!("{} を {to} に移す", s.id()));
    Change::new(MOVE, op, format!("{to} に移しました"))
}

/// Makes the pull request that reverts it.
pub fn reverts(s: &Scope<'_>, draft: bool) -> Op {
    let summary = format!("{} を Revert する Pull request を作る", s.id());
    Op::new("revert", json!({ "draft": draft }), summary)
}
