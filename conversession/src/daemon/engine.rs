// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The meetings, and what makes them go on: the opening round, the discussion with its searches beside it, the last
//! round and the minutes. They go on in tasks of their own (work.rs), with or without a screen that looks.
//!
//! The part has one thread, and its work takes turns where it waits: [`Engine::with`] is the only way to a meeting and
//! holds it for no longer than a step, and gives none once the meeting is gone, so that the work for it ends there.
//!
//! A meeting that was going on when the part starts is paused, in memory only: its file is written at the first thing
//! done with it. Until then the file may be another's, the part of the version before, which goes on for a while with
//! what it began: it is read again when it changed ([`Engine::look`]).

use std::cell::{Cell, RefCell};
use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io;
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::daemon::files;
use gasho_plugin::daemon::host::{self, LogLevel};
use gasho_plugin::futures::future::{join, join_all};
use gasho_plugin::js::trim;
use gasho_plugin::tasks::Stop;
use gasho_plugin::text::{from_json, js_head, js_len};
use gasho_plugin::time::sleep;
use gasho_plugin::{PluginError, random_uuid, time};
use serde_json::{Value, json};

use super::work;
use crate::cli::{self, Ask, Failure, FailureKind, Outcome, Start, Turn};
use crate::prompts::{self, DEFAULT_STARTS, TurnOptions};
use crate::store::{Stamp, Store, code_of, is_id};
use crate::types::*;
use crate::{agy, codex_models};

/// How long after a save that failed it is tried again.
const SAVE_RETRY: Duration = Duration::from_secs(10);
/// How long a list of models is kept.
const MODELS_TTL_MS: i64 = 5 * 60_000;
/// What a CLI has to end by itself when the part is stopped, which gasho-daemon gives 5 s.
const STOP_LIMIT: Duration = Duration::from_secs(4);

const NOT_FOUND: &str = "この会議は見つかりません。削除されたかもしれません。";
/// How the line begins that tells of the wait for the person.
const WAITS_FOR_REPLY: &str = "返事を待っています。";
const TALKED_OUT: &str = "話が出尽くしたため、ラスト1周に入ります。";
const NO_REPLY: &str = "返事が無かったので、続けます。";
const RESTARTED: &str = "サーバーが再起動したため、一時停止しました。";
const ANOTHER_ACTIVE: &str =
    "この working server ではすでに別の会議が進行中です。終了または削除してから新しい会議を始めてください。";
const NO_SUCH_REPOSITORY: &str =
    "このリポジトリは選べません。この working server の Gasho に登録された、git のリポジトリを選んでください。";

type Answer = Result<String, PluginError>;

/// A meeting in memory.
struct Live {
    meeting: Meeting,
    /// The file it was read from; none once the meeting is this part's, which wrote it since.
    read: Option<Stamp>,
    /// Stops what runs for it, once it is removed or the part stops.
    abort: Stop,
    /// Those that wait for something to be done with it ([`Engine::wake`]).
    waiting: Vec<Stop>,
    /// Its loop goes on.
    is_running: bool,
    /// Stops the timer that lowers a raised hand.
    hand_timer: Option<Stop>,
    /// Its last save failed.
    is_unsaved: bool,
    /// Stops the timer that saves it again.
    save_timer: Option<Stop>,
}

impl Live {
    fn new(meeting: Meeting, read: Option<Stamp>) -> Self {
        Self {
            meeting,
            read,
            abort: Stop::new(),
            waiting: Vec::new(),
            is_running: false,
            hand_timer: None,
            is_unsaved: false,
            save_timer: None,
        }
    }

    fn wake(&mut self) {
        self.waiting.drain(..).for_each(|w| w.stop());
    }

    fn stop_timers(&mut self) {
        for timer in [self.hand_timer.take(), self.save_timer.take()].into_iter().flatten() {
            timer.stop();
        }
    }

    fn stop(&mut self) {
        self.stop_timers();
        self.wake();
        self.abort.stop();
    }
}

#[derive(Default)]
struct State {
    is_loaded: bool,
    lives: Vec<Live>,
    /// Those whose file may still be there because it could not be removed.
    removed: BTreeSet<String>,
    /// The meeting that goes on: there is one at most on a working server.
    active: Option<String>,
}

impl State {
    fn live(&mut self, id: &str) -> Option<&mut Live> {
        self.lives.iter_mut().find(|l| l.meeting.id == id)
    }

    /// Keeps `active` on the unfinished meeting that goes on, or the most recently updated unfinished one if any.
    fn sync_active(&mut self) {
        let is_unfinished = |id: &str, lives: &[Live]| {
            lives
                .iter()
                .any(|l| l.meeting.id == id && l.meeting.status != Status::Finished)
        };
        if self.active.as_deref().is_some_and(|id| is_unfinished(id, &self.lives)) {
            return;
        }
        self.active = self
            .lives
            .iter()
            .filter(|l| l.meeting.status != Status::Finished)
            .min_by_key(|l| Reverse((l.meeting.updated_at, l.meeting.created_at)))
            .map(|l| l.meeting.id.clone());
    }
}

struct InFlightModels {
    done: Stop,
    result: RefCell<Vec<ModelInfo>>,
}

#[derive(Default)]
struct ModelCache {
    known: Option<(i64, Vec<ModelInfo>)>,
    in_flight: Option<Rc<InFlightModels>>,
}

/// The models an agent gave, and when; or those being read now.
type KeptModels = RefCell<ModelCache>;

pub struct Engine {
    store: Store,
    /// Math.random.
    random: fn() -> f64,
    state: RefCell<State>,
    abort: Stop,
    is_stopped: Cell<bool>,
    codex_models: KeptModels,
    agy_models: KeptModels,
}

/// Who speaks next.
struct Picked {
    id: String,
    router_prompt: Option<String>,
    research: Option<PendingResearch>,
}

fn now() -> i64 {
    i64::try_from(time::now()).unwrap_or(i64::MAX)
}

fn random() -> f64 {
    (RandomState::new().build_hasher().finish() >> 11) as f64 / (1_u64 << 53) as f64
}

fn refuse<T>(message: impl Into<String>) -> Result<T, PluginError> {
    Err(PluginError::user(message))
}

fn failed(e: io::Error) -> PluginError {
    PluginError::internal(e.to_string())
}

fn text_of(value: &impl serde::Serialize) -> Answer {
    serde_json::to_string(value).map_err(|e| PluginError::internal(e.to_string()))
}

fn snapshot(m: &Meeting, now: i64) -> Answer {
    text_of(&Snapshot::new(m, 0, now))
}

// ---- what `start` is given ----

fn model_config(raw: &Value, label: &str, for_minutes: bool) -> Result<ModelConfig, PluginError> {
    if !raw.is_object() {
        return refuse(format!("{label}のモデル設定が正しくありません。"));
    }
    let (agent, name) = match raw["agent"].as_str() {
        Some("claude") => (Agent::Claude, "Claude"),
        Some("codex") => (Agent::Codex, "Codex"),
        Some("antigravity") if for_minutes => (Agent::Antigravity, "Antigravity"),
        _ if for_minutes => {
            return refuse(format!(
                "{label}には Claude Code、Codex、または Antigravity のみ指定できます。"
            ));
        }
        _ => return refuse(format!("{label}には Claude Code または Codex のみ指定できます。")),
    };
    let field = |key: &str| trim(raw[key].as_str().unwrap_or_default());
    let model = field("model");
    let label = match (field("modelLabel"), model) {
        ("", "") => name.to_owned(),
        ("", model) => model.to_owned(),
        (label, _) => js_head(label, 60),
    };
    Ok(ModelConfig {
        agent,
        model: model.to_owned(),
        model_label: label,
        effort: js_head(field("effort"), 32),
    })
}

fn whole_number(raw: &Value, usual: i64, min: i64, max: i64, label: &str) -> Result<i64, PluginError> {
    if raw.is_null() {
        return Ok(usual);
    }
    let Some(n) = raw.as_f64() else {
        return refuse(format!("{label}は数値で指定してください。"));
    };
    // Math.round. What is too large for i64 is its largest.
    let n = (n + 0.5).floor() as i64;
    if !(min..=max).contains(&n) {
        return refuse(format!("{label}は {min}〜{max} の範囲で指定してください。"));
    }
    Ok(n)
}

