// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! One meeting: how it stands, its log and its minutes, and what the person says in it.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::daemons::{self, CallOptions, WorkingServer};
use gasho_plugin::js::trim;
use gasho_plugin::reads::{Reads, Watch};
use gasho_plugin::text::from_json;
use gasho_plugin::tree::{
    Align, Confirmation, EventValue, FieldValue, Gap, HeaderRef, NodeRef, Press, Submit, SubmitOn, TimeFormat, Tone,
    Tree, UiEvent,
};
use gasho_plugin::view::Context;
use serde::Deserialize;
use serde_json::{Value, json};

use super::hands::{Seated, tell_hand};
use super::meetings::{LISTS, MeetingRef};
use super::new_meeting::LOOKS;
use super::servers;
use crate::types::*;

/// How often a meeting is read again while it is seen: the daemon part tells of no changes.
const EVERY: Duration = Duration::from_millis(1_500);
/// Once it is finished.
const EVERY_FINISHED: Duration = Duration::from_secs(8);

/// How many entries of the log show at first, and how many more each time.
const ENTRIES: usize = 100;
/// The host shows no tree of more than 10,000 nodes or 4 MiB: the oldest entries are left out before.
const MOST_NODES: usize = 9_000;
const MOST_TEXT: usize = 2 << 20;

gasho_plugin::part_static! {
    static MEETINGS: Reads<MeetingRef, Told> = Reads::new(read)
        .every(|_, m| Some(if m.is_some_and(|m| m.status == Status::Finished) { EVERY_FINISHED } else { EVERY }))
        .keep(4);
}

/// What the daemon part tells of a meeting.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Told {
    topic: String,
    repository: Option<String>,
    participants: Vec<Participant>,
    status: Status,
    phase: Phase,
    duration_minutes: i64,
    elapsed_ms: i64,
    running_since: Option<i64>,
    ai_turn_count: i64,
    max_turns: i64,
    manual_paused: bool,
    hand_raised: Option<HandRaised>,
    system_paused_reason: Option<SystemPause>,
    paused: bool,
    speaking_participant_ids: Vec<String>,
    generating_minutes: bool,
    minutes: Option<String>,
    minutes_error: Option<String>,
    last_seq: i64,
    /// Those after the one that was asked for, in an answer; all of them, as it is kept.
    entries: Vec<Entry>,
}

impl Told {
    /// The person can speak, and the meeting be paused.
    pub fn goes_on(&self) -> bool {
        matches!(self.status, Status::Opening | Status::Discussing | Status::Closing)
    }

    fn can_wrap_up(&self) -> bool {
        matches!(self.status, Status::Opening | Status::Discussing)
    }

    /// It stands still, or will once those that speak now are done.
    fn is_paused(&self) -> bool {
        self.manual_paused || self.paused
    }

    fn participant(&self, id: &str) -> Option<&Participant> {
        self.participants.iter().find(|p| p.id == id)
    }
}

async fn read(at: MeetingRef, _fresh: bool) -> Result<Told, PluginError> {
    let before = MEETINGS.with(|m| m.latest(&at).value);
    let after = before.as_ref().map_or(0, |b| b.last_seq);
    let get = |after: i64| json!({ "id": at.id, "afterSeq": after });
    let mut told = tell(&at, "get", get(after), None).await?;
    if told.last_seq < after {
        // Its file is an older one than what was read: from the start again.
        return tell(&at, "get", get(0), None).await;
    }
    if let Some(before) = before.filter(|_| after > 0) {
        let new = std::mem::replace(&mut told.entries, before.entries.clone());
        told.entries.extend(new.into_iter().filter(|e| e.seq > after));
    }
    Ok(told)
}

/// Calls a method that answers with the meeting.
pub async fn tell(at: &MeetingRef, method: &str, params: Value, summary: Option<&str>) -> Result<Told, PluginError> {
    let options = CallOptions {
        summary: summary.map(str::to_owned),
        timeout: None,
    };
    let answer = daemons::call_with(&at.machine, method, &params.to_string(), options).await?;
    from_json(&answer).map_err(|e| PluginError::internal(format!("{method} on {}: {e}", at.machine)))
}

/// What was read of a meeting, also while its working server is offline.
pub fn told_of(at: &MeetingRef) -> Option<Rc<Told>> {
    MEETINGS.with(|m| m.latest(at).value)
}

