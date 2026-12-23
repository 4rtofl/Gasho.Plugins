// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Types and constants shared by the daemon part and the web part of Conversession.

export const MEETING_AGENTS = ["claude", "codex"] as const;
export type MeetingAgent = (typeof MEETING_AGENTS)[number];

/** Agents allowed for the minutes writer only (participants and router stay Claude/Codex). */
export const MINUTES_AGENTS = ["claude", "codex", "antigravity"] as const;
export type MinutesAgent = (typeof MINUTES_AGENTS)[number];

export const MIN_PARTICIPANTS = 2;
export const MAX_PARTICIPANTS = 5;

export const DEFAULT_DURATION_MINUTES = 15;
export const MIN_DURATION_MINUTES = 1;
export const MAX_DURATION_MINUTES = 180;

export const DEFAULT_MAX_TURNS = 80;
export const MIN_MAX_TURNS = 4;
export const MAX_MAX_TURNS = 500;

export const MAX_TOPIC_CHARS = 4000;
export const MAX_MESSAGE_CHARS = 4000;

export const MAX_RESEARCH_PER_MEETING = 5;
export const MAX_CONSECUTIVE_SPEAKS = 2;
export const MAX_MENTION_CHAIN = 4;
export const MAX_CONSECUTIVE_FAILURES = 3;
export const MAX_SOURCES = 3;

export const HAND_RAISE_TIMEOUT_MS = 30_000;
export const TURN_TIMEOUT_MS = 60_000;
export const RESEARCH_TIMEOUT_MS = 60_000;
export const MINUTES_TIMEOUT_MS = 120_000;

export type MeetingStatus = "opening" | "discussing" | "closing" | "minutes" | "finished";
export type DiscussionPhase = "early" | "mid" | "late";

export type SystemPauseReason = "too_few_ais" | "restarted";
export type HandRaiseSource = "typing" | "button";

export interface ModelConfig {
  agent: MeetingAgent;
  /** CLI model argument ("opus", "haiku", "gpt-5.4", …); empty string uses the CLI default. */
  model: string;
  /** Human-readable label shown in the UI and used to build display names. */
  modelLabel: string;
  /** Effort level ("low", "medium", "high", "xhigh", "max", …); empty string omits the flag. */
  effort: string;
}

/** Model configuration for the minutes writer (allows Antigravity in addition to Claude/Codex). */
export interface MinutesModelConfig {
  agent: MinutesAgent;
  model: string;
  modelLabel: string;
  effort: string;
}

export interface ResearchInFlight {
  query: string;
  startedAt: number;
}

export interface PendingResearch {
  query: string;
  found: boolean;
  summary: string;
  sources: string[];
  /** Why the search itself failed; absent when it ran, whether or not it found anything. */
  failure?: string;
  finishedAt: number;
}

export interface Participant {
  id: string;
  agent: MeetingAgent;
  model: string;
  modelLabel: string;
  effort: string;
  /** Display name derived from modelLabel, disambiguated with " 2", " 3", … */
  name: string;
  /** Stable index (0..4) for visual identity (color + geometric marker). */
  colorIndex: number;
  status: "active" | "departed";
  departedReason?: string;
  consecutiveFailures: number;
  turnCount: number;
  researching: ResearchInFlight | null;
}

export interface HandRaiseState {
  source: HandRaiseSource;
  updatedAt: number;
}

export interface AiEntry {
  seq: number;
  kind: "ai";
  participantId: string;
  at: number;
  stage: "opening" | "discussing" | "closing";
  phase?: DiscussionPhase;
  speech: string | null;
  monologue: string | null;
  researchQuery?: string;
  sources?: string[];
}

export interface HumanEntry {
  seq: number;
  kind: "human";
  at: number;
  text: string;
}

export interface SystemEntry {
  seq: number;
  kind: "system";
  at: number;
  text: string;
  participantId?: string;
}

export type MeetingEntry = AiEntry | HumanEntry | SystemEntry;

/** Full persisted meeting record stored in dataDir/meetings/<id>.json. */
export interface Meeting {
  id: string;
  topic: string;
  createdAt: number;
  updatedAt: number;
  finishedAt?: number;
  durationMinutes: number;
  maxTurns: number;
  participants: Participant[];
  router: ModelConfig;
  minutesWriter: MinutesModelConfig;
  status: MeetingStatus;
  /** Accumulated active discussion time (ms), excluding paused intervals. */
  elapsedMs: number;
  /** Epoch ms when the timer last started/resumed; null while paused or past discussion. */
  runningSince: number | null;
  /** Total AI turns counted toward maxTurns (opening + discussing). */
  aiTurnCount: number;
  /** Total Web searches started in this meeting (max 5). */
  researchCount: number;
  /** Manual pause toggled by the pause button. */
  manualPaused: boolean;
  /** Hand raise triggered by typing or the hand-raise button. */
  handRaised: HandRaiseState | null;
  /** System-initiated pause (<=1 active AI or daemon restart). */
  systemPausedReason?: SystemPauseReason;
  /** True while the meeting loop is actually halted waiting for resume. */
  paused: boolean;
  /** Set when human requested 「まとめに入る」. */
  wrapUpRequested: boolean;
  /** Participant IDs currently generating an utterance (multiple during opening). */
  speakingParticipantIds: string[];
  /** True while minutes are actively being generated. */
  generatingMinutes: boolean;
  /** Speaker tracking for consecutive turns (max 2) and mention chains (max 4). */
  lastSpeakerId: string | null;
  consecutiveSpeakCount: number;
  mentionChainCount: number;
  /** IDs of participants who already finished their opening or closing turn. */
  openingDoneIds: string[];
  closingDoneIds: string[];
  /** Custom or default opening prompts assigned per participant ID. */
  openingPrompts: Record<string, string>;
  /** Completed research results waiting for their owner's next turn. */
  pendingResearch: Record<string, PendingResearch>;
  /** Chronological timeline entries with monotonically increasing seq (1, 2, …). */
  entries: MeetingEntry[];
  /** Final Markdown minutes once generated. */
  minutes?: string;
  /** Error message if minutes generation failed. */
  minutesError?: string;
}

