// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// A peek at a session (README.md「覗くたびにすること」): its agent's fork, asked once, in a folder of its own
// (ctx.dataDir/peeks/<id>/), which is cleaned up whether the fork answered, failed or was stopped, and swept when the
// daemon part starts after one that ended in the middle of a peek. Peeks of a session with the same question share one
// fork while it runs, and at most 2 forks run for a session and 4 in all: the others wait for their turn.
import { randomUUID } from "node:crypto";
import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { PluginError, type DaemonContext, type DaemonStartContext } from "@gasho/plugin-sdk/daemon";
import { AGENTS, MAX_QUESTION, WAITING_TOPIC, type CancelParams, type Peek, type PeekAgent, type PeekParams, type Waiting } from "../types.ts";
import { cleanAgy, forkAgy } from "./agy.ts";
import { forkClaude } from "./claude.ts";
import { forkCodex } from "./codex.ts";
import { ID, type Job, type Leftovers } from "./job.ts";
import { spawnProc, type Spawn } from "./proc.ts";
import { maxCharsOf, promptOf } from "./prompt.ts";

/** What the tests change. */
export interface Deps {
  spawn: Spawn;
  claudeDir: () => string;
  /** The length of a second of the setting timeoutSeconds, in ms. */
  second: number;
}

const defaults: Deps = {
  spawn: spawnProc,
  claudeDir: () => process.env.CLAUDE_CONFIG_DIR ?? path.join(os.homedir(), ".claude"),
  second: 1000,
};
let deps: Deps = defaults;

/** Replaces what is given of the dependencies (for the tests); none puts back the defaults. */
export function configure(d?: Partial<Deps>): void {
  deps = { ...defaults, ...d };
}

const FORKS: Record<PeekAgent, (job: Job) => Promise<string>> = { claude: forkClaude, codex: forkCodex, antigravity: forkAgy };

/** The forks that run at a time: for one session, and in all. Not a setting (README.md「同時に覗いたとき」). */
export const LIMITS = { session: 2, all: 4 };

/** The range of the setting timeoutSeconds (gasho-plugin.json): the method waits 120 s. */
export const TIMEOUT = { default: 90, min: 10, max: 110 };
export const timeoutSecondsOf = (v: unknown): number =>
  typeof v === "number" && Number.isFinite(v) ? Math.min(TIMEOUT.max, Math.max(TIMEOUT.min, Math.round(v))) : TIMEOUT.default;

/** The setting model: the session's, or a model of Claude Code's for Claude Code's sessions. */
const MODELS = ["session", "haiku", "sonnet"] as const;
const modelSettingOf = (v: unknown): (typeof MODELS)[number] => (MODELS.includes(v as (typeof MODELS)[number]) ? (v as (typeof MODELS)[number]) : "session");

/** A longer answer is cut: about maxChars was asked for. */
const cutAnswer = (text: string, maxChars: number) => (text.length > maxChars * 3 ? `${text.slice(0, maxChars * 3)}…` : text);

/** Peeks waiting for a fork to run, by the session they are of. */
class Slots {
  private readonly running = new Map<string, number>();
  private total = 0;
  private readonly queue: { session: string; go: () => void }[] = [];

  private fits(session: string): boolean {
    return this.total < LIMITS.all && (this.running.get(session) ?? 0) < LIMITS.session;
  }

  private take(session: string): void {
    this.total++;
    this.running.set(session, (this.running.get(session) ?? 0) + 1);
  }

  /** Resolves once a fork of `session` may run; `waits` is called when it has to wait first. */
  acquire(session: string, signal: AbortSignal, waits: () => void): Promise<void> {
    if (signal.aborted) return Promise.reject(signal.reason);
    if (this.fits(session)) {
      this.take(session);
      return Promise.resolve();
    }
    return new Promise((resolve, reject) => {
      const entry = {
        session,
        go: () => {
          signal.removeEventListener("abort", give);
          this.take(session);
          resolve();
        },
      };
      const give = () => {
        this.queue.splice(this.queue.indexOf(entry), 1);
        reject(signal.reason);
      };
      signal.addEventListener("abort", give, { once: true });
      this.queue.push(entry);
      waits();
    });
  }

  release(session: string): void {
    this.total--;
    const left = (this.running.get(session) ?? 1) - 1;
    if (left > 0) this.running.set(session, left);
    else this.running.delete(session);
    for (let i = 0; i < this.queue.length; i++) {
      const next = this.queue[i]!;
      if (!this.fits(next.session)) continue;
      this.queue.splice(i--, 1);
      next.go();
    }
  }
}

