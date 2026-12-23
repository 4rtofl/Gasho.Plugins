// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Core meeting engine running inside gasho-daemon for Conversession.
// Orchestrates opening round, router-driven discussion, background web search,
// auto hand-raise / manual pause, last round, minutes generation, failure handling, and restart recovery.
import { randomUUID } from "node:crypto";
import { PluginError, type DaemonContext } from "@gasho/plugin-sdk/daemon";
import {
  assignDisplayNames,
  DEFAULT_DURATION_MINUTES,
  DEFAULT_MAX_TURNS,
  HAND_RAISE_TIMEOUT_MS,
  MAX_CONSECUTIVE_FAILURES,
  MAX_CONSECUTIVE_SPEAKS,
  MAX_DURATION_MINUTES,
  MAX_MAX_TURNS,
  MAX_MENTION_CHAIN,
  MAX_MESSAGE_CHARS,
  MAX_PARTICIPANTS,
  MAX_RESEARCH_PER_MEETING,
  MAX_TOPIC_CHARS,
  MEETING_AGENTS,
  MIN_DURATION_MINUTES,
  MIN_MAX_TURNS,
  MIN_PARTICIPANTS,
  MINUTES_AGENTS,
  MINUTES_TIMEOUT_MS,
  phaseOf,
  remainingMs,
  RESEARCH_TIMEOUT_MS,
  TURN_TIMEOUT_MS,
  type HandRaiseSource,
  type Meeting,
  type MeetingAgent,
  type MeetingEntry,
  type MeetingEvent,
  type MeetingListResponse,
  type MeetingSnapshot,
  type MinutesAgent,
  type MinutesModelConfig,
  type ModelConfig,
  type Participant,
  type PendingResearch,
} from "../types.ts";
import { runAgyMinutes } from "./agy.ts";
import {
  parseOpeningRewriteJson,
  parseResearchJson,
  parseRouterJson,
  parseTurnJson,
  runModelCli,
  shortReason,
  type CliOutcome,
  type CliRunOptions,
  type ParsedTurn,
} from "./cli.ts";
import {
  buildDiscussionTurnPrompt,
  buildMinutesPrompt,
  buildOpeningRewritePrompt,
  buildOpeningTurnPrompt,
  buildResearchPrompt,
  buildRouterPrompt,
  DEFAULT_OPENING_PROMPTS,
} from "./prompts.ts";
import type { RunCommand } from "./proc.ts";
import { MeetingStore, snapshotOf, summaryOf, UUID_RE } from "./store.ts";

export interface EngineOptions {
  now?: () => number;
  random?: () => number;
  handRaiseTimeoutMs?: number;
  turnTimeoutMs?: number;
  researchTimeoutMs?: number;
  minutesTimeoutMs?: number;
  emitThrottleMs?: number;
  saveRetryMs?: number;
  claudeBin?: string;
  codexBin?: string;
  agyBin?: string;
  /** Runs claude and codex in the tests. */
  run?: RunCommand;
}

type RuntimeCtx = Pick<DaemonContext, "dataDir" | "emit" | "log">;

/** An event but for what sendEvent adds. */
type EventOfMeeting = Omit<MeetingEvent, "lastRemovedAt">;

const isObject = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

function validateModelConfig(raw: unknown, label: string): ModelConfig {
  if (!isObject(raw)) throw new PluginError(`${label}のモデル設定が正しくありません。`);
  const agent = raw.agent;
  if (!MEETING_AGENTS.includes(agent as MeetingAgent)) {
    throw new PluginError(`${label}には Claude Code または Codex のみ指定できます。`);
  }
  const model = typeof raw.model === "string" ? raw.model.trim() : "";
  const modelLabel = typeof raw.modelLabel === "string" && raw.modelLabel.trim() ? raw.modelLabel.trim().slice(0, 60) : model || (agent === "claude" ? "Claude" : "Codex");
  const effort = typeof raw.effort === "string" ? raw.effort.trim().slice(0, 32) : "";
  return { agent: agent as MeetingAgent, model, modelLabel, effort };
}

function validateMinutesModelConfig(raw: unknown, label: string): MinutesModelConfig {
  if (!isObject(raw)) throw new PluginError(`${label}のモデル設定が正しくありません。`);
  const agent = raw.agent;
  if (!MINUTES_AGENTS.includes(agent as MinutesAgent)) {
    throw new PluginError(`${label}には Claude Code、Codex、または Antigravity のみ指定できます。`);
  }
  const model = typeof raw.model === "string" ? raw.model.trim() : "";
  const fallbackName = agent === "claude" ? "Claude" : agent === "codex" ? "Codex" : "Antigravity";
  const modelLabel = typeof raw.modelLabel === "string" && raw.modelLabel.trim() ? raw.modelLabel.trim().slice(0, 60) : model || fallbackName;
  const effort = typeof raw.effort === "string" ? raw.effort.trim().slice(0, 32) : "";
  return { agent: agent as MinutesAgent, model, modelLabel, effort };
}

function validateInt(v: unknown, fallback: number, min: number, max: number, label: string): number {
  if (v === undefined || v === null) return fallback;
  if (typeof v !== "number" || !Number.isFinite(v)) throw new PluginError(`${label}は数値で指定してください。`);
  const n = Math.round(v);
  if (n < min || n > max) throw new PluginError(`${label}は ${min}〜${max} の範囲で指定してください。`);
  return n;
}

function shuffle<T>(items: readonly T[], random: () => number): T[] {
  const arr = [...items];
  for (let i = arr.length - 1; i > 0; i--) {
    const j = Math.floor(random() * (i + 1));
    const tmp = arr[i]!;
    arr[i] = arr[j]!;
    arr[j] = tmp;
  }
  return arr;
}

/** Detect if the latest speech explicitly mentions an eligible participant by display name (Spec 4). */
export function detectMentionedParticipant(meeting: Meeting, pool: readonly Participant[]): Participant | undefined {
  // Look at the most recent non-system entry (AI speech or human message).
  let last: Exclude<MeetingEntry, { kind: "system" }> | undefined;
  for (let i = meeting.entries.length - 1; i >= 0; i--) {
    const e = meeting.entries[i]!;
    if (e.kind !== "system") {
      last = e;
      break;
    }
  }
  if (!last) return undefined;
  const text = last.kind === "human" ? last.text : (last.speech ?? "");
  if (!text) return undefined;
  const speakerId = last.kind === "ai" ? last.participantId : undefined;

  // Match longest names first so "Opus 2" matches before "Opus".
  const allNamesLongest = [...meeting.participants].sort((a, b) => b.name.length - a.name.length);
  const poolSet = new Set(pool.map((p) => p.id));

  // Find earliest (or any) unambiguous mention of another participant.
  const lower = text.toLowerCase();
  const matchedRanges: [number, number][] = [];
  for (const p of allNamesLongest) {
    const needle = p.name.toLowerCase();
    let idx = lower.indexOf(needle);
    while (idx !== -1) {
      const end = idx + needle.length;
      const overlaps = matchedRanges.some(([s, e]) => idx < e && end > s);
      // Avoid partial ASCII word matches like "opus" inside "octopus".
      const before = idx > 0 ? lower[idx - 1]! : " ";
      const after = end < lower.length ? lower[end]! : " ";
      const asciiStart = /[a-z0-9]/.test(needle[0] ?? "");
      const asciiEnd = /[a-z0-9]/.test(needle[needle.length - 1] ?? "");
      const boundaryOk = (!asciiStart || !/[a-z0-9]/.test(before)) && (!asciiEnd || !/[a-z0-9]/.test(after));
      if (!overlaps && boundaryOk) {
        matchedRanges.push([idx, end]);
        if (p.id !== speakerId && poolSet.has(p.id)) {
          return p;
        }
      }
      idx = lower.indexOf(needle, idx + 1);
    }
  }
  return undefined;
}

