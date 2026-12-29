// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A meeting, as the daemon part keeps it in its file, and what its methods give to the hub part.

use std::collections::BTreeMap;

use gasho_plugin::js;
use gasho_plugin::text::js_head;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

pub const MIN_PARTICIPANTS: usize = 2;
pub const MAX_PARTICIPANTS: usize = 5;

pub const DEFAULT_DURATION_MINUTES: i64 = 15;
pub const MIN_DURATION_MINUTES: i64 = 1;
pub const MAX_DURATION_MINUTES: i64 = 180;

pub const DEFAULT_MAX_TURNS: i64 = 80;
pub const MIN_MAX_TURNS: i64 = 4;
pub const MAX_MAX_TURNS: i64 = 500;

pub const MAX_TOPIC_CHARS: usize = 4000;
pub const MAX_MESSAGE_CHARS: usize = 4000;

pub const MAX_RESEARCH_PER_MEETING: i64 = 15;
/// How often the code of the repository is looked into, beside the searches of the Web.
pub const MAX_CODE_LOOKUPS_PER_MEETING: i64 = 15;
pub const MAX_CONSECUTIVE_SPEAKS: i64 = 2;
pub const MAX_MENTION_CHAIN: i64 = 4;
pub const MAX_CONSECUTIVE_FAILURES: i64 = 3;
pub const MAX_SOURCES: usize = 3;

pub const HAND_RAISE_TIMEOUT_MS: u32 = 30_000;
/// How many minutes the meeting waits for what the person says before it goes on without: one who spoke in it is more
/// likely there.
pub const REPLY_MINUTES: i64 = 2;
pub const REPLY_MINUTES_OF_ONE_WHO_SPOKE: i64 = 10;
pub const TURN_TIMEOUT_MS: u32 = 60_000;
pub const RESEARCH_TIMEOUT_MS: u32 = 120_000;
/// For what is read of the code before the talk, and how much of it is kept.
pub const MAX_CODE_NOTES_CHARS: usize = 6000;
pub const CODE_NOTES_TIMEOUT_MS: u32 = 240_000;
pub const MINUTES_TIMEOUT_MS: u32 = 120_000;

/// A field that is not there, or null, is as a new meeting has it. One of another type makes the file none that can be
/// read, so that what it holds is not lost by writing the meeting again.
fn or_default<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(d: D) -> Result<T, D::Error> {
    Ok(Option::deserialize(d)?.unwrap_or_default())
}

/// What only a meeting with a repository, or one for ideas, has is not written for the others.
fn is_usual<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    #[default]
    Claude,
    Codex,
    /// For the minutes only.
    Antigravity,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Opening,
    Discussing,
    Closing,
    Minutes,
    // Of a file that does not say: nothing goes on by itself.
    #[default]
    Finished,
}