fn new_meeting(params: &Value, t: i64) -> Result<Meeting, PluginError> {
    if !params.is_object() {
        return refuse("会議の設定が正しくありません。");
    }
    let topic = trim(params["topic"].as_str().unwrap_or_default());
    if topic.is_empty() {
        return refuse("議題を入力してください。");
    }
    if topic.chars().count() > MAX_TOPIC_CHARS {
        return refuse(format!("議題は {MAX_TOPIC_CHARS} 文字以内にしてください。"));
    }
    let duration_minutes = whole_number(
        &params["durationMinutes"],
        DEFAULT_DURATION_MINUTES,
        MIN_DURATION_MINUTES,
        MAX_DURATION_MINUTES,
        "制限時間（分）",
    )?;
    let max_turns = whole_number(
        &params["maxTurns"],
        DEFAULT_MAX_TURNS,
        MIN_MAX_TURNS,
        MAX_MAX_TURNS,
        "発言数の上限",
    )?;
    let given = params["participants"].as_array().map_or(&[][..], Vec::as_slice);
    if !(MIN_PARTICIPANTS..=MAX_PARTICIPANTS).contains(&given.len()) {
        return refuse(format!(
            "参加 AI は {MIN_PARTICIPANTS}〜{MAX_PARTICIPANTS} 体で選んでください。"
        ));
    }
    let configs = (1..)
        .zip(given)
        .map(|(n, p)| model_config(p, &format!("参加 AI {n}"), false))
        .collect::<Result<Vec<_>, _>>()?;
    let router = model_config(&params["router"], "ルーター", false)?;
    let minutes_writer = model_config(&params["minutesWriter"], "議事録担当", true)?;
    let names = display_names(&configs);
    let participants = (0..).zip(configs).zip(names).map(|((n, config), name)| Participant {
        id: format!("p{}", n + 1),
        config,
        name,
        color_index: n,
        ..Participant::default()
    });
    Ok(Meeting {
        id: random_uuid(),
        topic: topic.to_owned(),
        created_at: t,
        updated_at: t,
        duration_minutes,
        max_turns,
        participants: participants.collect(),
        router,
        minutes_writer,
        status: Status::Opening,
        ..Meeting::default()
    })
}

/// Whether `folder` is that of a git repository.
async fn is_repository(folder: &str) -> bool {
    let git = format!("{}/.git", folder.trim_end_matches('/'));
    matches!(files::stat(&git).await, Ok(Some(_)))
}

/// The repository that `start` is given, if any: one of those `repositories` gives.
async fn repository_of(params: &Value) -> Result<Option<String>, PluginError> {
    let raw = &params["repository"];
    if raw.is_null() {
        return Ok(None);
    }
    let known = raw.as_str().filter(|path| host::folders().iter().any(|f| f == path));
    match known {
        Some(path) if is_repository(path).await => Ok(Some(path.to_owned())),
        _ => refuse(NO_SUCH_REPOSITORY),
    }
}

// ---- who speaks ----

fn shuffle<T>(items: &mut [T], random: fn() -> f64) {
    for i in (1..items.len()).rev() {
        let j = (random() * (i + 1) as f64) as usize;
        items.swap(i, j.min(i));
    }
}

/// The one of `pool` whom the last utterance calls by the name it is shown by, earliest in the utterance first.
pub fn mentioned<'a>(m: &Meeting, pool: &'a [Participant]) -> Option<&'a Participant> {
    let (text, speaker) = m.entries.iter().rev().find_map(|e| match &e.what {
        Said::System { .. } => None,
        Said::Human { text } => Some((text.as_str(), None)),
        Said::Ai {
            participant_id, speech, ..
        } => Some((speech.as_deref().unwrap_or_default(), Some(participant_id))),
    })?;
    let text = text.to_lowercase();
    // Claim non-overlapping spans longest-name-first ("Opus 2" is not "Opus"), then pick the earliest in `text`.
    let mut by_length: Vec<&Participant> = m.participants.iter().collect();
    by_length.sort_by_key(|p| Reverse(js_len(&p.name)));

    let is_ascii_word = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    let mut taken: Vec<(usize, usize, &str)> = Vec::new();
    for p in by_length {
        let name = p.name.to_lowercase();
        let Some(first) = name.chars().next() else { continue };
        let mut from = 0;
        while let Some(found) = text[from..].find(&name) {
            let (start, end) = (from + found, from + found + name.len());
            from = start + first.len_utf8();
            // "opus" in "octopus" is no name.
            let cut = (name.starts_with(is_ascii_word) && text[..start].ends_with(is_ascii_word))
                || (name.ends_with(is_ascii_word) && text[end..].starts_with(is_ascii_word));
            if cut || taken.iter().any(|(s, e, _)| start < *e && end > *s) {
                continue;
            }
            taken.push((start, end, &p.id));
        }
    }
    taken.sort_by_key(|(start, _, _)| *start);
    for (_, _, id) in taken {
        if speaker.map(String::as_str) != Some(id)
            && let Some(p) = pool.iter().find(|q| q.id == id)
        {
            return Some(p);
        }
    }
    None
}

/// The one that spoke least, the first of them.
fn least_spoken(pool: &[Participant]) -> Option<&Participant> {
    pool.iter().min_by_key(|p| p.turn_count)
}

/// Pauses for having one AI at most: whether the meeting waits for another now.
fn pause_for_too_few(m: &mut Meeting, t: i64) -> bool {
    // From the last round on, nothing waits for another AI: those left speak, then the minutes are written.
    if m.status == Status::Closing || m.is_past_discussion() || m.active().count() > 1 || m.wrap_up_requested {
        return false;
    }
    if m.system_paused_reason != Some(SystemPause::TooFewAis) {
        m.stop_timer(t);
        m.system_paused_reason = Some(SystemPause::TooFewAis);
        m.paused = true;
        let text = "参加できる AI が 1 体以下になったため一時停止しました。AI を戻すか、まとめに入ってください。";
        m.push_system(t, text.into(), None);
    }
    true
}

/// Lets a meeting that nothing holds any more go on.
fn unpause(m: &mut Meeting, t: i64) {
    if !m.wants_pause() && m.paused {
        m.paused = false;
        m.start_timer(t);
    }
}

fn depart(m: &mut Meeting, id: &str, reason: &str, t: i64) {
    m.pending_research.remove(id);
    let Some(p) = m.participant_mut(id) else { return };
    p.status = Presence::Departed;
    p.departed_reason = Some(reason.to_owned());
    p.researching = None;
    let text = format!("{} が退席しました（{reason}）。", p.name);
    m.push_system(t, text, Some(id.to_owned()));
    pause_for_too_few(m, t);
}

/// A turn that failed: skipped, or the AI leaves.
fn skip_turn(m: &mut Meeting, id: &str, failure: &Failure, t: i64) {
    let reason = &failure.reason;
    if matches!(
        failure.kind,
        FailureKind::CommandViolation | FailureKind::Auth | FailureKind::Quota
    ) {
        return depart(m, id, reason, t);
    }
    let Some(p) = m.participant_mut(id) else { return };
    p.consecutive_failures += 1;
    let failures = p.consecutive_failures;
    let text = format!("{} の発言を飛ばしました（{reason}）。", p.name);
    m.push_system(t, text, Some(id.to_owned()));
    if failures >= MAX_CONSECUTIVE_FAILURES {
        depart(m, id, &format!("{MAX_CONSECUTIVE_FAILURES}回続けて失敗しました"), t);
    }
}

/// Counts a turn that went well.
fn count_turn(m: &mut Meeting, id: &str) {
    if let Some(p) = m.participant_mut(id) {
        p.consecutive_failures = 0;
        p.turn_count += 1;
    }
}

/// Whether an AI that asks for a search now may have one.
fn may_research(m: &Meeting, id: &str, t: i64) -> bool {
    m.phase(t) != Phase::Late
        && m.research_count < MAX_RESEARCH_PER_MEETING
        && m.participant(id).is_some_and(|p| p.researching.is_none())
}

/// Whether an AI that wants to know something of the code now may have it looked into.
fn may_look_into_code(m: &Meeting, id: &str, t: i64) -> bool {
    m.repository.is_some()
        && m.phase(t) != Phase::Late
        && m.code_lookup_count < MAX_CODE_LOOKUPS_PER_MEETING
        && m.participant(id).is_some_and(|p| p.researching.is_none())
}

/// Who reads the code for the AI `who`: itself, or a Claude of the meeting when it is a Codex.
fn code_reader(m: &Meeting, who: Option<&str>) -> ModelConfig {
    let itself = who.and_then(|id| m.participant(id)).map(|p| &p.config);
    let all = itself
        .into_iter()
        .chain(m.participants.iter().map(|p| &p.config))
        .chain([&m.minutes_writer, &m.router]);
    let mut claudes = all.filter(|c| c.agent == Agent::Claude);
    claudes.next().cloned().unwrap_or_default()
}