export class MeetingEngine {
  readonly store: MeetingStore;
  private readonly now: () => number;
  private readonly random: () => number;
  private readonly handRaiseTimeoutMs: number;
  private readonly turnTimeoutMs: number;
  private readonly researchTimeoutMs: number;
  private readonly minutesTimeoutMs: number;
  private readonly emitThrottleMs: number;
  private readonly saveRetryMs: number;
  private readonly cli: Pick<CliRunOptions, "claudeBin" | "codexBin" | "run">;
  private readonly agyBin?: string;

  private ctx?: RuntimeCtx;
  private initialized?: Promise<void>;
  private meetings = new Map<string, Meeting>();
  private activeMeetingId: string | null = null;
  private runningLoops = new Set<string>();
  private waiters = new Map<string, Set<() => void>>();
  private handRaiseTimers = new Map<string, NodeJS.Timeout>();
  private saveRetryTimers = new Map<string, NodeJS.Timeout>();
  /** Meetings whose last save failed. */
  private unsavedIds = new Set<string>();
  private removedIds = new Set<string>();
  /** Stop what runs for each meeting. */
  private aborts = new Map<string, AbortController>();
  private lastRemovedAt: number | null = null;
  private stopped = false;

  // Event throttling (at most once per second, Spec 11.1).
  private revision = 0;
  private lastEmitAt = 0;
  private pendingEmitEvent?: EventOfMeeting;
  private emitTimer?: NodeJS.Timeout;

  constructor(dataDir: string, opts: EngineOptions = {}) {
    this.store = new MeetingStore(dataDir);
    this.now = opts.now ?? Date.now;
    this.random = opts.random ?? Math.random;
    this.handRaiseTimeoutMs = opts.handRaiseTimeoutMs ?? HAND_RAISE_TIMEOUT_MS;
    this.turnTimeoutMs = opts.turnTimeoutMs ?? TURN_TIMEOUT_MS;
    this.researchTimeoutMs = opts.researchTimeoutMs ?? RESEARCH_TIMEOUT_MS;
    this.minutesTimeoutMs = opts.minutesTimeoutMs ?? MINUTES_TIMEOUT_MS;
    this.emitThrottleMs = opts.emitThrottleMs ?? 1_000;
    this.saveRetryMs = opts.saveRetryMs ?? 10_000;
    this.cli = { claudeBin: opts.claudeBin, codexBin: opts.codexBin, run: opts.run };
    this.agyBin = opts.agyBin;
  }

  /** Initialize from disk and put any previously in-progress meeting into paused state (Spec 8). */
  async ensureReady(ctx: RuntimeCtx): Promise<void> {
    this.ctx = ctx;
    if (!this.initialized) {
      this.initialized = this.loadAndRecover();
    }
    await this.initialized;
  }

  private async loadAndRecover(): Promise<void> {
    await this.store.ensureDirs();
    const list = await this.store.readAll();
    const t = this.now();
    for (const m of list) {
      this.meetings.set(m.id, m);
      if (m.status !== "finished") {
        // Recover from daemon/plugin restart: discard in-progress utterance, pause meeting.
        m.speakingParticipantIds = [];
        m.generatingMinutes = false;
        m.handRaised = null;
        // When it stopped is not known: count up to the last save.
        if (m.runningSince !== null) m.elapsedMs += Math.max(0, m.updatedAt - m.runningSince);
        m.runningSince = null;
        for (const p of m.participants) {
          p.researching = null;
        }
        if (m.status === "minutes" && !m.minutes) {
          m.paused = false;
          m.manualPaused = false;
          delete m.systemPausedReason;
          m.minutesError = m.minutesError ?? "再起動により議事録の作成が中断されました。";
        } else {
          m.paused = true;
          m.systemPausedReason = "restarted";
          const restartMsg = "サーバーが再起動したため、一時停止しました。";
          const lastEntry = m.entries.at(-1);
          if (!lastEntry || lastEntry.kind !== "system" || lastEntry.text !== restartMsg) {
            this.pushEntry(m, { kind: "system", at: t, text: restartMsg });
          }
        }
        m.updatedAt = t;
        await this.persist(m);
        if (this.activeMeetingId === null) {
          this.activeMeetingId = m.id;
        }
      }
    }
    if (this.activeMeetingId) {
      const active = this.meetings.get(this.activeMeetingId);
      if (active) this.scheduleEmit(active, true);
    }
  }

  /** Stop all timers, background loops and CLIs cleanly (called on daemon stop). */
  stop(): void {
    this.stopped = true;
    for (const timer of this.handRaiseTimers.values()) clearTimeout(timer);
    this.handRaiseTimers.clear();
    for (const timer of this.saveRetryTimers.values()) clearTimeout(timer);
    this.saveRetryTimers.clear();
    if (this.emitTimer) {
      clearTimeout(this.emitTimer);
      this.emitTimer = undefined;
    }
    for (const id of [...this.waiters.keys()]) this.wake(id);
    for (const abort of this.aborts.values()) abort.abort();
  }

  private nextSeq(m: Meeting): number {
    return (m.entries.at(-1)?.seq ?? 0) + 1;
  }

  private pushEntry(m: Meeting, entry: Omit<Extract<MeetingEntry, { kind: "ai" }>, "seq"> | Omit<Extract<MeetingEntry, { kind: "human" }>, "seq"> | Omit<Extract<MeetingEntry, { kind: "system" }>, "seq">): MeetingEntry {
    const full = { ...entry, seq: this.nextSeq(m) } as MeetingEntry;
    m.entries.push(full);
    m.updatedAt = entry.at;
    return full;
  }