/// Where in the discussion an utterance was, by the time used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Early,
    Mid,
    Late,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Presence {
    #[default]
    Active,
    Departed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SystemPause {
    TooFewAis,
    Restarted,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HandSource {
    #[default]
    Typing,
    Button,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelConfig {
    #[serde(default, deserialize_with = "or_default")]
    pub agent: Agent,
    /// The CLI's model argument ("opus", "gpt-5.4", …); empty for the CLI's own.
    #[serde(default, deserialize_with = "or_default")]
    pub model: String,
    #[serde(default, deserialize_with = "or_default")]
    pub model_label: String,
    /// "low", "medium", "high", …; empty for the CLI's own.
    #[serde(default, deserialize_with = "or_default")]
    pub effort: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Researching {
    #[serde(default, deserialize_with = "or_default")]
    pub query: String,
    /// It looks into the code of the repository, not the Web.
    #[serde(default, deserialize_with = "or_default", skip_serializing_if = "is_usual")]
    pub in_code: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub started_at: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingResearch {
    #[serde(default, deserialize_with = "or_default")]
    pub query: String,
    /// It looked into the code of the repository, not the Web.
    #[serde(default, deserialize_with = "or_default", skip_serializing_if = "is_usual")]
    pub in_code: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub found: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub summary: String,
    #[serde(default, deserialize_with = "or_default")]
    pub sources: Vec<String>,
    /// Why the search itself failed; not there when it ran, whether or not it found anything.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub finished_at: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Participant {
    #[serde(default, deserialize_with = "or_default")]
    pub id: String,
    #[serde(flatten)]
    pub config: ModelConfig,
    /// Its display name, of its model: "Opus", "Opus 2", ….
    #[serde(default, deserialize_with = "or_default")]
    pub name: String,
    #[serde(default, deserialize_with = "or_default")]
    pub color_index: i64,
    #[serde(default, deserialize_with = "or_default")]
    pub status: Presence,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub departed_reason: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub consecutive_failures: i64,
    #[serde(default, deserialize_with = "or_default")]
    pub turn_count: i64,
    pub researching: Option<Researching>,
}

impl Participant {
    pub fn is_active(&self) -> bool {
        self.status == Presence::Active
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandRaised {
    #[serde(default, deserialize_with = "or_default")]
    pub source: HandSource,
    #[serde(default, deserialize_with = "or_default")]
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    #[serde(default, deserialize_with = "or_default")]
    pub seq: i64,
    #[serde(default, deserialize_with = "or_default")]
    pub at: i64,
    #[serde(flatten)]
    pub what: Said,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum Said {
    Ai {
        #[serde(default, deserialize_with = "or_default")]
        participant_id: String,
        /// Opening, discussing or closing.
        #[serde(default, deserialize_with = "or_default")]
        stage: Status,
        #[serde(skip_serializing_if = "Option::is_none")]
        phase: Option<Phase>,
        speech: Option<String>,
        monologue: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        research_query: Option<String>,
        /// What it wanted to know of the code.
        #[serde(skip_serializing_if = "Option::is_none")]
        code_query: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        sources: Option<Vec<String>>,
    },
    Human {
        #[serde(default, deserialize_with = "or_default")]
        text: String,
    },
    System {
        #[serde(default, deserialize_with = "or_default")]
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        participant_id: Option<String>,
    },
}

/// All that is kept of a meeting, in <data-dir>/meetings/<id>.json.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Meeting {
    pub id: String,
    pub topic: String,
    #[serde(default, deserialize_with = "or_default")]
    pub created_at: i64,
    #[serde(default, deserialize_with = "or_default")]
    pub updated_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<i64>,
    #[serde(default, deserialize_with = "or_default")]
    pub duration_minutes: i64,
    #[serde(default, deserialize_with = "or_default")]
    pub max_turns: i64,
    pub participants: Vec<Participant>,
    #[serde(default, deserialize_with = "or_default")]
    pub router: ModelConfig,
    #[serde(default, deserialize_with = "or_default")]
    pub minutes_writer: ModelConfig,
    #[serde(default, deserialize_with = "or_default")]
    pub status: Status,
    /// The time the discussion took so far, in ms, but for the pauses and what goes on since `running_since`.
    #[serde(default, deserialize_with = "or_default")]
    pub elapsed_ms: i64,
    pub running_since: Option<i64>,
    /// The turns that count toward `max_turns`: of the opening round and the discussion.
    #[serde(default, deserialize_with = "or_default")]
    pub ai_turn_count: i64,
    #[serde(default, deserialize_with = "or_default")]
    pub research_count: i64,
    /// The folder of the repository whose code they talk about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    /// What was read of its code so far, for all who speak.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code_notes: Option<String>,
    #[serde(default, deserialize_with = "or_default", skip_serializing_if = "is_usual")]
    pub code_lookup_count: i64,
    /// Paused with the pause button.
    #[serde(default, deserialize_with = "or_default")]
    pub manual_paused: bool,
    pub hand_raised: Option<HandRaised>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system_paused_reason: Option<SystemPause>,
    /// It really stands still, and waits to go on.
    #[serde(default, deserialize_with = "or_default")]
    pub paused: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub wrap_up_requested: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub speaking_participant_ids: Vec<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub generating_minutes: bool,
    pub last_speaker_id: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub consecutive_speak_count: i64,
    #[serde(default, deserialize_with = "or_default")]
    pub mention_chain_count: i64,
    #[serde(default, deserialize_with = "or_default")]
    pub opening_done_ids: Vec<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub closing_done_ids: Vec<String>,
    /// What kind of talk it is, and how it is well at its end, as the router read the topic.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub occasion: Option<String>,
    /// It is for ideas, as the router read the topic: they are to lie far apart.
    #[serde(default, deserialize_with = "or_default", skip_serializing_if = "is_usual")]
    pub for_ideas: bool,
    /// One of them looked for ideas once more before the last round.
    #[serde(default, deserialize_with = "or_default", skip_serializing_if = "is_usual")]
    pub sought_more_ideas: bool,
    /// What each participant may begin with, by its id.
    #[serde(default, deserialize_with = "or_default")]
    pub opening_prompts: BTreeMap<String, String>,
    /// What a search found, until the one that asked for it speaks, by its id.
    #[serde(default, deserialize_with = "or_default")]
    pub pending_research: BTreeMap<String, PendingResearch>,
    pub entries: Vec<Entry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minutes: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minutes_error: Option<String>,
    /// What a later version keeps, which this one does not know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

impl Meeting {
    pub fn total_ms(&self) -> i64 {
        self.duration_minutes.saturating_mul(60_000)
    }

    fn elapsed_at(&self, now: i64) -> i64 {
        let running = self.running_since.map_or(0, |since| now.saturating_sub(since).max(0));
        self.elapsed_ms.saturating_add(running)
    }

    pub fn remaining_ms(&self, now: i64) -> i64 {
        self.total_ms().saturating_sub(self.elapsed_at(now)).max(0)
    }

    /// The first 35% is early, the last 20% late: of the time or of the turns, whichever runs out first.
    pub fn phase(&self, now: i64) -> Phase {
        let total = self.total_ms();
        if total <= 0 {
            return Phase::Late;
        }
        let turns = self.ai_turn_count as f64 / self.max_turns.max(1) as f64;
        let ratio = turns.max(self.elapsed_at(now) as f64 / total as f64);
        if ratio < 0.35 {
            Phase::Early
        } else if ratio < 0.8 {
            Phase::Mid
        } else {
            Phase::Late
        }
    }

    pub fn last_seq(&self) -> i64 {
        self.entries.last().map_or(0, |e| e.seq)
    }

    pub fn push(&mut self, at: i64, what: Said) {
        let seq = self.last_seq().saturating_add(1);
        self.entries.push(Entry { seq, at, what });
        self.updated_at = at;
    }

    pub fn push_system(&mut self, at: i64, text: String, participant_id: Option<String>) {
        self.push(at, Said::System { text, participant_id });
    }

    pub fn participant(&self, id: &str) -> Option<&Participant> {
        self.participants.iter().find(|p| p.id == id)
    }

    pub fn participant_mut(&mut self, id: &str) -> Option<&mut Participant> {
        self.participants.iter_mut().find(|p| p.id == id)
    }

    pub fn active(&self) -> impl Iterator<Item = &Participant> {
        self.participants.iter().filter(|p| p.is_active())
    }

    pub fn wants_pause(&self) -> bool {
        self.manual_paused || self.hand_raised.is_some() || self.system_paused_reason.is_some()
    }

    pub fn stop_timer(&mut self, now: i64) {
        self.elapsed_ms = self.elapsed_at(now);
        self.running_since = None;
    }

    pub fn start_timer(&mut self, now: i64) {
        if self.running_since.is_none() && matches!(self.status, Status::Opening | Status::Discussing) && !self.paused {
            self.running_since = Some(now);
        }
    }

    /// The last round comes: told to, the time is over, or as many turns as may be.
    pub fn is_over(&self, now: i64) -> bool {
        self.wrap_up_requested || self.remaining_ms(now) <= 0 || self.ai_turn_count >= self.max_turns
    }

    pub fn is_past_discussion(&self) -> bool {
        matches!(self.status, Status::Minutes | Status::Finished)
    }
}

/// What `list` gives of a meeting.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: String,
    pub topic: String,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<i64>,
    pub status: Status,
    pub paused: bool,
    pub duration_minutes: i64,
    pub elapsed_ms: i64,
    pub running_since: Option<i64>,
    pub ai_turn_count: i64,
    pub max_turns: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    pub participant_count: usize,
    pub entry_count: usize,
}

impl From<&Meeting> for Summary {
    fn from(m: &Meeting) -> Self {
        Self {
            id: m.id.clone(),
            topic: m.topic.clone(),
            created_at: m.created_at,
            updated_at: m.updated_at,
            finished_at: m.finished_at,
            status: m.status,
            paused: m.paused,
            duration_minutes: m.duration_minutes,
            elapsed_ms: m.elapsed_ms,
            running_since: m.running_since,
            ai_turn_count: m.ai_turn_count,
            max_turns: m.max_turns,
            repository: m.repository.clone(),
            participant_count: m.participants.len(),
            entry_count: m.entries.len(),
        }
    }
}

/// What `list` gives: the meetings of a working server, the newest first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Listed {
    pub meetings: Vec<Summary>,
    /// The one that goes on: no other can be started meanwhile.
    pub active_meeting_id: Option<String>,
}

/// What `get` and the methods that change a meeting give of it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot<'a> {
    id: &'a str,
    topic: &'a str,
    created_at: i64,
    updated_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    finished_at: Option<i64>,
    duration_minutes: i64,
    max_turns: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    repository: Option<&'a str>,
    participants: &'a [Participant],
    router: &'a ModelConfig,
    minutes_writer: &'a ModelConfig,
    status: Status,
    phase: Phase,
    elapsed_ms: i64,
    running_since: Option<i64>,
    ai_turn_count: i64,
    max_research: i64,
    research_count: i64,
    manual_paused: bool,
    hand_raised: &'a Option<HandRaised>,
    #[serde(skip_serializing_if = "Option::is_none")]
    system_paused_reason: Option<SystemPause>,
    paused: bool,
    wrap_up_requested: bool,
    speaking_participant_ids: &'a [String],
    generating_minutes: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    minutes: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    minutes_error: Option<&'a str>,
    last_seq: i64,
    entries: Vec<&'a Entry>,
}

impl<'a> Snapshot<'a> {
    /// The meeting, with its entries after `after_seq` (all for 0).
    pub fn new(m: &'a Meeting, after_seq: i64, now: i64) -> Self {
        Self {
            id: &m.id,
            topic: &m.topic,
            created_at: m.created_at,
            updated_at: m.updated_at,
            finished_at: m.finished_at,
            duration_minutes: m.duration_minutes,
            max_turns: m.max_turns,
            repository: m.repository.as_deref(),
            participants: &m.participants,
            router: &m.router,
            minutes_writer: &m.minutes_writer,
            status: m.status,
            phase: m.phase(now),
            elapsed_ms: m.elapsed_ms,
            running_since: m.running_since,
            ai_turn_count: m.ai_turn_count,
            max_research: MAX_RESEARCH_PER_MEETING,
            research_count: m.research_count,
            manual_paused: m.manual_paused,
            hand_raised: &m.hand_raised,
            system_paused_reason: m.system_paused_reason,
            paused: m.paused,
            wrap_up_requested: m.wrap_up_requested,
            speaking_participant_ids: &m.speaking_participant_ids,
            generating_minutes: m.generating_minutes,
            minutes: m.minutes.as_deref(),
            minutes_error: m.minutes_error.as_deref(),
            last_seq: m.last_seq(),
            entries: m
                .entries
                .iter()
                .filter(|e| after_seq <= 0 || e.seq > after_seq)
                .collect(),
        }
    }
}

/// What `models` gives: the models of the agents it was asked for.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Models {
    #[serde(default)]
    pub codex: Vec<ModelInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub antigravity: Option<Vec<ModelInfo>>,
}

/// What `repositories` gives: those a meeting on the working server can be about.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Repositories {
    pub repositories: Vec<Repository>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Repository {
    pub path: String,
    pub name: String,
}

/// The name of the folder of a repository.
pub fn repository_name(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or(path)
}

/// A model `models` offers (AgentModel of @gasho/protocol).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    pub efforts: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_effort: Option<String>,
}

/// "Opus 5.5" is "Opus", and "GPT-5.4" stays.
fn short_model_name(label: &str, model: &str) -> String {
    let raw = [label, model, "AI"]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or_default();
    let raw = js::trim(raw);
    for family in ["Opus", "Sonnet", "Haiku", "Fable"] {
        let Some((start, rest)) = raw.split_at_checked(family.len()) else {
            continue;
        };
        if start.eq_ignore_ascii_case(family) && !rest.starts_with(crate::words::is_word) {
            return family.to_owned();
        }
    }
    js_head(raw, 24)
}

/// The names the participants are shown by: the second "Opus" is "Opus 2".
pub fn display_names(configs: &[ModelConfig]) -> Vec<String> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    configs
        .iter()
        .map(|c| {
            let base = short_model_name(&c.model_label, &c.model);
            let n = counts.entry(base.clone()).or_default();
            *n += 1;
            if *n == 1 { base } else { format!("{base} {n}") }
        })
        .collect()
}