/// Tells that the code could not be read. But for one that took too long, it would fail again: it is not tried again.
fn code_failed(m: &mut Meeting, failure: &Failure, t: i64) {
    let mut text = format!("コードを読めませんでした（{}）。", failure.reason);
    if failure.kind != FailureKind::Timeout {
        m.code_lookup_count = MAX_CODE_LOOKUPS_PER_MEETING;
        text += "このあとは、コードを調べずに話します。";
    }
    m.push_system(t, text, None);
}

/// What an AI wants to know, and whether of the code: one thing at a time, the code first.
fn wanted(code: Option<String>, research: Option<String>) -> Option<(String, bool)> {
    code.map(|q| (q, true)).or(research.map(|q| (q, false)))
}

/// Gives all what was found in the code, once the one who asked for it told of it.
fn add_to_notes(m: &mut Meeting, found: &PendingResearch) {
    let notes = m.code_notes.get_or_insert_default();
    if !notes.is_empty() {
        notes.push_str("\n\n");
    }
    notes.push_str(&format!("話の途中で調べたこと：{}\n{}", found.query, found.summary));
}

/// Whether the meeting may wait for the person: once an AI asked something, and once only until the person speaks. What
/// a search finds comes first.
fn may_wait_for_reply(m: &Meeting) -> bool {
    if is_searching(m) {
        return false;
    }
    let since = m
        .entries
        .iter()
        .rev()
        .take_while(|e| !matches!(e.what, Said::Human { .. }));
    let mut has_asked = false;
    for e in since {
        match &e.what {
            Said::System { text, .. } if text.starts_with(WAITS_FOR_REPLY) => return false,
            Said::Ai {
                speech: Some(speech), ..
            } => has_asked |= speech.contains(['？', '?']),
            _ => {}
        }
    }
    has_asked
}

fn is_searching(m: &Meeting) -> bool {
    m.participants.iter().any(|p| p.researching.is_some())
}

/// Whether the person said the last thing: they are to be answered.
fn has_just_heard(m: &Meeting) -> bool {
    m.entries.last().is_some_and(|e| matches!(e.what, Said::Human { .. }))
}

/// Whether the talk may end before its time: each spoke three times or so, and nothing is on its way.
fn may_end(m: &Meeting) -> bool {
    let turns = usize::try_from(m.ai_turn_count).unwrap_or_default();
    !is_searching(m) && m.pending_research.is_empty() && !has_just_heard(m) && turns >= m.active().count() * 3
}

/// What is left of a meeting that was going on when the part before ended: paused, or its minutes to be tried again.
fn recover(m: &mut Meeting, t: i64) {
    m.speaking_participant_ids.clear();
    m.generating_minutes = false;
    m.hand_raised = None;
    // When it stopped is not known: the time counts up to the last save.
    m.stop_timer(m.updated_at);
    for p in &mut m.participants {
        p.researching = None;
    }
    if m.status == Status::Minutes && m.minutes.as_deref().is_none_or(str::is_empty) {
        m.paused = false;
        m.manual_paused = false;
        m.system_paused_reason = None;
        m.minutes_error
            .get_or_insert_with(|| "再起動により議事録の作成が中断されました。".into());
    } else {
        m.paused = true;
        m.system_paused_reason = Some(SystemPause::Restarted);
        let is_told = m
            .entries
            .last()
            .is_some_and(|e| matches!(&e.what, Said::System { text, .. } if text == RESTARTED));
        if !is_told {
            m.push_system(t, RESTARTED.into(), None);
        }
    }
    m.updated_at = t;
}

/// The git repositories among the folders Gasho has on this working server, which `start` takes.
async fn repositories() -> Answer {
    let folders = host::folders();
    let are = join_all(folders.iter().map(|f| is_repository(f))).await;
    let repositories = folders.into_iter().zip(are).filter(|(_, is)| *is);
    let repositories = repositories.map(|(path, _)| Repository {
        name: repository_name(&path).to_owned(),
        path,
    });
    text_of(&Repositories {
        repositories: repositories.collect(),
    })
}

impl Engine {
    pub fn new(data_dir: &str) -> Self {
        Self {
            store: Store::new(data_dir),
            random,
            state: RefCell::default(),
            abort: Stop::new(),
            is_stopped: Cell::new(false),
            codex_models: RefCell::default(),
            agy_models: RefCell::default(),
        }
    }

    /// With numbers of a test's own in place of Math.random's.
    pub fn with_random(mut self, random: fn() -> f64) -> Self {
        self.random = random;
        self
    }

    // ---- the files ----

    /// Reads the meetings, the first time.
    pub fn ready(&self) -> io::Result<()> {
        if self.state.borrow().is_loaded {
            return Ok(());
        }
        self.store.ensure_dirs()?;
        let mut lives: Vec<Live> = Vec::new();
        for id in self.store.ids()? {
            let read = self.store.stamp(&id);
            if let Some(meeting) = self.store.read(&id) {
                lives.push(Live::new(meeting, read));
            } else {
                host::log(
                    LogLevel::Warn,
                    &format!("meetings/{id}.json is no meeting: left as it is"),
                );
            }
        }
        lives.sort_by_key(|l| Reverse((l.meeting.updated_at, l.meeting.created_at)));
        let t = now();
        for l in lives.iter_mut().filter(|l| l.meeting.status != Status::Finished) {
            recover(&mut l.meeting, t);
        }
        let mut s = self.state.borrow_mut();
        s.lives = lives;
        s.sync_active();
        s.is_loaded = true;
        Ok(())
    }

    /// Reads the file of a meeting again when nothing was done with it here and the file is not as it was.
    fn look(&self, id: &str) {
        let s = &mut *self.state.borrow_mut();
        let at = s.lives.iter().position(|l| l.meeting.id == id);
        let before = at.and_then(|at| s.lives[at].read);
        if (at.is_some() && before.is_none()) || s.removed.contains(id) {
            return;
        }
        let stamp = self.store.stamp(id);
        if stamp == before {
            return;
        }
        if s.active.as_deref() == Some(id) {
            s.active = None;
        }
        let Some(mut meeting) = stamp.and_then(|_| self.store.read(id)) else {
            s.lives.retain(|l| l.meeting.id != id);
            s.sync_active();
            return;
        };
        if meeting.status != Status::Finished {
            recover(&mut meeting, now());
        }
        let live = Live::new(meeting, stamp);
        match at {
            Some(at) => s.lives[at] = live,
            None => s.lives.push(live),
        }
        s.sync_active();
    }

    fn look_at_all(&self) -> io::Result<()> {
        let mut ids: BTreeSet<String> = self.store.ids()?.into_iter().collect();
        ids.extend(self.state.borrow().lives.iter().map(|l| l.meeting.id.clone()));
        ids.iter().for_each(|id| self.look(id));
        Ok(())
    }

    /// Writes a meeting. A failure does not stop it: its log says so once until a save goes well, and the save is tried
    /// again by itself, as the next one may be far off (paused) or never come (finished).
    fn save(self: &Rc<Self>, id: &str) {
        let s = &mut *self.state.borrow_mut();
        let Some(live) = s.live(id) else { return };
        live.read = None;
        let Err(e) = self.store.save(&live.meeting) else {
            live.is_unsaved = false;
            return;
        };
        host::log(LogLevel::Error, &format!("saving the meeting failed: {e}"));
        if !live.is_unsaved {
            live.is_unsaved = true;
            let text = format!(
                "会議を保存できませんでした（{}）。保存できるまで繰り返し試します。",
                code_of(&e)
            );
            live.meeting.push_system(now(), text, None);
        }
        // Not stopped when another save goes well first: that one may have been made before the log said the failure.
        if live.save_timer.is_none() {
            live.save_timer = Some(self.after(SAVE_RETRY, id, |engine, id| {
                if engine.live(id, |l| l.save_timer = None).is_some() {
                    engine.save(id);
                }
            }));
        }
    }

    // ---- the meetings in memory ----

    fn live<T>(&self, id: &str, f: impl FnOnce(&mut Live) -> T) -> Option<T> {
        if self.is_stopped.get() {
            return None;
        }
        self.state.borrow_mut().live(id).map(f)
    }

    /// A step of the meeting's; none once it is gone (removed, or the part stops).
    fn with<T>(&self, id: &str, f: impl FnOnce(&mut Meeting) -> T) -> Option<T> {
        self.live(id, |l| f(&mut l.meeting))
    }