/** A fork that runs or waits for its turn, and the peeks that wait for its answer. */
interface Run {
  key: string;
  waiters: Set<string>;
  waiting: boolean;
  stop: AbortController;
  done: Promise<Peek>;
}

const slots = new Slots();
const runs = new Map<string, Run>();
const waiters = new Map<string, { run: Run; leave: () => void }>();
/** ctx.emit of the latest call, for the event of the peeks waiting for their turn. */
let emit: DaemonContext["emit"] | undefined;

function tellWaiting(): void {
  const waiting: Waiting = { waiters: [...runs.values()].filter((r) => r.waiting).flatMap((r) => [...r.waiters]) };
  try {
    emit?.(WAITING_TOPIC, waiting, { retain: true });
  } catch {
    // Only what the panel says while it waits.
  }
}

/** The params of `peek`, which come from the browser. */
function paramsOf(params: unknown): { question: string; waiter: string; model?: string } {
  const { question, waiter, model } = (params ?? {}) as Partial<Record<keyof PeekParams, unknown>>;
  if (typeof waiter !== "string" || !ID.test(waiter)) throw new PluginError("覗く手続きの ID が正しくありません。");
  if (question !== undefined && (typeof question !== "string" || question.length > MAX_QUESTION)) throw new PluginError(`質問は ${MAX_QUESTION} 字までです。`);
  if (model !== undefined && (typeof model !== "string" || !/^[\w.:[\]/-]{1,100}$/.test(model))) throw new PluginError("セッションのモデルが正しくありません。");
  return { question: (question ?? "").trim(), waiter, ...(model !== undefined ? { model } : {}) };
}

const peeksDir = (dataDir: string) => path.join(dataDir, "peeks");
const leftoversFile = (dir: string) => path.join(dir, "peek.json");

/** Removes what a peek left: Claude Code's folder with the link, agy's fork, and the peek's folder. */
async function cleanUp(dir: string, left: Leftovers, log: (...args: unknown[]) => void): Promise<void> {
  // Only Claude Code's folder of a peek folder: peek.json can be read after a crash, so it is checked once more.
  if (left.claudeProject && path.dirname(left.claudeProject) === path.join(deps.claudeDir(), "projects") && path.basename(left.claudeProject).includes("-peeks-")) {
    await fs.rm(left.claudeProject, { recursive: true, force: true }).catch((e: unknown) => log("could not remove", left.claudeProject, e));
  }
  if (left.agyConversation) {
    await cleanAgy(left.agyConversation, deps.spawn, dir).catch((e: unknown) => log("could not remove the conversation of agy", left.agyConversation, e));
  }
  await fs.rm(dir, { recursive: true, force: true }).catch((e: unknown) => log("could not remove", dir, e));
}

/** One fork, asked once, in a folder of its own, cleaned up however it ends. */
async function forkOnce(ctx: DaemonContext, agent: PeekAgent, job: Omit<Job, "dir" | "mark" | "spawn" | "claudeDir">): Promise<string> {
  const made = path.join(peeksDir(ctx.dataDir), randomUUID());
  await fs.mkdir(made, { recursive: true });
  // Claude Code names its folder in projects/ by the real path of the folder it runs in.
  const dir = await fs.realpath(made);
  let left: Leftovers = {};
  const mark = async (more: Leftovers) => {
    left = { ...left, ...more };
    await fs.writeFile(leftoversFile(dir), JSON.stringify(left));
  };
  try {
    return await FORKS[agent]({ ...job, dir, mark, spawn: deps.spawn, claudeDir: deps.claudeDir() });
  } finally {
    await cleanUp(dir, left, ctx.log);
  }
}

function why(signal: AbortSignal, timeoutSeconds: number): PluginError {
  return (signal.reason as Error | undefined)?.name === "TimeoutError"
    ? new PluginError(`${timeoutSeconds} 秒のうちに答えが返らなかったので、止めました。`)
    : new PluginError("覗くのを止めました。");
}