  /**
   * Save without letting a failure stop the meeting. The log says so once until a save succeeds, and the save is tried
   * again by itself: the next one may be far off (paused) or never come (finished).
   */
  private async persist(m: Meeting): Promise<void> {
    try {
      await this.store.save(m);
      this.unsavedIds.delete(m.id);
    } catch (e) {
      this.ctx?.log("saving the meeting failed:", e);
      if (this.isGone(m.id)) return;
      if (!this.unsavedIds.has(m.id)) {
        this.unsavedIds.add(m.id);
        // `m` may be a copy (runMinutes): the line goes to the meeting in memory, which the next save writes.
        const live = this.meetings.get(m.id)!;
        const code = (e as NodeJS.ErrnoException).code;
        this.pushEntry(live, {
          kind: "system",
          at: this.now(),
          text: `会議を保存できませんでした${code ? `（${code}）` : ""}。保存できるまで繰り返し試します。`,
        });
        this.scheduleEmit(live, true);
      }
      this.armSaveRetry(m.id);
    }
  }

  /** Not cancelled when another save succeeds first: that one may have been made before the log said the failure. */
  private armSaveRetry(id: string): void {
    if (this.saveRetryTimers.has(id)) return;
    const timer = setTimeout(() => {
      this.saveRetryTimers.delete(id);
      if (!this.isGone(id)) void this.persist(this.meetings.get(id)!);
    }, this.saveRetryMs);
    timer.unref();
    this.saveRetryTimers.set(id, timer);
  }

  private sendEvent(ev: EventOfMeeting): void {
    this.ctx?.emit("meeting", { ...ev, lastRemovedAt: this.lastRemovedAt } satisfies MeetingEvent, { retain: true });
  }

  private scheduleEmit(m: Meeting, immediate = false): void {
    if (!this.ctx || this.stopped) return;
    const ev: EventOfMeeting = {
      id: m.id,
      status: m.status,
      paused: m.paused,
      lastSeq: m.entries.at(-1)?.seq ?? 0,
      updatedAt: m.updatedAt,
      activeMeetingId: this.activeMeetingId,
      revision: ++this.revision,
    };
    const elapsed = this.now() - this.lastEmitAt;
    if (immediate || this.emitThrottleMs <= 0 || elapsed >= this.emitThrottleMs) {
      if (this.emitTimer) {
        clearTimeout(this.emitTimer);
        this.emitTimer = undefined;
      }
      this.pendingEmitEvent = undefined;
      this.lastEmitAt = this.now();
      this.sendEvent(ev);
      return;
    }
    this.pendingEmitEvent = ev;
    if (!this.emitTimer) {
      const wait = Math.max(1, this.emitThrottleMs - elapsed);
      this.emitTimer = setTimeout(() => {
        this.emitTimer = undefined;
        if (this.stopped || !this.pendingEmitEvent) return;
        const toSend = this.pendingEmitEvent;
        this.pendingEmitEvent = undefined;
        this.lastEmitAt = this.now();
        this.sendEvent(toSend);
      }, wait);
      this.emitTimer.unref();
    }
  }

  private wake(id: string): void {
    const set = this.waiters.get(id);
    if (!set) return;
    this.waiters.delete(id);
    for (const resolve of set) resolve();
  }

  private waitForWake(id: string): Promise<void> {
    return new Promise((resolve) => {
      let set = this.waiters.get(id);
      if (!set) {
        set = new Set();
        this.waiters.set(id, set);
      }
      set.add(resolve);
    });
  }

  private isGone(id: string): boolean {
    return this.stopped || this.removedIds.has(id) || !this.meetings.has(id);
  }

  /** Aborted once the meeting is removed or the plugin stops. */
  private signalOf(id: string): AbortSignal {
    if (this.isGone(id)) return AbortSignal.abort();
    let abort = this.aborts.get(id);
    if (!abort) {
      abort = new AbortController();
      this.aborts.set(id, abort);
    }
    return abort.signal;
  }

  /** Run Claude Code or Codex once for the meeting. */
  private runCli(m: Meeting, opts: Pick<CliRunOptions, "config" | "prompt" | "timeoutMs"> & { allowWebSearch?: boolean }): Promise<CliOutcome> {
    return runModelCli({ allowWebSearch: false, ...opts, ...this.cli, cwd: this.store.workDir, signal: this.signalOf(m.id) });
  }

  private activeParticipants(m: Meeting): Participant[] {
    return m.participants.filter((p) => p.status === "active");
  }

  private wantsPause(m: Meeting): boolean {
    return m.manualPaused || m.handRaised !== null || m.systemPausedReason !== undefined;
  }

  private stopTimer(m: Meeting): void {
    if (m.runningSince !== null) {
      m.elapsedMs += Math.max(0, this.now() - m.runningSince);
      m.runningSince = null;
    }
  }

  private startTimer(m: Meeting): void {
    if (m.runningSince === null && (m.status === "opening" || m.status === "discussing") && !m.paused) {
      m.runningSince = this.now();
    }
  }

  private clearHandRaiseTimer(id: string): void {
    const timer = this.handRaiseTimers.get(id);
    if (timer) {
      clearTimeout(timer);
      this.handRaiseTimers.delete(id);
    }
  }

  private armHandRaiseTimer(m: Meeting): void {
    this.clearHandRaiseTimer(m.id);
    const timer = setTimeout(() => {
      this.handRaiseTimers.delete(m.id);
      if (this.isGone(m.id) || !m.handRaised) return;
      const age = this.now() - m.handRaised.updatedAt;
      if (age + 20 < this.handRaiseTimeoutMs) {
        this.armHandRaiseTimer(m);
        return;
      }
      // Browser closed while drafting / hand raised: auto-clear hand raise after 30s.
      // Manual pause is NOT affected (Spec 7.1 & 7.2).
      m.handRaised = null;
      m.updatedAt = this.now();
      if (!this.wantsPause(m) && m.paused) {
        m.paused = false;
        this.startTimer(m);
      }
      void this.persist(m);
      this.scheduleEmit(m);
      this.wake(m.id);
      if (!this.wantsPause(m) && m.status !== "finished" && m.status !== "minutes") {
        this.ensureLoopRunning(m.id);
      }
    }, this.handRaiseTimeoutMs);
    timer.unref();
    this.handRaiseTimers.set(m.id, timer);
  }

  private getMeetingOrThrow(id: unknown): Meeting {
    if (typeof id !== "string" || !UUID_RE.test(id)) throw new PluginError("会議の ID が正しくありません。");
    const m = this.meetings.get(id);
    if (!m) throw new PluginError("この会議は見つかりません。削除されたかもしれません。");
    return m;
  }

  // ---- RPC Methods ----

  async list(ctx: RuntimeCtx): Promise<MeetingListResponse> {
    await this.ensureReady(ctx);
    const summaries = [...this.meetings.values()]
      .sort((a, b) => b.updatedAt - a.updatedAt || b.createdAt - a.createdAt)
      .map(summaryOf);
    return { meetings: summaries, activeMeetingId: this.activeMeetingId };
  }