/// Shows what a method answered.
pub fn take(at: &MeetingRef, told: Told) {
    MEETINGS.with(|m| m.edit(at, |kept| *kept = told));
    LISTS.with(|l| l.reload(&at.machine));
}

/// The meeting that the name of an action has after what it does: a press on what was shown of one does nothing to
/// another, though the page shows that by then.
pub fn named_in(action: &str) -> Option<(&str, MeetingRef)> {
    let (what, of) = action.split_once(' ')?;
    let (machine, id) = of.rsplit_once('/')?;
    let (machine, id) = (machine.into(), id.into());
    Some((what, MeetingRef { machine, id }))
}

/// What the page has to do after what the person did.
#[derive(PartialEq)]
pub enum After {
    Stays,
    Removed,
}

pub struct Room {
    pub at: MeetingRef,
    instance: String,
    meeting: Watch<MeetingRef, Told>,
    seat: Seated,
    /// There is something in the field; not told yet: only a draft from before.
    is_written: Cell<Option<bool>>,
    /// The first entry shown, by its place in the log.
    from: Cell<Option<usize>>,
    /// How often something was sent: the log then shows its end.
    sent: Cell<u32>,
    /// The method that was called and has not answered.
    doing: Cell<Option<&'static str>>,
}

impl Room {
    pub fn new(instance: &str, context: &Context, at: MeetingRef) -> Self {
        Self {
            meeting: MEETINGS.with(|m| m.watch(instance, context, None)),
            instance: instance.into(),
            seat: Seated::new(at.clone()),
            at,
            is_written: Cell::new(None),
            from: Cell::new(None),
            sent: Cell::new(0),
            doing: Cell::new(None),
        }
    }

    /// It is read while its working server answers.
    pub fn look(&self, context: &Context, server: Option<&WorkingServer>) {
        let is_ready = server.is_some_and(servers::is_ready);
        self.meeting.update(context, is_ready.then(|| self.at.clone()));
        let context = context.get();
        let is_back = self.seat.sees(context.app.visible);
        if is_back && self.is_written(&context.drafts) && self.told().is_some_and(|m| m.goes_on()) {
            self.seat.raise(HandSource::Typing);
            let at = self.at.clone();
            gasho_plugin::spawn(async move {
                if let Ok(told) = tell_hand(&at, true, HandSource::Typing, None).await {
                    take(&at, told);
                }
            });
        }
    }

    fn told(&self) -> Option<Rc<Told>> {
        told_of(&self.at)
    }

    /// `drafts`: the fields the device has a draft of.
    fn is_written(&self, drafts: &[String]) -> bool {
        self.is_written.get().unwrap_or_else(|| drafts.contains(&self.draft()))
    }

    fn action(&self, what: &str) -> String {
        format!("{what} {}/{}", self.at.machine, self.at.id)
    }

    /// The key of the field: what is written stays on the device under it.
    fn draft(&self) -> String {
        self.action("say")
    }

    // ---- what it shows ----

    pub fn header<'t>(&self, t: &'t Tree, head: HeaderRef<'t>, is_online: bool) -> HeaderRef<'t> {
        let Some(m) = self.told() else { return head };
        let is_off = !is_online || self.doing.get().is_some();
        let mut actions = Vec::new();
        if m.goes_on() {
            actions.push(self.pause_button(t, &m, is_off));
        }
        if m.can_wrap_up() {
            actions.push(self.wrap_up_button(t, is_off));
        }
        actions.push(
            t.button("", self.action("remove"))
                .icon("trash-2")
                .ghost()
                .tooltip("会議を削除")
                .confirm(Confirmation::new("会議を削除しますか？").button("削除する"))
                .key("remove")
                .when(is_off, NodeRef::disabled)
                .when(self.doing.get() == Some("remove"), NodeRef::busy),
        );
        head.actions(actions)
    }

