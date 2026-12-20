// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The peeks that answered, kept by session in the plugin's folder on the working server (ctx.dataDir/answers/<id>.json),
// so that the panel shows them whenever and wherever it is opened (README.md「答えを残す」). They go nowhere else. The
// SDK does not tell when a session is gone: the files of the sessions not peeked at for HISTORY.days are removed.
import fs from "node:fs/promises";
import path from "node:path";
import type { SavedPeek } from "../types.ts";

/** The peeks kept for a session (the newest), and the days a session's are kept after its last peek. Not settings. */
export const HISTORY = { max: 50, days: 30 };

const DAY = 24 * 60 * 60 * 1000;

const answersDir = (dataDir: string) => path.join(dataDir, "answers");
/** The session's id is checked (ID of job.ts) before it goes into the path. */
const fileOf = (dataDir: string, sessionId: string) => path.join(answersDir(dataDir), `${sessionId}.json`);

function savedOf(v: unknown): SavedPeek | undefined {
  const p = v as Partial<SavedPeek> | null;
  if (!p || typeof p.question !== "string" || typeof p.answer !== "string" || typeof p.at !== "number") return undefined;
  return { question: p.question, answer: p.answer, at: p.at };
}

/** The session's saved peeks, the oldest first: none when there is no file or it is not of the shape this writes. */
async function readSaved(dataDir: string, sessionId: string): Promise<SavedPeek[]> {
  let raw: string;
  try {
    raw = await fs.readFile(fileOf(dataDir, sessionId), "utf8");
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code === "ENOENT") return [];
    throw e;
  }
  let v: { peeks?: unknown } | null;
  try {
    v = JSON.parse(raw);
  } catch {
    return [];
  }
  return Array.isArray(v?.peeks) ? v.peeks.map(savedOf).filter((p) => p !== undefined) : [];
}

let queue: Promise<unknown> = Promise.resolve();

/** Runs `f` once what was given before has finished, so that two forks that answer at once do not write over each other. */
function serially<T>(f: () => Promise<T>): Promise<T> {
  const run = queue.then(f);
  queue = run.catch(() => undefined);
  return run;
}

/** The saved peeks of the session's ids (checked before), the newest HISTORY.max of them all, the newest first. */
export async function savedPeeks(dataDir: string, sessionIds: string[]): Promise<SavedPeek[]> {
  const all = await serially(() => Promise.all(sessionIds.map((id) => readSaved(dataDir, id))));
  return all
    .flat()
    .sort((a, b) => b.at - a.at)
    .slice(0, HISTORY.max);
}

/** Removes the files of the sessions whose last peek (the file's mtime) is older than HISTORY.days. */
async function forgetStale(dataDir: string, log: (...args: unknown[]) => void): Promise<void> {
  let names: string[];
  try {
    names = await fs.readdir(answersDir(dataDir));
  } catch {
    return;
  }
  const before = Date.now() - HISTORY.days * DAY;
  for (const name of names) {
    const file = path.join(answersDir(dataDir), name);
    try {
      if ((await fs.stat(file)).mtimeMs < before) await fs.rm(file, { force: true });
    } catch (e) {
      log("could not forget", file, e);
    }
  }
}

/** Forgets the sessions gone stale: when the daemon part starts. */
export function forgetStaleSessions(dataDir: string, log: (...args: unknown[]) => void): Promise<void> {
  return serially(() => forgetStale(dataDir, log));
}

/**
 * Keeps a peek that answered, with the newest HISTORY.max of its session (the file written whole: a new file renamed),
 * and forgets the sessions gone stale meanwhile. A peek that cannot be kept is still shown: the failure is only logged.
 */
export function keepPeek(dataDir: string, sessionId: string, peek: SavedPeek, log: (...args: unknown[]) => void): Promise<void> {
  return serially(async () => {
    const file = fileOf(dataDir, sessionId);
    const peeks = [...(await readSaved(dataDir, sessionId)), peek].slice(-HISTORY.max);
    await fs.mkdir(path.dirname(file), { recursive: true });
    const tmp = `${file}.${process.pid}.tmp`;
    await fs.writeFile(tmp, JSON.stringify({ peeks }));
    await fs.rename(tmp, file);
    await forgetStale(dataDir, log);
  }).catch((e: unknown) => log("could not keep the peek of", sessionId, e));
}