  async get(params: unknown, ctx: RuntimeCtx): Promise<MeetingSnapshot> {
    await this.ensureReady(ctx);
    const id = isObject(params) ? params.id : undefined;
    const afterSeq = isObject(params) && typeof params.afterSeq === "number" && Number.isFinite(params.afterSeq) ? Math.max(0, Math.floor(params.afterSeq)) : 0;
    const m = this.getMeetingOrThrow(id);
    return snapshotOf(m, afterSeq, this.now());
  }

  async startMeeting(params: unknown, ctx: RuntimeCtx): Promise<MeetingSnapshot> {
    await this.ensureReady(ctx);
    if (this.activeMeetingId !== null) {
      const existing = this.meetings.get(this.activeMeetingId);
      if (existing && existing.status !== "finished") {
        throw new PluginError("この working server ではすでに別の会議が進行中です。終了または削除してから新しい会議を始めてください。");
      }
      this.activeMeetingId = null;
    }
    if (!isObject(params)) throw new PluginError("会議の設定が正しくありません。");
    const rawTopic = typeof params.topic === "string" ? params.topic.trim() : "";
    if (!rawTopic) throw new PluginError("議題を入力してください。");
    if ([...rawTopic].length > MAX_TOPIC_CHARS) {
      throw new PluginError(`議題は ${MAX_TOPIC_CHARS} 文字以内にしてください。`);
    }
    const durationMinutes = validateInt(params.durationMinutes, DEFAULT_DURATION_MINUTES, MIN_DURATION_MINUTES, MAX_DURATION_MINUTES, "制限時間（分）");
    const maxTurns = validateInt(params.maxTurns, DEFAULT_MAX_TURNS, MIN_MAX_TURNS, MAX_MAX_TURNS, "発言数の上限");
    if (!Array.isArray(params.participants) || params.participants.length < MIN_PARTICIPANTS || params.participants.length > MAX_PARTICIPANTS) {
      throw new PluginError(`参加 AI は ${MIN_PARTICIPANTS}〜${MAX_PARTICIPANTS} 体で選んでください。`);
    }
    const participantConfigs = params.participants.map((p, i) => validateModelConfig(p, `参加 AI ${i + 1}`));
    const router = validateModelConfig(params.router, "ルーター");
    const minutesWriter = validateMinutesModelConfig(params.minutesWriter, "議事録担当");
    const names = assignDisplayNames(participantConfigs);

    const t = this.now();
    const id = randomUUID();
    const participants: Participant[] = participantConfigs.map((cfg, i) => ({
      id: `p${i + 1}`,
      agent: cfg.agent,
      model: cfg.model,
      modelLabel: cfg.modelLabel,
      effort: cfg.effort,
      name: names[i]!,
      colorIndex: i,
      status: "active",
      consecutiveFailures: 0,
      turnCount: 0,
      researching: null,
    }));

    const meeting: Meeting = {
      id,
      topic: rawTopic,
      createdAt: t,
      updatedAt: t,
      durationMinutes,
      maxTurns,
      participants,
      router,
      minutesWriter,
      status: "opening",
      elapsedMs: 0,
      runningSince: null,
      aiTurnCount: 0,
      researchCount: 0,
      manualPaused: false,
      handRaised: null,
      paused: false,
      wrapUpRequested: false,
      speakingParticipantIds: [],
      generatingMinutes: false,
      lastSpeakerId: null,
      consecutiveSpeakCount: 0,
      mentionChainCount: 0,
      openingDoneIds: [],
      closingDoneIds: [],
      openingPrompts: {},
      pendingResearch: {},
      entries: [],
    };

    this.meetings.set(id, meeting);
    this.activeMeetingId = id;
    await this.store.ensureDirs();
    await this.persist(meeting);
    this.scheduleEmit(meeting, true);
    this.ensureLoopRunning(id);
    return snapshotOf(meeting, 0, t);
  }

  async sendMessage(params: unknown, ctx: RuntimeCtx): Promise<MeetingSnapshot> {
    await this.ensureReady(ctx);
    if (!isObject(params)) throw new PluginError("発言の内容が正しくありません。");
    const m = this.getMeetingOrThrow(params.id);
    if (m.status === "minutes" || m.status === "finished") {
      throw new PluginError("議事録の作成が始まったため、発言できません。");
    }
    const text = typeof params.text === "string" ? params.text.trim() : "";
    if (!text) throw new PluginError("発言を入力してください。");
    if ([...text].length > MAX_MESSAGE_CHARS) {
      throw new PluginError(`発言は ${MAX_MESSAGE_CHARS} 文字以内にしてください。`);
    }

    const t = this.now();
    this.pushEntry(m, { kind: "human", at: t, text });
    m.mentionChainCount = 0;
    // Sending a message clears both auto hand-raise and manual pause (Spec 7.1 & 7.2).
    this.clearHandRaiseTimer(m.id);
    m.handRaised = null;
    m.manualPaused = false;
    if (m.systemPausedReason === "restarted") {
      delete m.systemPausedReason;
    }
    if (!this.wantsPause(m) && m.paused) {
      m.paused = false;
      this.startTimer(m);
    }
    await this.persist(m);
    this.scheduleEmit(m, true);
    this.wake(m.id);
    if (!this.wantsPause(m)) {
      this.ensureLoopRunning(m.id);
    }
    return snapshotOf(m, 0, t);
  }

  async handRaise(params: unknown, ctx: RuntimeCtx): Promise<MeetingSnapshot> {
    await this.ensureReady(ctx);
    if (!isObject(params)) throw new PluginError("挙手の指定が正しくありません。");
    const m = this.getMeetingOrThrow(params.id);
    if (m.status === "minutes" || m.status === "finished") {
      return snapshotOf(m, 0, this.now());
    }
    const raised = params.raised === true;
    const source: HandRaiseSource = params.source === "button" ? "button" : "typing";
    const t = this.now();

    if (raised) {
      // Do not downgrade an explicit button hand-raise to typing if already raised via button.
      const nextSource: HandRaiseSource = m.handRaised?.source === "button" && source === "typing" ? "button" : source;
      m.handRaised = { source: nextSource, updatedAt: t };
      m.updatedAt = t;
      this.armHandRaiseTimer(m);
      if (m.speakingParticipantIds.length === 0 && !m.paused) {
        this.stopTimer(m);
        m.paused = true;
      }
    } else {
      // Clearing input box only clears typing-triggered hand raise; button toggle clears any hand raise.
      if (m.handRaised && (source === "button" || m.handRaised.source === "typing")) {
        this.clearHandRaiseTimer(m.id);
        m.handRaised = null;
        m.updatedAt = t;
        // Never clears manualPaused (Spec 7.2)!
        if (!this.wantsPause(m) && m.paused) {
          m.paused = false;
          this.startTimer(m);
        }
      }
    }

    await this.persist(m);
    this.scheduleEmit(m);
    this.wake(m.id);
    if (!this.wantsPause(m)) {
      this.ensureLoopRunning(m.id);
    }
    return snapshotOf(m, 0, t);
  }