function startRun(ctx: DaemonContext, key: string, agent: PeekAgent, sessionId: string, cwd: string, question: string, model: string | undefined): Run {
  const stop = new AbortController();
  // ctx.settings changes when the setting does: read when the fork starts.
  const timeoutSeconds = timeoutSecondsOf(ctx.settings.timeoutSeconds);
  const maxChars = maxCharsOf(ctx.settings.maxChars);
  const run: Run = { key, waiters: new Set(), waiting: false, stop, done: Promise.resolve({ answer: "", at: 0 }) };
  run.done = (async () => {
    try {
      await slots.acquire(sessionId, stop.signal, () => {
        run.waiting = true;
        tellWaiting();
      });
    } catch {
      throw why(stop.signal, timeoutSeconds);
    }
    if (run.waiting) {
      run.waiting = false;
      tellWaiting();
    }
    try {
      const at = Date.now();
      const signal = AbortSignal.any([stop.signal, AbortSignal.timeout(timeoutSeconds * deps.second)]);
      try {
        const answer = await forkOnce(ctx, agent, { sessionId, cwd, prompt: promptOf(question, maxChars), model, signal });
        return { answer: cutAnswer(answer, maxChars), at };
      } catch (e) {
        if (signal.aborted) throw why(signal, timeoutSeconds);
        throw e;
      }
    } finally {
      slots.release(sessionId);
    }
  })();
  run.done
    .finally(() => {
      if (runs.get(key) === run) runs.delete(key);
    })
    .catch(() => {});
  runs.set(key, run);
  return run;
}

/** Stops waiting for a peek; its fork is stopped once nobody waits for it. */
function leave(waiter: string): void {
  waiters.get(waiter)?.leave();
}

/** A peek at the session of the call: what its fork answered, shared with the same question asked meanwhile. */
export async function peek(params: unknown, ctx: DaemonContext): Promise<Peek> {
  const session = ctx.session;
  if (!session) throw new PluginError("セッションが見つかりません。");
  const agent = session.agent ?? "claude";
  if (!AGENTS.includes(agent)) throw new PluginError("このエージェントのセッションは覗けません。");
  if (!ID.test(session.sessionId)) throw new PluginError("セッションの ID が正しくありません。");
  const { question, waiter, model } = paramsOf(params);
  if (waiters.has(waiter)) throw new PluginError("この覗きは、もう動いています。");
  emit = ctx.emit;
  const setting = modelSettingOf(ctx.settings.model);
  // Claude Code's: the setting's model, or the transcript's. Codex's and agy's: the session's.
  const forkModel = agent === "claude" ? (setting === "session" ? undefined : setting) : model;
  const key = JSON.stringify([session.sessionId, question, agent === "claude" ? setting : model]);
  const run = runs.get(key) ?? startRun(ctx, key, agent, session.sessionId, session.cwd, question, forkModel);
  return new Promise<Peek>((resolve, reject) => {
    const leaveRun = () => {
      ctx.signal.removeEventListener("abort", leaveRun);
      if (waiters.get(waiter)?.run !== run) return;
      waiters.delete(waiter);
      run.waiters.delete(waiter);
      reject(new PluginError("覗くのを止めました。"));
      if (run.waiters.size === 0) run.stop.abort();
      if (run.waiting) tellWaiting();
    };
    waiters.set(waiter, { run, leave: leaveRun });
    run.waiters.add(waiter);
    if (run.waiting) tellWaiting();
    if (ctx.signal.aborted) return leaveRun();
    ctx.signal.addEventListener("abort", leaveRun, { once: true });
    run.done
      .finally(() => {
        ctx.signal.removeEventListener("abort", leaveRun);
        if (waiters.get(waiter)?.run === run) waiters.delete(waiter);
      })
      .then(resolve, reject);
  });
}

/** `cancel`: the panel was closed, or its peek stopped. */
export function cancel(params: unknown): void {
  const { waiter } = (params ?? {}) as Partial<CancelParams>;
  if (typeof waiter !== "string") throw new PluginError("覗く手続きの ID が正しくありません。");
  leave(waiter);
}

/** Cleans up the peeks a daemon part that ended in the middle of them left (at start, when none runs). */
export async function sweep(ctx: DaemonStartContext): Promise<void> {
  let names: string[];
  try {
    names = await fs.readdir(peeksDir(ctx.dataDir));
  } catch {
    return;
  }
  for (const name of names) {
    const dir = path.join(peeksDir(ctx.dataDir), name);
    let left: Leftovers = {};
    try {
      const read = JSON.parse(await fs.readFile(leftoversFile(dir), "utf8")) as Partial<Record<keyof Leftovers, unknown>>;
      left = {
        ...(typeof read.claudeProject === "string" ? { claudeProject: read.claudeProject } : {}),
        ...(typeof read.agyConversation === "string" ? { agyConversation: read.agyConversation } : {}),
      };
    } catch {
      // No peek.json: nothing was made outside the folder yet.
    }
    await cleanUp(dir, left, ctx.log);
  }
}