/** Lightweight summary returned by `list`. */
export interface MeetingSummary {
  id: string;
  topic: string;
  createdAt: number;
  updatedAt: number;
  finishedAt?: number;
  status: MeetingStatus;
  paused: boolean;
  durationMinutes: number;
  elapsedMs: number;
  runningSince: number | null;
  aiTurnCount: number;
  maxTurns: number;
  participantCount: number;
  entryCount: number;
}

export interface MeetingListResponse {
  meetings: MeetingSummary[];
  activeMeetingId: string | null;
}

/** A Codex model offered by the working server (same shape as AgentModel in @gasho/protocol). */
export interface CodexModelInfo {
  id: string;
  name: string;
  efforts: string[];
  defaultEffort?: string;
}

/** Response of the `models` read method on the daemon part. */
export interface DaemonModelsResponse {
  codex: CodexModelInfo[];
  antigravity?: CodexModelInfo[];
}

/** Snapshot returned by `get`; `entries` contains only entries with seq > afterSeq. */
export interface MeetingSnapshot {
  id: string;
  topic: string;
  createdAt: number;
  updatedAt: number;
  finishedAt?: number;
  durationMinutes: number;
  maxTurns: number;
  participants: Participant[];
  router: ModelConfig;
  minutesWriter: MinutesModelConfig;
  status: MeetingStatus;
  phase: DiscussionPhase;
  elapsedMs: number;
  runningSince: number | null;
  aiTurnCount: number;
  maxResearch: number;
  researchCount: number;
  manualPaused: boolean;
  handRaised: HandRaiseState | null;
  systemPausedReason?: SystemPauseReason;
  paused: boolean;
  wrapUpRequested: boolean;
  speakingParticipantIds: string[];
  generatingMinutes: boolean;
  minutes?: string;
  minutesError?: string;
  /** Latest seq across the entire meeting. */
  lastSeq: number;
  /** Incremental entries (seq > afterSeq). */
  entries: MeetingEntry[];
}

export interface StartMeetingParams {
  topic: string;
  durationMinutes?: number;
  maxTurns?: number;
  participants: ModelConfig[];
  router: ModelConfig;
  minutesWriter: MinutesModelConfig;
}

/** Event emitted on topic "meeting" via ctx.emit (at most once per second). */
export interface MeetingEvent {
  id: string;
  status: MeetingStatus;
  paused: boolean;
  lastSeq: number;
  updatedAt: number;
  activeMeetingId: string | null;
  /** Incremented on every state change so clients know to refresh even without a new entry. */
  revision: number;
  /**
   * When a meeting was last removed; null when none was since the daemon part started. In every event: of the events
   * within a second, gasho-daemon passes on only the last, so the one of the removal may not arrive. Not a count, which
   * could be the same again after a restart.
   */
  lastRemovedAt: number | null;
}

/** Compute current elapsed ms taking runningSince into account. */
export function currentElapsedMs(m: Pick<Meeting, "elapsedMs" | "runningSince">, now = Date.now()): number {
  return m.elapsedMs + (m.runningSince !== null ? Math.max(0, now - m.runningSince) : 0);
}

/** Compute remaining ms of the meeting's time limit. */
export function remainingMs(m: Pick<Meeting, "durationMinutes" | "elapsedMs" | "runningSince">, now = Date.now()): number {
  return Math.max(0, m.durationMinutes * 60_000 - currentElapsedMs(m, now));
}

/** Discussion phase from elapsed time fraction: 35% early, 45% mid, 20% late. */
export function phaseOf(m: Pick<Meeting, "durationMinutes" | "elapsedMs" | "runningSince">, now = Date.now()): DiscussionPhase {
  const total = m.durationMinutes * 60_000;
  if (total <= 0) return "late";
  const ratio = currentElapsedMs(m, now) / total;
  if (ratio < 0.35) return "early";
  if (ratio < 0.8) return "mid";
  return "late";
}

/** Short display base name from a model label ("Opus 5.5" -> "Opus", "GPT-5.4" -> "GPT-5.4"). */
export function shortModelName(label: string, model: string): string {
  const raw = (label || model || "AI").trim();
  const claudeFamily = /^(Opus|Sonnet|Haiku|Fable)\b/i.exec(raw);
  if (claudeFamily?.[1]) {
    const f = claudeFamily[1];
    return f.charAt(0).toUpperCase() + f.slice(1).toLowerCase();
  }
  return raw.slice(0, 24);
}

/** Assign display names: unique base stays as-is; duplicates become "Name", "Name 2", "Name 3". */
export function assignDisplayNames(configs: readonly Pick<ModelConfig, "modelLabel" | "model">[]): string[] {
  const bases = configs.map((c) => shortModelName(c.modelLabel, c.model));
  const counts = new Map<string, number>();
  return bases.map((base) => {
    const n = (counts.get(base) ?? 0) + 1;
    counts.set(base, n);
    return n === 1 ? base : `${base} ${n}`;
  });
}