  async pause(params: unknown, ctx: RuntimeCtx): Promise<MeetingSnapshot> {
    await this.ensureReady(ctx);
    const id = isObject(params) ? params.id : undefined;
    const m = this.getMeetingOrThrow(id);
    if (m.status === "minutes" || m.status === "finished") {
      return snapshotOf(m, 0, this.now());
    }
    const t = this.now();
    m.manualPaused = true;
    m.updatedAt = t;
    // If nothing is currently generating, pause timer right away; otherwise wait for current turn to finish.
    if (m.speakingParticipantIds.length === 0 && !m.paused) {
      this.stopTimer(m);
      m.paused = true;
    }
    await this.persist(m);
    this.scheduleEmit(m, true);
    return snapshotOf(m, 0, t);
  }

  async resume(params: unknown, ctx: RuntimeCtx): Promise<MeetingSnapshot> {
    await this.ensureReady(ctx);
    const id = isObject(params) ? params.id : undefined;
    const m = this.getMeetingOrThrow(id);
    if (m.status === "minutes" || m.status === "finished") {
      return snapshotOf(m, 0, this.now());
    }
    if (m.systemPausedReason === "too_few_ais" && this.activeParticipants(m).length <= 1) {
      throw new PluginError("参加できる AI が 1 体以下のため再開できません。退席した AI を戻すか、まとめに入ってください。");
    }
    const t = this.now();
    this.clearHandRaiseTimer(m.id);
    m.manualPaused = false;
    m.handRaised = null;
    delete m.systemPausedReason;
    m.paused = false;
    this.startTimer(m);
    m.updatedAt = t;
    await this.persist(m);
    this.scheduleEmit(m, true);
    this.wake(m.id);
    this.ensureLoopRunning(m.id);
    return snapshotOf(m, 0, t);
  }

  async wrapUp(params: unknown, ctx: RuntimeCtx): Promise<MeetingSnapshot> {
    await this.ensureReady(ctx);
    const id = isObject(params) ? params.id : undefined;
    const m = this.getMeetingOrThrow(id);
    if (m.status === "closing" || m.status === "minutes" || m.status === "finished") {
      return snapshotOf(m, 0, this.now());
    }
    const t = this.now();
    this.clearHandRaiseTimer(m.id);
    m.wrapUpRequested = true;
    m.manualPaused = false;
    m.handRaised = null;
    delete m.systemPausedReason;
    m.paused = false;
    m.updatedAt = t;
    await this.persist(m);
    this.scheduleEmit(m, true);
    this.wake(m.id);
    this.ensureLoopRunning(m.id);
    return snapshotOf(m, 0, t);
  }

  async rejoin(params: unknown, ctx: RuntimeCtx): Promise<MeetingSnapshot> {
    await this.ensureReady(ctx);
    if (!isObject(params)) throw new PluginError("指定が正しくありません。");
    const m = this.getMeetingOrThrow(params.id);
    const participantId = typeof params.participantId === "string" ? params.participantId : "";
    const p = m.participants.find((x) => x.id === participantId);
    if (!p) throw new PluginError("指定された参加 AI が見つかりません。");
    if (p.status === "active") return snapshotOf(m, 0, this.now());

    const t = this.now();
    p.status = "active";
    p.consecutiveFailures = 0;
    delete p.departedReason;
    this.pushEntry(m, { kind: "system", at: t, text: `${p.name} が会議に戻りました。`, participantId: p.id });

    if (m.systemPausedReason === "too_few_ais" && this.activeParticipants(m).length >= 2) {
      delete m.systemPausedReason;
      if (!this.wantsPause(m)) {
        m.paused = false;
        this.startTimer(m);
      }
    }
    await this.persist(m);
    this.scheduleEmit(m, true);
    this.wake(m.id);
    if (!this.wantsPause(m) && m.status !== "finished" && m.status !== "minutes") {
      this.ensureLoopRunning(m.id);
    }
    return snapshotOf(m, 0, t);
  }

  async retryMinutes(params: unknown, ctx: RuntimeCtx): Promise<MeetingSnapshot> {
    await this.ensureReady(ctx);
    const id = isObject(params) ? params.id : undefined;
    const m = this.getMeetingOrThrow(id);
    if (m.status !== "minutes") {
      throw new PluginError("議事録の再生成は議事録作成段階でのみ行えます。");
    }
    if (m.generatingMinutes) return snapshotOf(m, 0, this.now());
    delete m.minutesError;
    m.updatedAt = this.now();
    await this.persist(m);
    this.scheduleEmit(m, true);
    this.ensureLoopRunning(m.id);
    return snapshotOf(m, 0, this.now());
  }

  async remove(params: unknown, ctx: RuntimeCtx): Promise<{ id: string }> {
    await this.ensureReady(ctx);
    const id = isObject(params) ? params.id : undefined;
    const m = this.getMeetingOrThrow(id);
    this.removedIds.add(m.id);
    this.clearHandRaiseTimer(m.id);
    this.meetings.delete(m.id);
    this.lastRemovedAt = this.now();
    if (this.activeMeetingId === m.id) {
      this.activeMeetingId = null;
    }
    this.wake(m.id);
    this.aborts.get(m.id)?.abort();
    this.aborts.delete(m.id);
    await this.store.remove(m.id);
    this.sendEvent({
      id: m.id,
      status: "finished",
      paused: false,
      lastSeq: m.entries.at(-1)?.seq ?? 0,
      updatedAt: this.now(),
      activeMeetingId: this.activeMeetingId,
      revision: ++this.revision,
    });
    return { id: m.id };
  }

  // ---- Background Orchestration Loop ----

  private ensureLoopRunning(id: string): void {
    if (this.stopped || this.runningLoops.has(id)) return;
    const m = this.meetings.get(id);
    if (!m || m.status === "finished") return;
    this.runningLoops.add(id);
    void this.runMeeting(id).finally(() => {
      this.runningLoops.delete(id);
    });
  }

  private async runMeeting(id: string): Promise<void> {
    const m = this.meetings.get(id);
    if (!m || !this.ctx) return;

    try {
      if (m.status === "opening") {
        await this.runOpening(m);
        if (this.isGone(id)) return;
      }

      if (m.status === "discussing") {
        await this.runDiscussion(m);
        if (this.isGone(id)) return;
      }

      if (m.status === "closing") {
        await this.runClosing(m);
        if (this.isGone(id)) return;
      }

      if (m.status === "minutes") {
        await this.runMinutes(m);
      }
    } catch (e) {
      this.ctx?.log("meeting loop failed:", e);
    }
  }

  private async waitWhilePaused(m: Meeting, breakOnWrapUp: boolean): Promise<void> {
    while (!this.isGone(m.id)) {
      if (breakOnWrapUp && m.wrapUpRequested) return;
      if (!this.wantsPause(m)) {
        if (m.paused) {
          m.paused = false;
          this.startTimer(m);
          await this.persist(m);
          this.scheduleEmit(m, true);
        }
        return;
      }
      if (!m.paused) {
        this.stopTimer(m);
        m.paused = true;
        m.updatedAt = this.now();
        await this.persist(m);
        this.scheduleEmit(m, true);
      }
      await this.waitForWake(m.id);
    }
  }