    /// A step that is saved.
    fn change<T>(self: &Rc<Self>, id: &str, f: impl FnOnce(&mut Meeting) -> T) -> Option<T> {
        let out = self.with(id, f)?;
        self.save(id);
        Some(out)
    }

    /// Lets what waits for something to be done with the meeting look again.
    fn wake(&self, id: &str) {
        self.live(id, Live::wake);
    }

    async fn wait_for_wake(&self, id: &str) {
        let woken = Stop::new();
        if self.live(id, |l| l.waiting.push(woken.clone())).is_some() {
            woken.stopped().await;
        }
    }

    /// Does `f` after `delay`, unless what it gives is stopped before.
    fn after(self: &Rc<Self>, delay: Duration, id: &str, f: fn(&Rc<Self>, &str)) -> Stop {
        let stop = Stop::new();
        let (engine, id, stopped) = (self.clone(), id.to_owned(), stop.clone());
        work::start(async move {
            if stopped.unless_stopped(sleep(delay)).await.is_some() {
                f(&engine, &id);
            }
        });
        stop
    }

    fn stop_hand_timer(&self, id: &str) {
        if let Some(Some(timer)) = self.live(id, |l| l.hand_timer.take()) {
            timer.stop();
        }
    }

    /// Lowers the hand after a while: the one who raised it may have closed the screen. The pause button holds.
    fn arm_hand_timer(self: &Rc<Self>, id: &str) {
        self.stop_hand_timer(id);
        let timer = self.after(Duration::from_millis(HAND_RAISE_TIMEOUT_MS.into()), id, |engine, id| {
            engine.live(id, |l| l.hand_timer = None);
            let lowered = engine.with(id, |m| m.hand_raised.take().is_some());
            if lowered != Some(true) {
                return;
            }
            engine.change(id, |m| {
                m.updated_at = now();
                unpause(m, now());
            });
            engine.go_on(id);
        });
        self.live(id, |l| l.hand_timer = Some(timer));
    }

    /// Wakes the meeting, and starts its loop unless something holds it.
    fn go_on(self: &Rc<Self>, id: &str) {
        self.wake(id);
        if self.with(id, |m| !m.wants_pause()) == Some(true) {
            self.ensure_loop(id);
        }
    }

    // ---- the methods ----

    pub async fn call(self: &Rc<Self>, method: &str, params: &str) -> Answer {
        self.ready().map_err(failed)?;
        let params: Value = from_json(params).unwrap_or_default();
        match method {
            "list" => self.list(),
            "models" => self.models(&params).await,
            "get" => self.get(&params),
            "start" => self.start(&params).await,
            "repositories" => repositories().await,
            "send" => self.send(&params),
            "handRaise" => self.hand_raise(&params),
            "pause" => self.pause(&params),
            "resume" => self.resume(&params),
            "wrapUp" => self.wrap_up(&params),
            "rejoin" => self.rejoin(&params),
            "retryMinutes" => self.retry_minutes(&params),
            "remove" => self.remove(&params),
            _ => Err(PluginError::internal(format!("there is no method {method}"))),
        }
    }