    fn pause_button<'t>(&self, t: &'t Tree, m: &Told, is_off: bool) -> NodeRef<'t> {
        let (label, action, icon) = match m.is_paused() {
            true => ("再開", "resume", "play"),
            false => ("一時停止", "pause", "pause"),
        };
        let is_doing = matches!(self.doing.get(), Some("resume" | "pause"));
        t.button(label, self.action(action))
            .icon(icon)
            .key("pause")
            .when(is_off, NodeRef::disabled)
            .when(is_doing, NodeRef::busy)
    }

    fn wrap_up_button<'t>(&self, t: &'t Tree, is_off: bool) -> NodeRef<'t> {
        t.button("まとめに入る", self.action("wrapUp"))
            .icon("flag")
            .confirm(Confirmation::new("議論を終えてまとめに進みますか？").button("まとめに進む"))
            .key("wrap-up")
            .when(is_off, NodeRef::disabled)
            .when(self.doing.get() == Some("wrapUp"), NodeRef::busy)
    }

    fn rejoin_button<'t>(&self, t: &'t Tree, label: String, p: &Participant, is_off: bool) -> NodeRef<'t> {
        t.button(label, self.action("rejoin"))
            .key(format!("rejoin {}", p.id))
            .when(is_off, NodeRef::disabled)
    }

    /// `drafts`: the fields the device has a draft of.
    pub fn render<'t>(&self, t: &'t Tree, server: &WorkingServer, drafts: &[String]) -> NodeRef<'t> {
        let Some(m) = self.told() else {
            let Some(error) = self.meeting.latest().error else {
                return t.text("読み込み中…").muted();
            };
            return t.column([
                t.text(error).tone(Tone::Danger).selectable(),
                t.button("読み込み直す", "reload").key("reload"),
            ]);
        };
        let is_off = !server.online || self.doing.get().is_some();
        let mut shown = vec![state(t, &m, &server.machine.name), self.participants(t, &m, is_off)];
        shown.extend(self.notices(t, &m, server, is_off));
        let input = m.goes_on().then(|| self.input(t, &m, server.online, drafts));
        shown.push(self.log(t, &m, is_off));
        shown.extend(input);
        t.column(shown)
    }

    fn participants<'t>(&self, t: &'t Tree, m: &Told, is_off: bool) -> NodeRef<'t> {
        let one = |p: &Participant| {
            let (sign, color) = look_of(p);
            let badge = t
                .badge(format!("{sign} {} {}", p.name, p.turn_count))
                .tooltip(model_of(p));
            if p.is_active() {
                return badge.color(color).key(&*p.id);
            }
            let why = p.departed_reason.as_ref().filter(|w| !w.is_empty());
            let why = why.map(|w| t.text(format!("（{w}）")).small().tone(Tone::Danger));
            let back = m.goes_on().then(|| {
                let back = self.rejoin_button(t, "戻す".into(), p, is_off);
                back.tooltip(format!("{} を戻す", p.name))
            });
            t.row([badge].into_iter().chain(why).chain(back)).key(&*p.id)
        };
        t.row(m.participants.iter().map(one)).key("participants")
    }

    /// Why it is offline, stands still or waits, and who searches the web.
    fn notices<'t>(&self, t: &'t Tree, m: &Told, server: &WorkingServer, is_off: bool) -> Vec<NodeRef<'t>> {
        let name = &server.machine.name;
        let none = Vec::<NodeRef<'t>>::new;
        let mut shown = Vec::new();
        if !server.online {
            let text = format!("{name} はオフラインです。つながると最新の状態を読み込みます。");
            shown.push(t.callout(Tone::Danger, text, none()).key("offline"));
        }
        let is_leaving =
            !m.paused && (m.manual_paused || m.hand_raised.is_some()) && !m.speaking_participant_ids.is_empty();
        if !m.goes_on() {
        } else if m.system_paused_reason == Some(SystemPause::TooFewAis) {
            let departed = m.participants.iter().filter(|p| !p.is_active());
            let mut actions: Vec<_> = departed
                .map(|p| {
                    let back = self.rejoin_button(t, format!("{} を戻す", p.name), p, is_off);
                    back.icon("rotate-ccw")
                })
                .collect();
            if m.can_wrap_up() {
                actions.push(self.wrap_up_button(t, is_off));
            }
            let text = "参加できる AI が 1 体以下になったため一時停止しています。AI を戻すか、まとめに入ってください。";
            shown.push(t.callout(Tone::Warning, text, actions).key("too-few"));
        } else if is_leaving {
            let what = match m.manual_paused {
                true => "一時停止を予約しました",
                false => "挙手中",
            };
            let text = format!("{what}（生成中の発言が終わると会議とタイマーが止まります…）");
            shown.push(t.callout(Tone::Neutral, text, none()).key("pause"));
        } else if m.paused {
            let source = m.hand_raised.as_ref().map(|h| h.source);
            let text = if m.system_paused_reason == Some(SystemPause::Restarted) {
                format!("{name} が再起動したため一時停止しています。「再開」を押すか、発言を送ると再開します。")
            } else if m.manual_paused {
                "一時停止ボタンで停止しています。「再開」を押すか、発言を送ると再開します。".into()
            } else if source == Some(HandSource::Button) {
                "挙手中で停止しています。発言を送るか、もう一度「挙手」を押すと再開します。".into()
            } else {
                "入力による自動挙手で停止しています。発言を送るか、入力欄を空にすると再開します。".into()
            };
            let resume = self.pause_button(t, m, is_off);
            shown.push(t.callout(Tone::Neutral, text, [resume]).key("pause"));
        }
        for p in &m.participants {
            if let Some(research) = &p.researching {
                let what = if research.in_code { "コードを" } else { "" };
                let text = format!("{} が{what}調べています：{}", p.name, research.query);
                let row = t.row([t.icon("search"), t.text(text).small().muted()]);
                shown.push(row.key(format!("research-{}", p.id)));
            }
        }
        shown
    }

    fn log<'t>(&self, t: &'t Tree, m: &Told, is_off: bool) -> NodeRef<'t> {
        // Those that came since show below the first one, which stays.
        let len = m.entries.len();
        let from = self.from.get().unwrap_or(len.saturating_sub(ENTRIES)).min(len);
        self.from.set(Some(from));

        let (sides, last) = sides(&m.entries);
        let mut entries = Vec::new();
        let mut text = 0;
        let mut first = len;
        while first > from && t.len() < MOST_NODES && text < MOST_TEXT {
            first -= 1;
            text += size_of(&m.entries[first]);
            entries.push(entry(t, m, &m.entries[first], sides[first]));
        }
        entries.reverse();

        let topic = t.card([t.text("議題").small().strong(), t.text(&*m.topic).selectable()]);
        let mut shown = vec![topic.key("topic")];
        if first > from {
            let text = "これより前の発言は、量が多いため、ここには出せません。";
            shown.push(t.text(text).small().muted().key("too-many"));
        } else if first > 0 {
            shown.push(t.button("前を表示", "earlier").icon("arrow-up").ghost().key("earlier"));
        }
        shown.extend(entries);
        for p in m.speaking_participant_ids.iter().filter_map(|id| m.participant(id)) {
            let side = match &last {
                Some((id, side)) if *id == p.id => *side,
                Some((_, side)) => side.other(),
                None => Side::Left,
            };
            let row = t.row([badge(t, p), t.text("入力中…").small().muted()]);
            let typing = t.column([row]).align(side.align());
            shown.push(typing.key(format!("typing-{}", p.id)));
        }
        if matches!(m.status, Status::Minutes | Status::Finished) {
            shown.push(self.minutes(t, m, is_off).key("minutes"));
        }
        // Named after the meeting, and after what was sent: another one's opens at its own end, and what the person sends
        // shows wherever they were in it.
        let key = format!("{} {}", self.action("log"), self.sent.get());
        t.scroll(t.column(shown), None).follow_end().key(key)
    }

    fn minutes<'t>(&self, t: &'t Tree, m: &Told, is_off: bool) -> NodeRef<'t> {
        let written = m.minutes.as_ref().filter(|w| !w.is_empty());
        let mut shown = Vec::new();
        if m.generating_minutes {
            shown.push(t.text("議事録を作成しています…").muted());
        } else if let Some(error) = &m.minutes_error {
            shown.push(
                t.text(format!("議事録を作成できませんでした：{error}"))
                    .tone(Tone::Danger)
                    .selectable(),
            );
            let again = t
                .button("もう一度作る", self.action("retryMinutes"))
                .icon("rotate-ccw")
                .primary();
            shown.push(again.key("again").when(is_off, NodeRef::disabled));
        } else if let Some(written) = written {
            shown.push(t.markdown(written));
        }
        let copy = written.map(|w| {
            let copy = t.button("Markdown をコピー", Press::Copy(w.clone()));
            copy.icon("copy").key("copy")
        });
        t.card([t.section("議事録", shown).trailing(copy)])
    }

    fn input<'t>(&self, t: &'t Tree, m: &Told, is_online: bool, drafts: &[String]) -> NodeRef<'t> {
        let key = self.draft();
        let is_written = self.is_written(drafts);
        let mut send = Submit::new("送信", self.action("send"));
        send.icon = Some("send".into());
        if !is_written || !is_online || self.doing.get().is_some() {
            send = send.disabled();
        }
        let field = t
            .field("text", "")
            .multiline()
            .placeholder("メッセージを入力…")
            .max_length(MAX_MESSAGE_CHARS as u32)
            .keep_draft()
            .on_edit(self.action("writing"))
            .on_change(self.action("written"))
            .key(key)
            .when(!is_online, NodeRef::disabled);
        let hand = t
            .button("挙手", self.action("hand"))
            .icon("hand")
            .pressed(m.hand_raised.is_some())
            .key("hand")
            .when(!is_online || self.doing.get().is_some(), NodeRef::disabled);
        t.form([field], [send])
            .trailing([hand])
            .submit_on(SubmitOn::Enter)
            .reset()
            .key("say")
            .when(self.doing.get() == Some("send"), NodeRef::busy)
    }

    // ---- what the person does ----

    /// `what` the event's action says to do.
    pub async fn handle(&self, what: &str, event: UiEvent) -> Result<After, PluginError> {
        let id = &self.at.id;
        match (what, event.value) {
            ("writing", EventValue::Flag(true)) => {
                self.is_written.set(Some(true));
                self.write_raises().await;
            }
            // More of it, after the hand was lowered.
            ("written", EventValue::Text(text)) if !trim(&text).is_empty() => self.write_raises().await,
            ("writing", EventValue::Flag(false)) => {
                self.is_written.set(Some(false));
                self.seat.acts();
                self.seat.lower_written();
                gasho_plugin::invalidate(&self.instance);
                if let Ok(told) = tell_hand(&self.at, false, HandSource::Typing, None).await {
                    take(&self.at, told);
                }
            }
            ("hand", _) => self.press_hand().await?,
            ("send", EventValue::Form(fields)) => self.send(&fields).await?,
            ("pause", _) => {
                self.seat.acts();
                self.change("pause", json!({ "id": id }), "会議を一時停止する").await?;
            }
            ("resume", _) => self.go_on("resume", json!({ "id": id }), "会議を再開する").await?,
            ("wrapUp", _) => self.go_on("wrapUp", json!({ "id": id }), "会議のまとめに入る").await?,
            ("rejoin", _) => {
                let who = event.key.as_deref().and_then(|k| k.strip_prefix("rejoin "));
                let params = json!({ "id": id, "participantId": who });
                self.change("rejoin", params, "退席した AI を会議に戻す").await?;
            }
            ("retryMinutes", _) => {
                let summary = "議事録をもう一度作る";
                self.change("retryMinutes", json!({ "id": id }), summary).await?;
            }
            ("remove", _) => {
                self.remove().await?;
                return Ok(After::Removed);
            }
            ("earlier", _) => {
                let from = self.from.get().unwrap_or_default();
                self.from.set(Some(from.saturating_sub(ENTRIES)));
                gasho_plugin::invalidate(&self.instance);
            }
            ("reload", _) => self.meeting.reload(),
            _ => {}
        }
        Ok(After::Stays)
    }

    async fn write_raises(&self) {
        gasho_plugin::invalidate(&self.instance);
        let is_up = self.seat.is_up();
        if !is_up && !self.told().is_some_and(|m| m.goes_on()) {
            return;
        }
        self.seat.raise(HandSource::Typing);
        if is_up {
            return;
        }
        if let Ok(told) = tell_hand(&self.at, true, HandSource::Typing, None).await {
            take(&self.at, told);
        }
    }

    async fn press_hand(&self) -> Result<(), PluginError> {
        let raises = self.told().is_some_and(|m| m.hand_raised.is_none());
        self.seat.acts();
        let summary = match raises {
            true => {
                // One that writing raised stays up as this one.
                self.seat.lower();
                self.seat.raise(HandSource::Button);
                "挙手する"
            }
            false => {
                self.seat.lower();
                "挙手を取り下げる"
            }
        };
        let told = tell_hand(&self.at, raises, HandSource::Button, Some(summary)).await;
        if told.is_err() && raises {
            self.seat.lower();
        }
        take(&self.at, told?);
        Ok(())
    }

    async fn send(&self, fields: &[(String, FieldValue)]) -> Result<(), PluginError> {
        let text = fields.iter().find_map(|(n, v)| match v {
            FieldValue::Text(text) if n == "text" => Some(trim(text)),
            _ => None,
        });
        let text = text.filter(|t| !t.is_empty());
        let text = text.ok_or_else(|| PluginError::user("発言を入力してください。"))?;
        let params = json!({ "id": self.at.id, "text": text });
        self.may_do()?;
        // What is written while it is sent is told as something new in the field.
        self.is_written.set(Some(false));
        let sent = self.go_on("send", params, "会議に発言する").await;
        match &sent {
            Ok(()) => self.sent.set(self.sent.get() + 1),
            Err(_) => self.is_written.set(Some(true)),
        }
        gasho_plugin::invalidate(&self.instance);
        sent
    }

    /// Calls a method that lowers the hand, which is not to be raised again behind it; it stays up when that fails.
    async fn go_on(&self, method: &'static str, params: Value, summary: &str) -> Result<(), PluginError> {
        self.may_do()?;
        self.seat.acts();
        let source = self.seat.lower();
        let out = self.change(method, params, summary).await;
        if let (Err(_), Some(source)) = (&out, source) {
            self.seat.raise(source);
        }
        out
    }

    async fn change(&self, method: &'static str, params: Value, summary: &str) -> Result<(), PluginError> {
        let told = self
            .doing(method, tell(&self.at, method, params, Some(summary)))
            .await?;
        take(&self.at, told);
        Ok(())
    }

    async fn remove(&self) -> Result<(), PluginError> {
        let options = CallOptions {
            summary: Some("会議を削除する".into()),
            timeout: None,
        };
        let params = json!({ "id": self.at.id }).to_string();
        let call = daemons::call_with(&self.at.machine, "remove", &params, options);
        self.doing("remove", call).await?;
        self.seat.lower();
        LISTS.with(|l| {
            l.edit(&self.at.machine, |list| {
                list.meetings.retain(|m| m.id != self.at.id);
                list.active_meeting_id.take_if(|a| *a == self.at.id);
            });
            l.reload(&self.at.machine);
        });
        Ok(())
    }

    fn may_do(&self) -> Result<(), PluginError> {
        match self.doing.get() {
            None => Ok(()),
            Some(_) => Err(PluginError::user("前の操作が終わってから、もう一度押してください。")),
        }
    }

    /// One at a time: the buttons are off meanwhile.
    async fn doing<T>(
        &self,
        method: &'static str,
        call: impl Future<Output = Result<T, PluginError>>,
    ) -> Result<T, PluginError> {
        self.may_do()?;
        self.doing.set(Some(method));
        gasho_plugin::invalidate(&self.instance);
        let out = call.await;
        self.doing.set(None);
        gasho_plugin::invalidate(&self.instance);
        out
    }
}