  private async checkTooFewAIs(m: Meeting): Promise<boolean> {
    // From the last round on, nothing waits for another AI: the ones left speak, then the minutes are written.
    if (m.status === "closing" || m.status === "minutes") return false;
    if (this.activeParticipants(m).length <= 1 && !m.wrapUpRequested) {
      if (m.systemPausedReason !== "too_few_ais") {
        this.stopTimer(m);
        m.systemPausedReason = "too_few_ais";
        m.paused = true;
        this.pushEntry(m, {
          kind: "system",
          at: this.now(),
          text: "参加できる AI が 1 体以下になったため一時停止しました。AI を戻すか、まとめに入ってください。",
        });
        await this.persist(m);
        this.scheduleEmit(m, true);
      }
      return true;
    }
    return false;
  }

  private async runOpening(m: Meeting): Promise<void> {
    await this.waitWhilePaused(m, true);
    if (this.isGone(m.id)) return;
    if (m.wrapUpRequested) {
      await this.enterClosing(m);
      return;
    }

    // Prepare opening prompts if not yet assigned.
    if (Object.keys(m.openingPrompts).length === 0) {
      const count = m.participants.length;
      let prompts: string[] = DEFAULT_OPENING_PROMPTS.slice(0, count);
      const rewriteOutcome = await this.runCli(m, {
        config: m.router,
        prompt: buildOpeningRewritePrompt(m.topic, count),
        timeoutMs: this.turnTimeoutMs,
      });
      if (this.isGone(m.id)) return;
      if (rewriteOutcome.ok) {
        const parsed = parseOpeningRewriteJson(rewriteOutcome.text, count);
        if (parsed?.rewrite && parsed.prompts.length === count) {
          prompts = parsed.prompts;
        }
      }
      const assigned = shuffle(prompts, this.random);
      for (let i = 0; i < m.participants.length; i++) {
        m.openingPrompts[m.participants[i]!.id] = assigned[i]!;
      }
      await this.persist(m);
    }

    const pending = this.activeParticipants(m).filter((p) => !m.openingDoneIds.includes(p.id));
    if (pending.length > 0) {
      this.startTimer(m);
      m.speakingParticipantIds = pending.map((p) => p.id);
      m.updatedAt = this.now();
      await this.persist(m);
      this.scheduleEmit(m, true);

      // Call all opening participants in parallel and display as each completes (Spec 3.2).
      await Promise.allSettled(
        pending.map(async (p) => {
          const question = m.openingPrompts[p.id] ?? DEFAULT_OPENING_PROMPTS[0];
          const prompt = buildOpeningTurnPrompt(m, p, question);
          const result = await this.invokeParticipantTurn(m, p, prompt);
          if (this.isGone(m.id)) return;
          m.speakingParticipantIds = m.speakingParticipantIds.filter((id) => id !== p.id);

          if (!result.ok) {
            await this.handleTurnFailure(m, p, result.failure);
            return;
          }

          const t = this.now();
          p.consecutiveFailures = 0;
          p.turnCount += 1;
          m.aiTurnCount += 1;
          m.openingDoneIds.push(p.id);
          m.lastSpeakerId = p.id;
          m.consecutiveSpeakCount = 1;

          const canResearch =
            result.parsed.research !== null &&
            phaseOf(m, t) !== "late" &&
            m.researchCount < MAX_RESEARCH_PER_MEETING &&
            !p.researching;

          this.pushEntry(m, {
            kind: "ai",
            participantId: p.id,
            at: t,
            stage: "opening",
            phase: phaseOf(m, t),
            speech: result.parsed.speech,
            monologue: result.parsed.monologue,
            ...(canResearch && result.parsed.research ? { researchQuery: result.parsed.research } : {}),
            ...(result.parsed.sources ? { sources: result.parsed.sources } : {}),
          });
          await this.persist(m);
          this.scheduleEmit(m);

          if (canResearch && result.parsed.research) {
            this.startBackgroundResearch(m, p, result.parsed.research);
          }
        }),
      );
    }

    if (this.isGone(m.id)) return;
    m.speakingParticipantIds = [];

    if (m.wrapUpRequested || remainingMs(m, this.now()) <= 0 || m.aiTurnCount >= m.maxTurns) {
      await this.enterClosing(m);
      return;
    }

    await this.checkTooFewAIs(m);
    m.status = "discussing";
    m.updatedAt = this.now();
    await this.persist(m);
    this.scheduleEmit(m, true);
  }

  private async runDiscussion(m: Meeting): Promise<void> {
    while (!this.isGone(m.id) && m.status === "discussing") {
      await this.waitWhilePaused(m, true);
      if (this.isGone(m.id)) return;

      if (m.wrapUpRequested || remainingMs(m, this.now()) <= 0 || m.aiTurnCount >= m.maxTurns) {
        await this.enterClosing(m);
        return;
      }

      if (await this.checkTooFewAIs(m)) {
        continue;
      }

      const eligible = this.activeParticipants(m).filter((p) => !p.researching);
      if (eligible.length === 0) {
        // Every active AI is currently performing web search; wait until one completes or pauses.
        await this.waitForWake(m.id);
        continue;
      }

      this.startTimer(m);
      const picked = await this.pickNextSpeaker(m, eligible);
      if (this.isGone(m.id)) return;
      if (m.wrapUpRequested) {
        await this.enterClosing(m);
        return;
      }
      if (this.wantsPause(m)) {
        continue;
      }

      const { speaker, routerPrompt, pendingResearch } = picked;
      const tStart = this.now();
      const phase = phaseOf(m, tStart);
      const canResearch =
        pendingResearch === null &&
        phase !== "late" &&
        m.researchCount < MAX_RESEARCH_PER_MEETING &&
        !speaker.researching;

      m.speakingParticipantIds = [speaker.id];
      m.updatedAt = tStart;
      await this.persist(m);
      this.scheduleEmit(m);

      const prompt = buildDiscussionTurnPrompt(m, speaker, tStart, {
        routerPrompt,
        pendingResearch,
        isClosing: false,
        canResearch,
      });

      const result = await this.invokeParticipantTurn(m, speaker, prompt);
      if (this.isGone(m.id)) return;
      m.speakingParticipantIds = [];

      if (!result.ok) {
        // If reporting pending research failed, drop it so we don't loop infinitely on it.
        if (pendingResearch) delete m.pendingResearch[speaker.id];
        await this.handleTurnFailure(m, speaker, result.failure);
        continue;
      }

      if (pendingResearch) {
        delete m.pendingResearch[speaker.id];
      }

      const tEnd = this.now();
      speaker.consecutiveFailures = 0;
      speaker.turnCount += 1;
      m.aiTurnCount += 1;
      if (m.lastSpeakerId === speaker.id) {
        m.consecutiveSpeakCount += 1;
      } else {
        m.lastSpeakerId = speaker.id;
        m.consecutiveSpeakCount = 1;
      }

      const sources = result.parsed.sources ?? (pendingResearch && pendingResearch.sources.length > 0 ? pendingResearch.sources : undefined);
      const triggerResearch = canResearch && result.parsed.research !== null;

      this.pushEntry(m, {
        kind: "ai",
        participantId: speaker.id,
        at: tEnd,
        stage: "discussing",
        phase: phaseOf(m, tEnd),
        speech: result.parsed.speech,
        monologue: result.parsed.monologue,
        ...(triggerResearch && result.parsed.research ? { researchQuery: result.parsed.research } : {}),
        ...(sources && sources.length > 0 ? { sources } : {}),
      });

      // If pause/hand-raise arrived while generating, stop timer right after saving this utterance (Spec 7.1 & 7.2).
      if (this.wantsPause(m) && !m.wrapUpRequested) {
        this.stopTimer(m);
        m.paused = true;
      }
      await this.persist(m);
      this.scheduleEmit(m);

      if (triggerResearch && result.parsed.research) {
        this.startBackgroundResearch(m, speaker, result.parsed.research);
      }
    }
  }

