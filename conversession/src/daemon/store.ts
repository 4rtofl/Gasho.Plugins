// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Persistent storage for Conversession meetings: dataDir/meetings/<meetingId>.json.
// Writes are atomic (temp file + rename) and serialized per meeting so concurrent updates never race.
import fs from "node:fs/promises";
import path from "node:path";
import type { Meeting, MeetingEntry, MeetingSnapshot, MeetingSummary } from "../types.ts";
import { MAX_RESEARCH_PER_MEETING, phaseOf } from "../types.ts";

export const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;

export function summaryOf(m: Meeting): MeetingSummary {
  return {
    id: m.id,
    topic: m.topic,
    createdAt: m.createdAt,
    updatedAt: m.updatedAt,
    ...(m.finishedAt !== undefined ? { finishedAt: m.finishedAt } : {}),
    status: m.status,
    paused: m.paused,
    durationMinutes: m.durationMinutes,
    elapsedMs: m.elapsedMs,
    runningSince: m.runningSince,
    aiTurnCount: m.aiTurnCount,
    maxTurns: m.maxTurns,
    participantCount: m.participants.length,
    entryCount: m.entries.length,
  };
}

export function snapshotOf(m: Meeting, afterSeq = 0, now = Date.now()): MeetingSnapshot {
  const lastSeq = m.entries.at(-1)?.seq ?? 0;
  const entries: MeetingEntry[] = afterSeq > 0 ? m.entries.filter((e) => e.seq > afterSeq) : [...m.entries];
  return {
    id: m.id,
    topic: m.topic,
    createdAt: m.createdAt,
    updatedAt: m.updatedAt,
    ...(m.finishedAt !== undefined ? { finishedAt: m.finishedAt } : {}),
    durationMinutes: m.durationMinutes,
    maxTurns: m.maxTurns,
    participants: m.participants.map((p) => ({ ...p, researching: p.researching ? { ...p.researching } : null })),
    router: { ...m.router },
    minutesWriter: { ...m.minutesWriter },
    status: m.status,
    phase: phaseOf(m, now),
    elapsedMs: m.elapsedMs,
    runningSince: m.runningSince,
    aiTurnCount: m.aiTurnCount,
    maxResearch: MAX_RESEARCH_PER_MEETING,
    researchCount: m.researchCount,
    manualPaused: m.manualPaused,
    handRaised: m.handRaised ? { ...m.handRaised } : null,
    ...(m.systemPausedReason ? { systemPausedReason: m.systemPausedReason } : {}),
    paused: m.paused,
    wrapUpRequested: m.wrapUpRequested,
    speakingParticipantIds: [...m.speakingParticipantIds],
    generatingMinutes: m.generatingMinutes,
    ...(m.minutes !== undefined ? { minutes: m.minutes } : {}),
    ...(m.minutesError !== undefined ? { minutesError: m.minutesError } : {}),
    lastSeq,
    entries,
  };
}

export class MeetingStore {
  readonly dataDir: string;
  readonly meetingsDir: string;
  readonly workDir: string;
  readonly agyMinutesDir: string;
  private writeQueues = new Map<string, Promise<unknown>>();
  private tmpSeq = 0;

  constructor(dataDir: string) {
    this.dataDir = dataDir;
    this.meetingsDir = path.join(dataDir, "meetings");
    this.workDir = path.join(dataDir, "work");
    this.agyMinutesDir = path.join(dataDir, "agy-minutes");
  }

  fileOf(id: string): string {
    return path.join(this.meetingsDir, `${id}.json`);
  }

  /** Ensure meetingsDir and empty workDir exist. */
  async ensureDirs(): Promise<void> {
    await fs.mkdir(this.meetingsDir, { recursive: true });
    await fs.mkdir(this.workDir, { recursive: true });
  }

  /** Save a meeting atomically, serialized per meeting ID. */
  save(meeting: Meeting): Promise<void> {
    const id = meeting.id;
    const payload = `${JSON.stringify(meeting, null, 2)}\n`;
    const prev = this.writeQueues.get(id) ?? Promise.resolve();
    const next = prev.then(
      async () => {
        await fs.mkdir(this.meetingsDir, { recursive: true });
        const file = this.fileOf(id);
        const tmp = `${file}.${process.pid}.${++this.tmpSeq}.tmp`;
        await fs.writeFile(tmp, payload, "utf8");
        await fs.rename(tmp, file);
      },
      async () => {
        await fs.mkdir(this.meetingsDir, { recursive: true });
        const file = this.fileOf(id);
        const tmp = `${file}.${process.pid}.${++this.tmpSeq}.tmp`;
        await fs.writeFile(tmp, payload, "utf8");
        await fs.rename(tmp, file);
      },
    );
    this.writeQueues.set(
      id,
      next.catch(() => undefined),
    );
    return next;
  }

  /** Read one meeting from disk; returns undefined if absent or invalid. */
  async read(id: string): Promise<Meeting | undefined> {
    if (!UUID_RE.test(id)) return undefined;
    try {
      const text = await fs.readFile(this.fileOf(id), "utf8");
      const raw = JSON.parse(text) as Partial<Meeting> | null;
      if (!raw || typeof raw !== "object" || raw.id !== id || typeof raw.topic !== "string" || !Array.isArray(raw.participants) || !Array.isArray(raw.entries)) {
        return undefined;
      }
      return raw as Meeting;
    } catch {
      return undefined;
    }
  }

  /** Read all persisted meetings from dataDir/meetings/*.json, newest first. */
  async readAll(): Promise<Meeting[]> {
    let files: string[];
    try {
      files = await fs.readdir(this.meetingsDir);
    } catch (e) {
      if ((e as NodeJS.ErrnoException).code === "ENOENT") return [];
      throw e;
    }
    const meetings: Meeting[] = [];
    for (const f of files) {
      if (!f.endsWith(".json")) continue;
      const id = f.slice(0, -5);
      if (!UUID_RE.test(id)) continue;
      const m = await this.read(id);
      if (m) meetings.push(m);
    }
    return meetings.sort((a, b) => b.updatedAt - a.updatedAt || b.createdAt - a.createdAt);
  }

  /** Delete a meeting JSON file. */
  async remove(id: string): Promise<void> {
    if (!UUID_RE.test(id)) return;
    const prev = this.writeQueues.get(id) ?? Promise.resolve();
    const next = prev.then(
      () => fs.rm(this.fileOf(id), { force: true }),
      () => fs.rm(this.fileOf(id), { force: true }),
    );
    this.writeQueues.set(
      id,
      next.catch(() => undefined),
    );
    await next;
    this.writeQueues.delete(id);
  }
}