/// How it stands and how long it goes on, the turns, and where it is held.
fn state<'t>(t: &'t Tree, m: &Told, server: &str) -> NodeRef<'t> {
    let phase = match m.phase {
        Phase::Early => "序盤",
        Phase::Mid => "中盤",
        Phase::Late => "終盤",
    };
    let left = m.duration_minutes.saturating_mul(60_000).saturating_sub(m.elapsed_ms);
    let stands = match (m.status, m.running_since) {
        // The app counts it down.
        (Status::Discussing, Some(since)) => t.row([
            t.text(format!("{phase}・残り")).small().muted(),
            t.time(since.saturating_add(left).max(0) as u64, TimeFormat::Remaining),
        ]),
        (Status::Discussing, None) => {
            let text = format!("{phase}・残り {}", clock(left));
            t.text(text).small().muted()
        }
        (status, _) => {
            let text = match status {
                Status::Opening => "最初の一巡",
                Status::Closing => "ラスト1周",
                Status::Minutes if m.minutes_error.is_some() => "議事録の作成に失敗",
                Status::Minutes => "議事録を作成中…",
                _ => "終了",
            };
            t.text(text).small().muted()
        }
    };
    let turns = format!("発言 {} / {}", m.ai_turn_count, m.max_turns);
    let others = [turns, server.to_owned()].map(|text| t.text(text).small().muted());
    let repository = m.repository.as_ref().map(|path| {
        let badge = t.badge(repository_name(path)).icon("folder-git-2");
        badge.tooltip(path)
    });
    t.row([stands].into_iter().chain(others).chain(repository))
        .gap(Gap::Large)
        .key("state")
}