  private async pickNextSpeaker(
    m: Meeting,
    eligible: readonly Participant[],
  ): Promise<{ speaker: Participant; routerPrompt: string | null; pendingResearch: PendingResearch | null }> {
    // Rule 1: AI that finished a web search speaks next (no router call).
    const withResearch = eligible
      .filter((p) => m.pendingResearch[p.id] !== undefined)
      .sort((a, b) => (m.pendingResearch[a.id]!.finishedAt - m.pendingResearch[b.id]!.finishedAt));
    if (withResearch[0]) {
      m.mentionChainCount = 0;
      return {
        speaker: withResearch[0],
        routerPrompt: null,
        pendingResearch: m.pendingResearch[withResearch[0].id]!,
      };
    }

    // Enforce consecutive speak limit (<= 2) whenever another eligible AI exists.
    const underLimit = eligible.filter((p) => !(p.id === m.lastSpeakerId && m.consecutiveSpeakCount >= MAX_CONSECUTIVE_SPEAKS));
    const pool = underLimit.length > 0 ? underLimit : eligible;

    // Rule 2: AI mentioned in the previous utterance (up to 4 times in a row, no router call).
    if (m.mentionChainCount < MAX_MENTION_CHAIN) {
      const mentioned = detectMentionedParticipant(m, pool);
      if (mentioned) {
        m.mentionChainCount += 1;
        return { speaker: mentioned, routerPrompt: null, pendingResearch: null };
      }
    }

    // Rule 3: Router model selects next speaker and optional hidden 1-sentence question.
    m.mentionChainCount = 0;
    const routerOutcome = await this.runCli(m, {
      config: m.router,
      prompt: buildRouterPrompt(m, pool, this.now()),
      timeoutMs: this.turnTimeoutMs,
    });

    if (routerOutcome.ok) {
      const decision = parseRouterJson(routerOutcome.text);
      if (decision) {
        const picked =
          pool.find((p) => p.id === decision.next) ??
          pool.find((p) => p.name.toLowerCase() === decision.next.toLowerCase());
        if (picked) {
          return { speaker: picked, routerPrompt: decision.prompt, pendingResearch: null };
        }
      }
    }

    // Fallback (Spec 4): least-spoken eligible AI.
    const leastSpoken = [...pool].sort((a, b) => a.turnCount - b.turnCount)[0]!;
    return { speaker: leastSpoken, routerPrompt: null, pendingResearch: null };
  }

  private startBackgroundResearch(m: Meeting, participant: Participant, query: string): void {
    const t = this.now();
    m.researchCount += 1;
    participant.researching = { query, startedAt: t };
    m.updatedAt = t;
    void this.persist(m);
    this.scheduleEmit(m);

    void (async () => {
      const outcome = await this.runCli(m, {
        config: { agent: participant.agent, model: participant.model, modelLabel: participant.modelLabel, effort: participant.effort },
        prompt: buildResearchPrompt(m.topic, participant.name, query),
        timeoutMs: this.researchTimeoutMs,
        allowWebSearch: true,
      });

      if (this.isGone(m.id)) return;
      participant.researching = null;

      if (!outcome.ok && outcome.kind === "command_violation") {
        await this.departParticipant(m, participant, outcome.reason);
        return;
      }

      // Spec 6: discard research that finishes after closing / minutes / finished started.
      if (m.status === "closing" || m.status === "minutes" || m.status === "finished") {
        await this.persist(m);
        this.scheduleEmit(m);
        return;
      }

      const found = outcome.ok ? parseResearchJson(outcome.text) : { found: false, summary: "", sources: [], failure: outcome.reason };
      m.pendingResearch[participant.id] = { query, ...found, finishedAt: this.now() };
      m.updatedAt = this.now();
      await this.persist(m);
      this.scheduleEmit(m);
      this.wake(m.id);
    })();
  }

  private async enterClosing(m: Meeting): Promise<void> {
    if (m.status === "closing" || m.status === "minutes" || m.status === "finished") return;
    this.stopTimer(m);
    m.status = "closing";
    // An AI that left in the opening round may have set it: from here on the meeting does not wait for another AI.
    if (m.systemPausedReason === "too_few_ais") delete m.systemPausedReason;
    m.pendingResearch = {};
    for (const p of m.participants) {
      p.researching = null;
    }
    const reason = m.wrapUpRequested
      ? "まとめに入ります（ラスト1周）。"
      : remainingMs(m, this.now()) <= 0
        ? "制限時間に達したため、ラスト1周に入ります。"
        : "発言数の上限に達したため、ラスト1周に入ります。";
    this.pushEntry(m, { kind: "system", at: this.now(), text: reason });
    await this.persist(m);
    this.scheduleEmit(m, true);
  }