    /// The id of the meeting that `params` names, which is there.
    fn named<'a>(&self, params: &'a Value) -> Result<&'a str, PluginError> {
        let Some(id) = params["id"].as_str().filter(|id| is_id(id)) else {
            return refuse("会議の ID が正しくありません。");
        };
        self.look(id);
        self.read(id, |_| id)
    }

    /// Reads a meeting that is there.
    fn read<T>(&self, id: &str, f: impl FnOnce(&Meeting) -> T) -> Result<T, PluginError> {
        self.with(id, |m| f(m)).ok_or_else(|| PluginError::user(NOT_FOUND))
    }

    fn snapshot(&self, id: &str, now: i64) -> Answer {
        self.read(id, |m| snapshot(m, now))?
    }

    /// Refuses advancing `id` while another unfinished meeting is active, and claims `active` for `id`.
    fn claim_active(&self, id: &str) -> Result<(), PluginError> {
        self.look_at_all().map_err(failed)?;
        let mut s = self.state.borrow_mut();
        s.sync_active();
        if let Some(active) = s.active.as_deref()
            && active != id
        {
            return refuse(ANOTHER_ACTIVE);
        }
        if s.lives
            .iter()
            .any(|l| l.meeting.id == id && l.meeting.status != Status::Finished)
        {
            s.active = Some(id.to_owned());
        }
        Ok(())
    }

    fn list(&self) -> Answer {
        self.look_at_all().map_err(failed)?;
        let mut s = self.state.borrow_mut();
        s.sync_active();
        let mut meetings: Vec<Summary> = s.lives.iter().map(|l| Summary::from(&l.meeting)).collect();
        meetings.sort_by_key(|m| Reverse((m.updated_at, m.created_at)));
        text_of(&Listed {
            meetings,
            active_meeting_id: s.active.clone(),
        })
    }

    async fn models(&self, params: &Value) -> Answer {
        let cwd = &self.store.work_dir;
        let stop = &self.abort;
        let codex = async {
            match params["wantCodex"] {
                Value::Bool(false) => Vec::new(),
                _ => kept(&self.codex_models, stop, codex_models::read_until(cwd, stop)).await,
            }
        };
        let agy = async {
            match params["wantAntigravity"] {
                Value::Bool(true) => Some(kept(&self.agy_models, stop, agy::read_models_until(cwd, stop)).await),
                _ => None,
            }
        };
        let (codex, antigravity) = join(codex, agy).await;
        text_of(&Models { codex, antigravity })
    }

    fn get(&self, params: &Value) -> Answer {
        let after = params["afterSeq"].as_f64().unwrap_or(0.0).floor() as i64;
        let id = self.named(params)?;
        self.read(id, |m| text_of(&Snapshot::new(m, after, now())))?
    }

    async fn start(self: &Rc<Self>, params: &Value) -> Answer {
        let repository = repository_of(params).await?;
        self.look_at_all().map_err(failed)?;
        {
            let mut s = self.state.borrow_mut();
            s.sync_active();
            if s.active.is_some() {
                return refuse(ANOTHER_ACTIVE);
            }
        }
        let t = now();
        let meeting = Meeting {
            repository,
            ..new_meeting(params, t)?
        };
        self.store.ensure_dirs().map_err(failed)?;
        let id = meeting.id.clone();
        {
            let mut s = self.state.borrow_mut();
            s.lives.push(Live::new(meeting, None));
            s.active = Some(id.clone());
        }
        self.save(&id);
        self.ensure_loop(&id);
        self.snapshot(&id, t)
    }

    fn send(self: &Rc<Self>, params: &Value) -> Answer {
        if !params.is_object() {
            return refuse("発言の内容が正しくありません。");
        }
        let id = self.named(params)?;
        if self.read(id, Meeting::is_past_discussion)? {
            return refuse("議事録の作成が始まったため、発言できません。");
        }
        let text = trim(params["text"].as_str().unwrap_or_default());
        if text.is_empty() {
            return refuse("発言を入力してください。");
        }
        if text.chars().count() > MAX_MESSAGE_CHARS {
            return refuse(format!("発言は {MAX_MESSAGE_CHARS} 文字以内にしてください。"));
        }
        self.claim_active(id)?;
        let t = now();
        self.stop_hand_timer(id);
        self.change(id, |m| {
            m.push(t, Said::Human { text: text.to_owned() });
            m.mention_chain_count = 0;
            // Sending lowers the hand and ends the pause of the button.
            m.hand_raised = None;
            m.manual_paused = false;
            if m.system_paused_reason == Some(SystemPause::Restarted) {
                m.system_paused_reason = None;
            }
            unpause(m, t);
        });
        self.go_on(id);
        self.snapshot(id, t)
    }

    fn hand_raise(self: &Rc<Self>, params: &Value) -> Answer {
        if !params.is_object() {
            return refuse("挙手の指定が正しくありません。");
        }
        let id = self.named(params)?;
        let t = now();
        if self.read(id, Meeting::is_past_discussion)? {
            return self.snapshot(id, t);
        }
        let source = match params["source"].as_str() {
            Some("button") => HandSource::Button,
            _ => HandSource::Typing,
        };
        if params["raised"] == true {
            self.arm_hand_timer(id);
            self.change(id, |m| {
                // One raised with the button stays so while its owner types.
                let source = match &m.hand_raised {
                    Some(h) if h.source == HandSource::Button => HandSource::Button,
                    _ => source,
                };
                m.hand_raised = Some(HandRaised { source, updated_at: t });
                m.updated_at = t;
                pause_when_silent(m, t);
            });
        } else {
            // An empty box lowers only the hand that typing raised.
            let lowers = self.with(id, |m| {
                (m.hand_raised.as_ref()).is_some_and(|h| source == HandSource::Button || h.source == HandSource::Typing)
            });
            if lowers == Some(true) {
                self.stop_hand_timer(id);
            }
            self.change(id, |m| {
                if lowers == Some(true) {
                    m.hand_raised = None;
                    m.updated_at = t;
                    unpause(m, t);
                }
            });
        }
        self.go_on(id);
        self.snapshot(id, t)
    }

    fn pause(self: &Rc<Self>, params: &Value) -> Answer {
        let id = self.named(params)?;
        let t = now();
        if !self.read(id, Meeting::is_past_discussion)? {
            self.change(id, |m| {
                m.manual_paused = true;
                m.updated_at = t;
                pause_when_silent(m, t);
            });
        }
        self.snapshot(id, t)
    }

    fn resume(self: &Rc<Self>, params: &Value) -> Answer {
        let id = self.named(params)?;
        let t = now();
        if self.read(id, Meeting::is_past_discussion)? {
            return self.snapshot(id, t);
        }
        if self.read(id, |m| {
            m.system_paused_reason == Some(SystemPause::TooFewAis) && m.active().count() <= 1
        })? {
            return refuse(
                "参加できる AI が 1 体以下のため再開できません。退席した AI を戻すか、まとめに入ってください。",
            );
        }
        self.claim_active(id)?;
        self.stop_hand_timer(id);
        self.change(id, |m| {
            m.manual_paused = false;
            m.hand_raised = None;
            m.system_paused_reason = None;
            m.paused = false;
            m.start_timer(t);
            m.updated_at = t;
        });
        self.go_on(id);
        self.snapshot(id, t)
    }

    fn wrap_up(self: &Rc<Self>, params: &Value) -> Answer {
        let id = self.named(params)?;
        let t = now();
        if self.read(id, |m| m.status == Status::Closing || m.is_past_discussion())? {
            return self.snapshot(id, t);
        }
        self.claim_active(id)?;
        self.stop_hand_timer(id);
        self.change(id, |m| {
            m.wrap_up_requested = true;
            m.manual_paused = false;
            m.hand_raised = None;
            m.system_paused_reason = None;
            m.paused = false;
            m.updated_at = t;
        });
        self.go_on(id);
        self.snapshot(id, t)
    }

    fn rejoin(self: &Rc<Self>, params: &Value) -> Answer {
        if !params.is_object() {
            return refuse("指定が正しくありません。");
        }
        let id = self.named(params)?;
        let t = now();
        let who = params["participantId"].as_str().unwrap_or_default();
        match self.read(id, |m| m.participant(who).map(Participant::is_active))? {
            None => return refuse("指定された参加 AI が見つかりません。"),
            Some(true) => return self.snapshot(id, t),
            Some(false) => {}
        }
        if !self.read(id, Meeting::is_past_discussion)? {
            self.claim_active(id)?;
        }
        self.change(id, |m| {
            if let Some(p) = m.participant_mut(who) {
                p.status = Presence::Active;
                p.consecutive_failures = 0;
                p.departed_reason = None;
                let text = format!("{} が会議に戻りました。", p.name);
                m.push_system(t, text, Some(who.to_owned()));
            }
            let spoke_in_closing = m.entries.iter().any(|e| {
                matches!(
                    &e.what,
                    Said::Ai {
                        participant_id,
                        stage: Status::Closing,
                        ..
                    } if participant_id == who
                )
            });
            if !spoke_in_closing {
                m.closing_done_ids.retain(|d| d != who);
            }
            if m.system_paused_reason == Some(SystemPause::TooFewAis) && m.active().count() >= 2 {
                m.system_paused_reason = None;
                unpause(m, t);
            }
        });
        if self.read(id, Meeting::is_past_discussion)? {
            self.wake(id);
        } else {
            self.go_on(id);
        }
        self.snapshot(id, t)
    }

    fn retry_minutes(self: &Rc<Self>, params: &Value) -> Answer {
        let id = self.named(params)?;
        if self.read(id, |m| m.status != Status::Minutes)? {
            return refuse("議事録の再生成は議事録作成段階でのみ行えます。");
        }
        self.claim_active(id)?;
        if !self.read(id, |m| m.generating_minutes)? {
            self.change(id, |m| {
                m.minutes_error = None;
                m.updated_at = now();
            });
            self.ensure_loop(id);
        }
        self.snapshot(id, now())
    }

    fn remove(&self, params: &Value) -> Answer {
        let id = self.named(params)?;
        {
            let s = &mut *self.state.borrow_mut();
            for mut live in s.lives.extract_if(.., |l| l.meeting.id == id) {
                live.stop();
            }
            s.removed.insert(id.to_owned());
            if s.active.as_deref() == Some(id) {
                s.active = None;
            }
            s.sync_active();
        }
        self.store.remove(id).map_err(failed)?;
        text_of(&json!({ "id": id }))
    }

    /// Ends all that goes on, and waits for the CLIs to end.
    pub async fn stop(&self) {
        self.is_stopped.set(true);
        self.abort.stop();
        self.state.borrow_mut().lives.iter_mut().for_each(Live::stop);
        work::all_ended(STOP_LIMIT).await;
    }

    // ---- how a meeting goes on ----

    fn ensure_loop(self: &Rc<Self>, id: &str) {
        let starts = self.live(id, |l| {
            let starts = !l.is_running && l.meeting.status != Status::Finished;
            l.is_running |= starts;
            starts
        });
        if starts != Some(true) {
            return;
        }
        // What asked for the minutes again is told that they are being written.
        let is_writing = self.with(id, |m| m.status == Status::Minutes) == Some(true) && self.begin_minutes(id);
        let (engine, id) = (self.clone(), id.to_owned());
        work::start(async move {
            engine.run_meeting(&id, is_writing).await;
            engine.live(&id, |l| l.is_running = false);
        });
    }

    /// The meeting from where it is to its end; none when it is gone.
    async fn run_meeting(self: &Rc<Self>, id: &str, is_writing: bool) -> Option<()> {
        let status = |id| self.with(id, |m| m.status);
        if status(id)? == Status::Opening {
            self.run_opening(id).await?;
        }
        if status(id)? == Status::Discussing {
            self.run_discussion(id).await?;
        }
        if status(id)? == Status::Closing {
            self.run_closing(id).await?;
        }
        if is_writing || (status(id)? == Status::Minutes && self.begin_minutes(id)) {
            self.write_minutes(id).await?;
        }
        Some(())
    }

    /// Waits while something holds the meeting; being told to wrap up ends the wait of the discussion.
    async fn wait_while_paused(self: &Rc<Self>, id: &str, until_wrap_up: bool) -> Option<()> {
        loop {
            let (wants_pause, paused, wraps_up) =
                self.with(id, |m| (m.wants_pause(), m.paused, m.wrap_up_requested))?;
            if until_wrap_up && wraps_up {
                return Some(());
            }
            if !wants_pause {
                if paused {
                    self.change(id, |m| unpause(m, now()))?;
                }
                return Some(());
            }
            if !paused {
                self.change(id, |m| {
                    m.stop_timer(now());
                    m.paused = true;
                    m.updated_at = now();
                })?;
            }
            self.wait_for_wake(id).await;
        }
    }

    async fn ask(&self, id: &str, ask: Ask<'_>) -> Outcome {
        let Some(stop) = self.live(id, |l| l.abort.clone()) else {
            return Err(Failure::stopped());
        };
        cli::ask(ask, &self.store.work_dir, &stop).await
    }

    async fn ask_router(&self, id: &str, prompt: String) -> Outcome {
        let Some(config) = self.with(id, |m| m.router.clone()) else {
            return Err(Failure::stopped());
        };
        let ask = Ask {
            config: &config,
            prompt,
            timeout_ms: TURN_TIMEOUT_MS,
            web_search: false,
        };
        self.ask(id, ask).await
    }

    /// Asks a participant to speak, and once more when what it says is not of the shape it was asked for.
    async fn ask_participant(&self, id: &str, config: &ModelConfig, prompt: String) -> Result<Turn, Failure> {
        let first = Ask {
            config,
            prompt: prompt.clone(),
            timeout_ms: TURN_TIMEOUT_MS,
            web_search: false,
        };
        if let Some(turn) = cli::parse_turn(&self.ask(id, first).await?) {
            return Ok(turn);
        }
        if self.with(id, |m| m.wrap_up_requested && m.status != Status::Closing) != Some(false) {
            return Err(Failure::error("応答の形式が崩れていました"));
        }
        let again = format!(
            "{prompt}\n\n前回の応答は指定の JSON 形式ではありませんでした。必ず {} の形の JSON オブジェクトのみを返してください。",
            r#"{"speech": "...", "monologue": null, "research": null}"#
        );
        let retry = Ask {
            config,
            prompt: again,
            timeout_ms: TURN_TIMEOUT_MS,
            web_search: false,
        };
        cli::parse_turn(&self.ask(id, retry).await?).ok_or_else(|| Failure::error("応答の形式が崩れていました"))
    }

    async fn read_code(&self, id: &str, reader: &ModelConfig, prompt: String, timeout_ms: u32) -> Outcome {
        let repository = self.with(id, |m| m.repository.clone()).flatten();
        let (Some(repository), Some(stop)) = (repository, self.live(id, |l| l.abort.clone())) else {
            return Err(Failure::stopped());
        };
        cli::read_code(reader, prompt, timeout_ms, &repository, &stop).await
    }

    // ---- the opening round ----

    async fn run_opening(self: &Rc<Self>, id: &str) -> Option<()> {
        self.wait_while_paused(id, true).await?;
        if self.with(id, |m| m.wrap_up_requested)? {
            return self.enter_closing(id, None);
        }
        if self.with(id, |m| m.opening_prompts.is_empty())? {
            self.read_notes(id).await?;
            self.wait_while_paused(id, true).await?;
            if self.with(id, |m| m.wrap_up_requested)? {
                return self.enter_closing(id, None);
            }
            self.read_occasion(id).await?;
        }
        self.wait_while_paused(id, true).await?;
        if self.with(id, |m| m.wrap_up_requested)? {
            return self.enter_closing(id, None);
        }

        let turns: Vec<(String, ModelConfig, String)> = self.with(id, |m| {
            let turns = m.active().filter(|p| !m.opening_done_ids.contains(&p.id)).map(|p| {
                let start = m.opening_prompts.get(&p.id).map_or(DEFAULT_STARTS[0], |q| q);
                (p.id.clone(), p.config.clone(), prompts::opening_turn(m, p, start))
            });
            turns.collect()
        })?;
        if !turns.is_empty() {
            self.change(id, |m| {
                m.start_timer(now());
                m.speaking_participant_ids = turns.iter().map(|(who, ..)| who.clone()).collect();
                m.updated_at = now();
            })?;
            // All at once, each shown as it comes.
            join_all(turns.into_iter().map(|(who, config, prompt)| async move {
                let turn = self.ask_participant(id, &config, prompt).await;
                self.end_opening_turn(id, &who, turn)
            }))
            .await;
        }

        if self.with(id, |m| {
            m.speaking_participant_ids.clear();
            m.is_over(now())
        })? {
            return self.enter_closing(id, None);
        }
        self.change(id, |m| {
            pause_for_too_few(m, now());
            m.status = Status::Discussing;
            m.updated_at = now();
        })
    }

    /// Has the code read that the topic is about, if the meeting has a repository.
    async fn read_notes(self: &Rc<Self>, id: &str) -> Option<()> {
        let asked = self.change(id, |m| {
            let repository = m.repository.clone().filter(|_| m.code_notes.is_none())?;
            let name = repository_name(&repository);
            let text = format!("リポジトリ「{name}」のコードを読んでいます。1 分ほどかかります。");
            m.push_system(now(), text, None);
            Some((code_reader(m, None), prompts::read_notes(&m.topic, &repository)))
        })?;
        let Some((reader, prompt)) = asked else { return Some(()) };
        let notes = self.read_code(id, &reader, prompt, CODE_NOTES_TIMEOUT_MS).await;
        self.change(id, |m| match notes {
            Ok(notes) => {
                // Asked for the notes alone, Claude may still tell first that it is done with them.
                let from = notes.find(prompts::NOTES_BEGIN).unwrap_or_default();
                m.code_notes = Some(js_head(&notes[from..], MAX_CODE_NOTES_CHARS));
            }
            Err(failure) => code_failed(m, &failure, now()),
        })
    }

    /// Has the router read what kind of talk the topic is for, and give each participant something to begin with.
    async fn read_occasion(self: &Rc<Self>, id: &str) -> Option<()> {
        let (prompt, count) = self.with(id, |m| {
            let count = m.participants.len();
            (prompts::opening_occasion(m, count), count)
        })?;
        let answer = self.ask_router(id, prompt).await;
        let read = cli::parse_opening_occasion(&answer.unwrap_or_default(), count);
        let usual = || {
            let starts = DEFAULT_STARTS.iter().take(count).map(|s| Start {
                text: (*s).to_owned(),
                search: None,
            });
            starts.collect()
        };
        let mut starts = read.starts.unwrap_or_else(usual);
        shuffle(&mut starts, self.random);
        let searches: Vec<(String, String)> = self.change(id, |m| {
            let ids = m.participants.iter().map(|p| p.id.clone());
            let searches = ids
                .clone()
                .zip(&starts)
                .filter_map(|(who, s)| Some((who, s.search.clone()?)));
            let searches = searches.take(prompts::first_searches(count)).collect();
            m.opening_prompts = ids.zip(starts.iter().map(|s| s.text.clone())).collect();
            m.occasion = read.text;
            m.for_ideas = read.for_ideas;
            if m.wrap_up_requested { Vec::new() } else { searches }
        })?;
        for (who, query) in searches {
            self.start_research(id, &who, query, false)?;
        }
        Some(())
    }

    fn end_opening_turn(self: &Rc<Self>, id: &str, who: &str, turn: Result<Turn, Failure>) -> Option<()> {
        let t = now();
        let research = self.change(id, |m| {
            m.speaking_participant_ids.retain(|s| s != who);
            let turn = match turn {
                Ok(turn) => turn,
                Err(failure) => {
                    skip_turn(m, who, &failure, t);
                    pause_if_waiting(m, t);
                    return None;
                }
            };
            count_turn(m, who);
            m.ai_turn_count += 1;
            m.opening_done_ids.push(who.to_owned());
            m.last_speaker_id = Some(who.to_owned());
            m.consecutive_speak_count = 1;
            let code = turn.code.filter(|_| may_look_into_code(m, who, t));
            let research = (turn.research).filter(|_| code.is_none() && may_research(m, who, t));
            let said = Said::Ai {
                participant_id: who.to_owned(),
                stage: Status::Opening,
                phase: Some(m.phase(t)),
                speech: turn.speech,
                monologue: turn.monologue,
                research_query: research.clone(),
                code_query: code.clone(),
                sources: turn.sources,
            };
            m.push(t, said);
            pause_if_waiting(m, t);
            wanted(code, research)
        })?;
        if let Some((query, in_code)) = research {
            self.start_research(id, who, query, in_code)?;
        }
        Some(())
    }

    // ---- the discussion ----

    async fn run_discussion(self: &Rc<Self>, id: &str) -> Option<()> {
        while self.with(id, |m| m.status == Status::Discussing)? {
            self.wait_while_paused(id, true).await?;
            if self.with(id, |m| m.is_over(now()))? {
                return self.enter_closing(id, None);
            }
            let was_told = self.with(id, |m| m.system_paused_reason == Some(SystemPause::TooFewAis))?;
            if self.with(id, |m| pause_for_too_few(m, now()))? {
                if !was_told {
                    self.save(id);
                }
                continue;
            }
            let eligible: Vec<Participant> = self.with(id, |m| {
                m.active().filter(|p| p.researching.is_none()).cloned().collect()
            })?;
            if eligible.is_empty() {
                // All of them search: until one is back.
                self.wait_for_wake(id).await;
                continue;
            }
            self.with(id, |m| m.start_timer(now()))?;
            let Some(picked) = self.pick_speaker(id, eligible).await? else {
                continue;
            };
            if self.with(id, |m| m.wrap_up_requested)? {
                return self.enter_closing(id, None);
            }
            if self.with(id, |m| m.wants_pause())? {
                continue;
            }
            self.discussion_turn(id, picked).await?;
        }
        Some(())
    }

    async fn discussion_turn(self: &Rc<Self>, id: &str, picked: Picked) -> Option<()> {
        let who = picked.id.as_str();
        let t = now();
        let (config, prompt, can_research, can_look_into_code) = self.change(id, |m| {
            m.speaking_participant_ids = vec![who.to_owned()];
            m.updated_at = t;
            let can_research = picked.research.is_none() && may_research(m, who, t);
            let can_look_into_code = picked.research.is_none() && may_look_into_code(m, who, t);
            let options = TurnOptions {
                router_prompt: picked.router_prompt.as_deref(),
                pending_research: picked.research.as_ref(),
                is_closing: false,
                seeks_more_ideas: false,
                can_research,
                can_look_into_code,
            };
            let p = m.participant(who)?;
            Some((
                p.config.clone(),
                prompts::discussion_turn(m, p, t, &options),
                can_research,
                can_look_into_code,
            ))
        })??;
        let turn = self.ask_participant(id, &config, prompt).await;

        let t = now();
        let research = self.change(id, |m| {
            m.speaking_participant_ids.clear();
            let turn = match turn {
                Ok(turn) => turn,
                Err(failure) => {
                    // When it leaves (or after three failures in a row), `depart` drops its pending research.
                    skip_turn(m, who, &failure, t);
                    pause_if_waiting(m, t);
                    return None;
                }
            };
            if let Some(told) = &picked.research {
                m.pending_research.remove(who);
                if told.in_code && told.failure.is_none() {
                    add_to_notes(m, told);
                }
            }
            count_turn(m, who);
            m.ai_turn_count += 1;
            if m.last_speaker_id.as_deref() == Some(who) {
                m.consecutive_speak_count += 1;
            } else {
                m.last_speaker_id = Some(who.to_owned());
                m.consecutive_speak_count = 1;
            }
            let code = turn.code.filter(|_| can_look_into_code);
            let research = turn.research.filter(|_| can_research && code.is_none());
            let found = picked.research.map(|r| r.sources).filter(|s| !s.is_empty());
            let said = Said::Ai {
                participant_id: who.to_owned(),
                stage: Status::Discussing,
                phase: Some(m.phase(t)),
                speech: turn.speech,
                monologue: turn.monologue,
                research_query: research.clone(),
                code_query: code.clone(),
                sources: turn.sources.or(found),
            };
            m.push(t, said);
            pause_if_waiting(m, t);
            wanted(code, research)
        })?;
        if let Some((query, in_code)) = research {
            self.start_research(id, who, query, in_code)?;
        }
        Some(())
    }

    /// Who speaks next: the one whose search is back, the one who was called by name, or the one the router says.
    async fn pick_speaker(self: &Rc<Self>, id: &str, eligible: Vec<Participant>) -> Option<Option<Picked>> {
        let back = self.with(id, |m| {
            let found = eligible
                .iter()
                .filter_map(|p| Some((p, m.pending_research.get(&p.id)?)));
            let (p, research) = found.min_by_key(|(_, r)| r.finished_at)?;
            let picked = Picked {
                id: p.id.clone(),
                router_prompt: None,
                research: Some(research.clone()),
            };
            m.mention_chain_count = 0;
            Some(picked)
        })?;
        if back.is_some() {
            return Some(back);
        }

        // Nobody has three turns of its own in a row while another can speak.
        let (last, count) = self.with(id, |m| (m.last_speaker_id.clone(), m.consecutive_speak_count))?;
        let is_over = |p: &Participant| last.as_deref() == Some(&p.id) && count >= MAX_CONSECUTIVE_SPEAKS;
        let under: Vec<Participant> = eligible.iter().filter(|p| !is_over(p)).cloned().collect();
        if under.is_empty() && self.with(id, |m| is_searching(m) && !has_just_heard(m))? {
            // It does not talk to itself while the others search: until one is back.
            self.wait_for_wake(id).await;
            return Some(None);
        }
        let pool = if under.is_empty() { eligible } else { under };
        let speaks = |p: &Participant, router_prompt| {
            Some(Some(Picked {
                id: p.id.clone(),
                router_prompt,
                research: None,
            }))
        };

        let called = self.with(id, |m| {
            let called = (m.mention_chain_count < MAX_MENTION_CHAIN)
                .then(|| mentioned(m, &pool))
                .flatten();
            m.mention_chain_count = if called.is_some() { m.mention_chain_count + 1 } else { 0 };
            called
        })?;
        if let Some(p) = called {
            return speaks(p, None);
        }

        let (before, prompt, may_wait, may_end) = self.with(id, |m| {
            let (may_wait, may_end) = (may_wait_for_reply(m), may_end(m));
            (
                (m.last_seq(), m.pending_research.len()),
                prompts::router(m, &pool, now(), may_wait, may_end),
                may_wait,
                may_end,
            )
        })?;
        let answer = self.ask_router(id, prompt).await;
        if self.with(id, |m| {
            (m.last_seq(), m.pending_research.len()) != before || m.wants_pause() || m.wrap_up_requested
        })? {
            return Some(None);
        }
        if let Some((next, prompt)) = answer.ok().and_then(|text| cli::parse_router(&text)) {
            if may_wait && next == prompts::HUMAN {
                self.wait_for_reply(id).await?;
                return Some(None);
            }
            if may_end && next == prompts::END {
                self.enter_closing(id, Some(TALKED_OUT))?;
                return Some(None);
            }
            let by_name = |p: &&Participant| p.name.to_lowercase() == next.to_lowercase();
            if let Some(p) = pool.iter().find(|p| p.id == next).or_else(|| pool.iter().find(by_name)) {
                return speaks(p, prompt);
            }
        }
        match least_spoken(&pool) {
            Some(p) => speaks(p, None),
            None => Some(None),
        }
    }

    /// Stops the clock until the person says something, or does anything else with the meeting; for a while only, so
    /// that it comes to its end with nobody there.
    async fn wait_for_reply(self: &Rc<Self>, id: &str) -> Option<()> {
        let (asked, minutes, until) = self.change(id, |m| {
            let t = now();
            let has_spoken = m.entries.iter().any(|e| matches!(e.what, Said::Human { .. }));
            let minutes = if has_spoken {
                REPLY_MINUTES_OF_ONE_WHO_SPOKE
            } else {
                REPLY_MINUTES
            };
            m.stop_timer(t);
            let text = format!("{WAITS_FOR_REPLY}{minutes} 分たっても無ければ、そのまま続けます。");
            m.push_system(t, text, None);
            (m.last_seq(), minutes, t + minutes * 60_000)
        })?;
        let limit = Duration::from_secs(minutes.unsigned_abs() * 60);
        let timer = self.after(limit, id, |engine, id| engine.wake(id));
        while self.with(id, |m| {
            now() < until && m.last_seq() == asked && !m.wants_pause() && !m.wrap_up_requested
        })? {
            self.wait_for_wake(id).await;
        }
        timer.stop();
        self.change(id, |m| {
            if m.last_seq() == asked && !m.wants_pause() && !m.wrap_up_requested {
                m.push_system(now(), NO_REPLY.into(), None);
            }
        })
    }

    /// Searches the Web, or looks into the code, beside the discussion for the one who asked for it, who speaks next
    /// once it is done.
    fn start_research(self: &Rc<Self>, id: &str, who: &str, query: String, in_code: bool) -> Option<()> {
        let (config, prompt) = self.change(id, |m| {
            let t = now();
            if in_code {
                m.code_lookup_count += 1;
            } else {
                m.research_count += 1;
            }
            m.updated_at = t;
            let p = m.participant_mut(who)?;
            p.researching = Some(Researching {
                query: query.clone(),
                in_code,
                started_at: t,
            });
            let p = m.participant(who)?;
            Some(match &m.repository {
                Some(repository) if in_code => (
                    code_reader(m, Some(who)),
                    prompts::look_into_code(m, repository, &p.name, &query),
                ),
                _ => (p.config.clone(), prompts::research(&m.topic, &p.name, &query)),
            })
        })??;
        let (engine, id, who) = (self.clone(), id.to_owned(), who.to_owned());
        work::start(async move {
            let outcome = if in_code {
                engine.read_code(&id, &config, prompt, RESEARCH_TIMEOUT_MS).await
            } else {
                let ask = Ask {
                    config: &config,
                    prompt,
                    timeout_ms: RESEARCH_TIMEOUT_MS,
                    web_search: true,
                };
                engine.ask(&id, ask).await
            };
            engine.end_research(&id, &who, query, in_code, outcome);
        });
        Some(())
    }

    fn end_research(self: &Rc<Self>, id: &str, who: &str, query: String, in_code: bool, outcome: Outcome) {
        let t = now();
        let is_back = self.change(id, |m| {
            if let Some(p) = m.participant_mut(who) {
                p.researching = None;
            }
            let (found, failure) = match outcome {
                Err(f) if f.kind == FailureKind::CommandViolation => {
                    depart(m, who, &f.reason, t);
                    return false;
                }
                // Too late: the last round has begun.
                _ if m.status == Status::Closing || m.is_past_discussion() => return false,
                Ok(text) => (Some(cli::parse_research(&text)), None),
                Err(f) => {
                    if in_code {
                        code_failed(m, &f, t);
                    }
                    (None, Some(f.reason))
                }
            };
            let research = PendingResearch {
                query,
                in_code,
                found: found.as_ref().is_some_and(|f| f.found),
                summary: found.as_ref().map(|f| f.summary.clone()).unwrap_or_default(),
                sources: found.map(|f| f.sources).unwrap_or_default(),
                failure,
                finished_at: t,
            };
            m.pending_research.insert(who.to_owned(), research);
            m.updated_at = t;
            true
        });
        if is_back == Some(true) {
            self.wake(id);
        }
    }

    // ---- the last round ----

    fn enter_closing(self: &Rc<Self>, id: &str, why: Option<&str>) -> Option<()> {
        self.change(id, |m| {
            let t = now();
            m.stop_timer(t);
            m.status = Status::Closing;
            // An AI that left in the opening round may have set it: nothing waits for another from here on.
            if m.system_paused_reason == Some(SystemPause::TooFewAis) {
                m.system_paused_reason = None;
            }
            m.pending_research.clear();
            for p in &mut m.participants {
                p.researching = None;
            }
            let why = if let Some(why) = why {
                why
            } else if m.wrap_up_requested {
                "まとめに入ります（ラスト1周）。"
            } else if m.remaining_ms(t) <= 0 {
                "制限時間に達したため、ラスト1周に入ります。"
            } else {
                "発言数の上限に達したため、ラスト1周に入ります。"
            };
            m.push_system(t, why.into(), None);
        })
    }

    /// Each speaks once more, those who spoke least first; in a talk for ideas, once one has looked for more of them.
    /// People can still pause it, speak and bring back departed AIs.
    async fn run_closing(self: &Rc<Self>, id: &str) -> Option<()> {
        loop {
            self.wait_while_paused(id, false).await?;
            let next = self.with(id, |m| {
                if m.for_ideas && !m.sought_more_ideas {
                    // Claude, if it is there: of the models tried, not all went further apart when told to
                    // (arXiv:2612.11008).
                    let who = m
                        .active()
                        .min_by_key(|p| (p.config.agent != Agent::Claude, p.turn_count));
                    return who.map(|p| (p.id.clone(), true));
                }
                m.active()
                    .filter(|p| !m.closing_done_ids.contains(&p.id))
                    .min_by_key(|p| p.turn_count)
                    .map(|p| (p.id.clone(), false))
            })?;
            let Some((who, seeks_more_ideas)) = next else { break };
            self.closing_turn(id, &who, seeks_more_ideas).await?;
        }
        self.wait_while_paused(id, false).await?;
        self.stop_hand_timer(id);
        self.change(id, |m| {
            m.status = Status::Minutes;
            m.manual_paused = false;
            m.hand_raised = None;
            m.system_paused_reason = None;
            m.paused = false;
            m.updated_at = now();
        })
    }

    async fn closing_turn(self: &Rc<Self>, id: &str, who: &str, seeks_more_ideas: bool) -> Option<()> {
        let t = now();
        let (config, prompt) = self.change(id, |m| {
            m.speaking_participant_ids = vec![who.to_owned()];
            m.updated_at = t;
            let options = TurnOptions {
                is_closing: !seeks_more_ideas,
                seeks_more_ideas,
                ..TurnOptions::default()
            };
            let p = m.participant(who)?;
            Some((p.config.clone(), prompts::discussion_turn(m, p, t, &options)))
        })??;
        let turn = self.ask_participant(id, &config, prompt).await;
        let t = now();
        self.change(id, |m| {
            m.speaking_participant_ids.clear();
            if seeks_more_ideas {
                m.sought_more_ideas = true;
            } else {
                m.closing_done_ids.push(who.to_owned());
            }
            let turn = match turn {
                Ok(turn) => turn,
                Err(failure) => {
                    skip_turn(m, who, &failure, t);
                    pause_if_waiting(m, t);
                    return;
                }
            };
            count_turn(m, who);
            let said = Said::Ai {
                participant_id: who.to_owned(),
                stage: if seeks_more_ideas {
                    Status::Discussing
                } else {
                    Status::Closing
                },
                phase: seeks_more_ideas.then_some(Phase::Late),
                speech: turn.speech,
                monologue: turn.monologue,
                research_query: None,
                code_query: None,
                sources: None,
            };
            m.push(t, said);
            pause_if_waiting(m, t);
        })
    }

    // ---- the minutes ----

    /// Whether they are to be written: they may have been when the part before ended.
    fn begin_minutes(self: &Rc<Self>, id: &str) -> bool {
        let is_new = self.change(id, |m| {
            let is_new = m.minutes.is_none();
            if is_new {
                m.generating_minutes = true;
                m.minutes_error = None;
                m.updated_at = now();
            } else {
                m.status = Status::Finished;
                m.finished_at.get_or_insert_with(now);
            }
            is_new
        });
        if is_new == Some(false) {
            self.end_active(id);
        }
        is_new == Some(true)
    }

    /// Another meeting can begin, unless an unfinished one remains.
    fn end_active(&self, id: &str) {
        let mut s = self.state.borrow_mut();
        if s.active.as_deref() == Some(id) {
            s.active = None;
        }
        s.sync_active();
    }

    async fn write_minutes(self: &Rc<Self>, id: &str) -> Option<()> {
        let (config, prompt) = self.with(id, |m| (m.minutes_writer.clone(), prompts::minutes(m)))?;
        let outcome = if config.agent == Agent::Antigravity {
            let stop = self.live(id, |l| l.abort.clone())?;
            agy::write_minutes(&config, &prompt, &self.store.agy_dir, MINUTES_TIMEOUT_MS, &stop).await
        } else {
            let ask = Ask {
                config: &config,
                prompt,
                timeout_ms: MINUTES_TIMEOUT_MS,
                web_search: false,
            };
            self.ask(id, ask).await
        };
        let is_done = self.change(id, |m| {
            let t = now();
            m.generating_minutes = false;
            m.updated_at = t;
            match outcome {
                Ok(text) => {
                    m.minutes = Some(cli::unwrap_markdown_fence(&text).to_owned());
                    m.minutes_error = None;
                    m.status = Status::Finished;
                    m.finished_at = Some(t);
                    true
                }
                Err(failure) => {
                    m.minutes_error = Some(failure.reason);
                    false
                }
            }
        })?;
        if is_done {
            self.end_active(id);
        }
        Some(())
    }
}