/// "04:05".
fn clock(ms: i64) -> String {
    let seconds = (ms.max(0) as u64).div_ceil(1000);
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Left,
    Right,
}

impl Side {
    fn other(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }

    fn align(self) -> Align {
        match self {
            Self::Left => Align::Start,
            Self::Right => Align::End,
        }
    }
}

/// The side of each entry, which changes with each other AI that speaks, and the AI that spoke last with its side.
fn sides(entries: &[Entry]) -> (Vec<Side>, Option<(String, Side)>) {
    let mut last: Option<(&str, Side)> = None;
    let sides = entries.iter().map(|e| {
        if let Said::Ai { participant_id: id, .. } = &e.what {
            last = match last {
                None => Some((id, Side::Left)),
                Some((before, side)) if before != id => Some((id, side.other())),
                same => same,
            };
        }
        last.map_or(Side::Left, |(_, side)| side)
    });
    let sides = sides.collect();
    (sides, last.map(|(id, side)| (id.to_owned(), side)))
}

fn size_of(entry: &Entry) -> usize {
    match &entry.what {
        Said::Ai { speech, monologue, .. } => [speech, monologue].into_iter().flatten().map(String::len).sum(),
        Said::Human { text } | Said::System { text, .. } => text.len(),
    }
}

fn look_of(p: &Participant) -> (&'static str, &'static str) {
    LOOKS[p.color_index.rem_euclid(LOOKS.len() as i64) as usize]
}