  private async runClosing(m: Meeting): Promise<void> {
    // Spec 3.4: Active AIs speak once each in ascending order of turnCount.
    const order = this.activeParticipants(m)
      .filter((p) => !m.closingDoneIds.includes(p.id))
      .sort((a, b) => a.turnCount - b.turnCount);

    for (const p of order) {
      if (this.isGone(m.id)) return;
      // Human can still pause / raise hand / send messages until minutes start (Spec 3.4).
      await this.waitWhilePaused(m, false);
      if (this.isGone(m.id)) return;
      if (p.status !== "active" || m.closingDoneIds.includes(p.id)) continue;

      const tStart = this.now();
      m.speakingParticipantIds = [p.id];
      m.updatedAt = tStart;
      await this.persist(m);
      this.scheduleEmit(m);

      const prompt = buildDiscussionTurnPrompt(m, p, tStart, {
        isClosing: true,
        canResearch: false,
      });

      const result = await this.invokeParticipantTurn(m, p, prompt);
      if (this.isGone(m.id)) return;
      m.speakingParticipantIds = [];

      if (!result.ok) {
        m.closingDoneIds.push(p.id);
        await this.handleTurnFailure(m, p, result.failure);
        continue;
      }

      const tEnd = this.now();
      p.consecutiveFailures = 0;
      p.turnCount += 1;
      m.closingDoneIds.push(p.id);

      this.pushEntry(m, {
        kind: "ai",
        participantId: p.id,
        at: tEnd,
        stage: "closing",
        speech: result.parsed.speech,
        monologue: result.parsed.monologue,
      });

      if (this.wantsPause(m)) {
        m.paused = true;
      }
      await this.persist(m);
      this.scheduleEmit(m);
    }

    if (this.isGone(m.id)) return;
    // Wait once more in case human raised hand during the very last closing utterance (Spec 3.4).
    await this.waitWhilePaused(m, false);
    if (this.isGone(m.id)) return;

    this.clearHandRaiseTimer(m.id);
    m.status = "minutes";
    m.manualPaused = false;
    m.handRaised = null;
    delete m.systemPausedReason;
    m.paused = false;
    m.updatedAt = this.now();
    await this.persist(m);
    this.scheduleEmit(m, true);
  }

  private async runMinutes(m: Meeting): Promise<void> {
    if (m.minutes !== undefined) {
      m.status = "finished";
      m.finishedAt = m.finishedAt ?? this.now();
      if (this.activeMeetingId === m.id) this.activeMeetingId = null;
      await this.persist(m);
      this.scheduleEmit(m, true);
      return;
    }

    m.generatingMinutes = true;
    delete m.minutesError;
    m.updatedAt = this.now();
    await this.persist(m);
    this.scheduleEmit(m, true);

    let outcome: CliOutcome;
    try {
      outcome = await this.writeMinutes(m);
    } catch (e) {
      // Left as being written, the minutes could not be tried again.
      this.ctx?.log("writing the minutes failed:", e);
      outcome = { ok: false, kind: "error", reason: shortReason(e instanceof Error ? e.message : String(e), "思わぬ失敗が起きました") };
    }

    if (this.isGone(m.id)) return;
    m.generatingMinutes = false;

    if (!outcome.ok) {
      m.minutesError = outcome.reason;
      m.updatedAt = this.now();
      await this.persist(m);
      this.scheduleEmit(m, true);
      return;
    }

    const t = this.now();
    const minutesText = outcome.text.trim();
    const next: Meeting = {
      ...m,
      minutes: minutesText,
      status: "finished",
      finishedAt: t,
      updatedAt: t,
    };
    delete next.minutesError;
    // Persist the finished state to disk before flipping in-memory status so any reader seeing
    // status === "finished" finds the finished record on disk (unless that save failed; it is tried again).
    // The retry of an earlier save would write `m`, not finished yet, over it.
    clearTimeout(this.saveRetryTimers.get(m.id));
    this.saveRetryTimers.delete(m.id);
    await this.persist(next);
    if (this.isGone(m.id)) return;
    m.minutes = minutesText;
    delete m.minutesError;
    m.status = "finished";
    m.finishedAt = t;
    m.updatedAt = t;
    if (this.activeMeetingId === m.id) {
      this.activeMeetingId = null;
    }
    this.scheduleEmit(m, true);
  }

  private writeMinutes(m: Meeting): Promise<CliOutcome> {
    const prompt = buildMinutesPrompt(m);
    const writer = m.minutesWriter;
    if (writer.agent === "antigravity") {
      return runAgyMinutes({
        config: writer,
        prompt,
        agyDir: this.store.agyMinutesDir,
        timeoutMs: this.minutesTimeoutMs,
        agyBin: this.agyBin,
        signal: this.signalOf(m.id),
      });
    }
    return this.runCli(m, {
      config: {
        agent: writer.agent,
        model: writer.model,
        modelLabel: writer.modelLabel,
        effort: writer.effort,
      },
      prompt,
      timeoutMs: this.minutesTimeoutMs,
    });
  }

  /** Invoke a participant CLI once, retrying once if JSON shape is invalid (Spec 5.2). */
  private async invokeParticipantTurn(
    m: Meeting,
    participant: Participant,
    prompt: string,
  ): Promise<{ ok: true; parsed: ParsedTurn } | { ok: false; failure: Extract<CliOutcome, { ok: false }> }> {
    const config: ModelConfig = {
      agent: participant.agent,
      model: participant.model,
      modelLabel: participant.modelLabel,
      effort: participant.effort,
    };

    for (let attempt = 0; attempt < 2; attempt++) {
      const actualPrompt =
        attempt === 0
          ? prompt
          : `${prompt}\n\n前回の応答は指定の JSON 形式ではありませんでした。必ず {"speech": "...", "monologue": null, "research": null} の形の JSON オブジェクトのみを返してください。`;

      const outcome = await this.runCli(m, {
        config,
        prompt: actualPrompt,
        timeoutMs: this.turnTimeoutMs,
      });

      if (!outcome.ok) {
        return { ok: false, failure: outcome };
      }

      const parsed = parseTurnJson(outcome.text);
      if (parsed) {
        return { ok: true, parsed };
      }
    }

    return { ok: false, failure: { ok: false, kind: "error", reason: "応答の形式が崩れていました" } };
  }

  private async departParticipant(m: Meeting, p: Participant, reason: string): Promise<void> {
    p.status = "departed";
    p.departedReason = reason;
    p.researching = null;
    delete m.pendingResearch[p.id];
    this.pushEntry(m, {
      kind: "system",
      at: this.now(),
      text: `${p.name} が退席しました（${reason}）。`,
      participantId: p.id,
    });
    await this.checkTooFewAIs(m);
    await this.persist(m);
    this.scheduleEmit(m, true);
  }

  private async handleTurnFailure(m: Meeting, p: Participant, failure: Extract<CliOutcome, { ok: false }>): Promise<void> {
    // Immediate departure for command violation, auth expiry, or usage quota limit (Spec 8 & 11.2).
    if (failure.kind === "command_violation" || failure.kind === "auth" || failure.kind === "quota") {
      await this.departParticipant(m, p, failure.reason);
      return;
    }

    p.consecutiveFailures += 1;
    this.pushEntry(m, {
      kind: "system",
      at: this.now(),
      text: `${p.name} の発言を飛ばしました（${failure.reason}）。`,
      participantId: p.id,
    });

    if (p.consecutiveFailures >= MAX_CONSECUTIVE_FAILURES) {
      await this.departParticipant(m, p, `${MAX_CONSECUTIVE_FAILURES}回続けて失敗しました`);
      return;
    }

    await this.persist(m);
    this.scheduleEmit(m);
  }
}