/// Pauses at once when nobody speaks; else the turn under way ends first.
fn pause_when_silent(m: &mut Meeting, t: i64) {
    if m.speaking_participant_ids.is_empty() && !m.paused {
        m.stop_timer(t);
        m.paused = true;
    }
}

/// Applies a pause or raised hand that arrived while turns were under way, once the last speaker finishes.
fn pause_if_waiting(m: &mut Meeting, t: i64) {
    if m.speaking_participant_ids.is_empty() && m.wants_pause() && (m.status == Status::Closing || !m.wrap_up_requested)
    {
        m.stop_timer(t);
        m.paused = true;
    }
}

/// The models `read` gives, kept for a while and shared across concurrent callers. None are not kept.
async fn kept(models: &KeptModels, stop: &Stop, read: impl Future<Output = Vec<ModelInfo>>) -> Vec<ModelInfo> {
    let existing = {
        let cache = models.borrow();
        if let Some((at, known)) = &cache.known
            && now().saturating_sub(*at) < MODELS_TTL_MS
        {
            return known.clone();
        }
        cache.in_flight.clone()
    };
    if let Some(flight) = existing {
        flight.done.stopped().await;
        return flight.result.borrow().clone();
    }
    let flight = Rc::new(InFlightModels {
        done: Stop::new(),
        result: RefCell::default(),
    });
    models.borrow_mut().in_flight = Some(flight.clone());
    let read = read.await;
    *flight.result.borrow_mut() = read.clone();
    {
        let mut cache = models.borrow_mut();
        if !read.is_empty() && !stop.is_stopped() {
            cache.known = Some((now(), read.clone()));
        }
        cache.in_flight = None;
    }
    flight.done.stop();
    read
}