fn model_of(p: &Participant) -> String {
    let ModelConfig {
        model_label, effort, ..
    } = &p.config;
    match &**effort {
        "" => format!("{}（{model_label}）", p.name),
        _ => format!("{}（{model_label} / {effort}）", p.name),
    }
}

fn badge<'t>(t: &'t Tree, p: &Participant) -> NodeRef<'t> {
    let (sign, color) = look_of(p);
    t.badge(format!("{sign} {}", p.name)).color(color)
}

fn entry<'t>(t: &'t Tree, m: &Told, e: &Entry, side: Side) -> NodeRef<'t> {
    let shown = match &e.what {
        Said::System { text, .. } => t.column([t.text(text).small().muted()]).align(Align::Center),
        Said::Human { text } => t
            .card([t.text("あなた").small().strong(), t.text(text).selectable()])
            .tone(Tone::Accent),
        Said::Ai {
            participant_id,
            stage,
            speech,
            monologue,
            sources,
            ..
        } => {
            let mut shown = vec![match m.participant(participant_id) {
                Some(p) => badge(t, p),
                None => t.badge(participant_id),
            }];
            if *stage == Status::Closing {
                shown = vec![t.row([shown[0], t.badge("まとめ")])];
            }
            // In a row, a card is as wide as what it holds.
            if let Some(speech) = speech.as_ref().filter(|s| !s.is_empty()) {
                let sources = sources.iter().flatten().map(|url| t.link(url, url));
                let card = t.card([t.text(speech).selectable()].into_iter().chain(sources));
                shown.push(t.row([card]));
            }
            if let Some(monologue) = monologue.as_ref().filter(|s| !s.is_empty()) {
                let text = format!("独り言　{monologue}");
                shown.push(t.text(text).small().muted().selectable());
            }
            t.column(shown).align(side.align())
        }
    };
    shown.key(format!("entry-{}", e.seq))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_left_is_in_minutes_and_seconds() {
        for (ms, text) in [(-5, "00:00"), (1, "00:01"), (61_000, "01:01"), (180 * 60_000, "180:00")] {
            assert_eq!(clock(ms), text);
        }
    }

    #[test]
    fn an_ai_is_on_the_other_side_than_the_one_before_it() {
        let ai = |id: &str| Said::Ai {
            participant_id: id.into(),
            stage: Status::Discussing,
            phase: None,
            speech: None,
            monologue: None,
            research_query: None,
            code_query: None,
            sources: None,
        };
        let human = Said::Human { text: String::new() };
        let said = [ai("a"), ai("a"), human, ai("b"), ai("c"), ai("c"), ai("b")];
        let entries: Vec<_> = said.map(|what| Entry { seq: 1, at: 0, what }).into();
        use Side::{Left, Right};
        let (sides, last) = sides(&entries);
        assert_eq!(sides, [Left, Left, Left, Right, Left, Left, Right]);
        assert_eq!(last, Some(("b".into(), Right)));
    }
}
