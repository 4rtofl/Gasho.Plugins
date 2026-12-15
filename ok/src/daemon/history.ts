// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the person sent after the replies OK predicted for, kept in the plugin's folder (ctx.dataDir) on the working
// server, so that the next predictions take them as examples (predict.ts). It is not sent anywhere else.
import fs from "node:fs/promises";
import path from "node:path";

/** A reply OK predicted for, and what the person sent after it. */
export interface Example {
  /** The folder of the session (its cwd). */
  cwd: string;
  /** When the reply ended (SessionInfo.lastActivityAt). */
  at: number;
  /** The end of the reply. */
  reply: string;
  /** The suggestions shown for it, the likeliest first. */
  prompts: string[];
  /** What the person sent next: a suggestion, pressed or typed, or anything else they typed. */
  sent: string;
  /** The number (from 1) of the suggestion sent, null when what was sent is none of them. */
  picked: number | null;
}

/** The suggestions for the latest reply of a session, kept until the transcript has what the person sent after it. */
export type Pending = Omit<Example, "sent" | "picked">;

/** What history.json holds. */
export interface History {
  /** The oldest first. */
  examples: Example[];
  /** By session id. */
  pending: Record<string, Pending>;
}

/** An example given to a prediction, and whether it is of the same folder as the session predicted for. */
export type Shown = Example & { here: boolean };

export const HISTORY_FILE = "history.json";
/** The examples kept: the newest ones. */
export const HISTORY_MAX = 1000;
/** The sessions whose suggestions are kept until the person answers: those of the newest replies. */
export const PENDING_MAX = 100;

const isStrings = (v: unknown): v is string[] => Array.isArray(v) && v.every((s) => typeof s === "string");

function pendingOf(v: unknown): Pending | undefined {
  const p = v as Partial<Pending> | null;
  if (!p || typeof p !== "object" || typeof p.cwd !== "string" || typeof p.at !== "number" || typeof p.reply !== "string" || !isStrings(p.prompts)) return undefined;
  return { cwd: p.cwd, at: p.at, reply: p.reply, prompts: p.prompts };
}

function exampleOf(v: unknown): Example | undefined {
  const p = pendingOf(v);
  const e = v as Partial<Example>;
  if (!p || typeof e.sent !== "string" || !(e.picked === null || Number.isInteger(e.picked))) return undefined;
  return { ...p, sent: e.sent, picked: e.picked as number | null };
}

/** The history in `dir`: empty when there is none or it cannot be read as JSON, without what is not of its shape. */
export async function readHistory(dir: string): Promise<History> {
  let raw: string;
  try {
    raw = await fs.readFile(path.join(dir, HISTORY_FILE), "utf8");
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code === "ENOENT") return { examples: [], pending: {} };
    throw e;
  }
  let v: { examples?: unknown; pending?: unknown } | null;
  try {
    v = JSON.parse(raw);
  } catch {
    return { examples: [], pending: {} };
  }
  const examples = Array.isArray(v?.examples) ? v.examples.map(exampleOf).filter((e) => e !== undefined) : [];
  const pending: Record<string, Pending> = {};
  if (v?.pending && typeof v.pending === "object") {
    for (const [id, p] of Object.entries(v.pending)) {
      const ok = pendingOf(p);
      if (ok) pending[id] = ok;
    }
  }
  return { examples, pending };
}

/** Writes the history, keeping the newest HISTORY_MAX examples and PENDING_MAX sessions, all at once (a new file renamed). */
export async function writeHistory(dir: string, h: History): Promise<void> {
  const examples = h.examples.slice(-HISTORY_MAX);
  const pending = Object.fromEntries(
    Object.entries(h.pending)
      .sort(([, a], [, b]) => b.at - a.at)
      .slice(0, PENDING_MAX),
  );
  await fs.mkdir(dir, { recursive: true });
  const file = path.join(dir, HISTORY_FILE);
  const tmp = `${file}.${process.pid}.tmp`;
  await fs.writeFile(tmp, JSON.stringify({ examples, pending }));
  await fs.rename(tmp, file);
}

let queue: Promise<unknown> = Promise.resolve();

/** Runs `f` once what was given before has finished, so that predictions of two sessions do not write over each other. */
function serially<T>(f: () => Promise<T>): Promise<T> {
  const run = queue.then(f);
  queue = run.catch(() => undefined);
  return run;
}

/** The number (from 1) of the suggestion the person sent, as a button sends it; null when they sent something else. */
export const pickedOf = (prompts: string[], sent: string): number | null => {
  const i = prompts.indexOf(sent.replace(/\s+/g, " ").trim());
  return i < 0 ? null : i + 1;
};

/** What the person sent after a reply of the transcript, the reply given by its end as Pending keeps it. */
export type SentAfter = (reply: string) => string | undefined;

/**
 * When the session's suggestions kept are for a reply before `at`, records what the person sent after it, if the
 * transcript has it, and forgets them. Gives the history.
 */
export function recordSent(dir: string, sessionId: string, at: number, sentAfter: SentAfter): Promise<History> {
  return serially(async () => {
    const h = await readHistory(dir);
    const p = h.pending[sessionId];
    if (p && p.at < at) {
      const sent = sentAfter(p.reply);
      if (sent !== undefined) h.examples.push({ ...p, sent, picked: pickedOf(p.prompts, sent) });
      delete h.pending[sessionId];
      await writeHistory(dir, h);
    }
    return h;
  });
}

/** Keeps the suggestions given for the session's latest reply, unless those of a later reply are kept. */
export function keepPending(dir: string, sessionId: string, p: Pending): Promise<void> {
  return serially(async () => {
    const h = await readHistory(dir);
    const had = h.pending[sessionId];
    if (had && had.at > p.at) return;
    h.pending[sessionId] = p;
    await writeHistory(dir, h);
  });
}

/** Removes the whole history: the examples and the suggestions waiting for an answer. */
export function clearHistory(dir: string): Promise<void> {
  return serially(() => fs.rm(path.join(dir, HISTORY_FILE), { force: true }));
}

/** Up to `n` examples, the newest first: those of `cwd`, then, for as many as are missing, those of other folders. */
export function examplesFor(examples: Example[], cwd: string, n: number): Shown[] {
  const newest = examples.toReversed();
  const here = newest.filter((e) => e.cwd === cwd).slice(0, n);
  const other = newest.filter((e) => e.cwd !== cwd).slice(0, n - here.length);
  return [...here.map((e) => ({ ...e, here: true })), ...other.map((e) => ({ ...e, here: false }))];
}
