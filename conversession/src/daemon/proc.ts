// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The processes of claude, codex and agy. ctx.exec can neither write to a command's stdin nor stop it when its meeting
// is removed, so they run with node:child_process's spawn, each in a process group of its own (detached).
import { spawn, type ChildProcess } from "node:child_process";
import { setTimeout as sleep } from "node:timers/promises";
import type { ExecResult } from "@gasho/plugin-sdk/daemon";

/** After SIGTERM, a process group gets this long before SIGKILL: less than the 5 s gasho-daemon gives a plugin's `stop`. */
const KILL_MS = 3_000;
const POLL_MS = 20;

/** The process groups told to end, until they have. */
const ending = new Set<Promise<void>>();

/** Whether the group of `pid` was there to get `signal` (0 only asks). */
function signalGroup(pid: number, signal: NodeJS.Signals | 0): boolean {
  try {
    process.kill(-pid, signal);
    return true;
  } catch {
    return false;
  }
}

async function killWhatIsLeft(pid: number): Promise<void> {
  const until = Date.now() + KILL_MS;
  while (signalGroup(pid, 0)) {
    if (Date.now() >= until) {
      signalGroup(pid, "SIGKILL");
      return;
    }
    await sleep(POLL_MS);
  }
}

/** Ends `child` and what it started: SIGTERM, then SIGKILL to what is left. False when nothing of it was there. */
export function killProcessTree(child: ChildProcess | undefined): boolean {
  const pid = child?.pid;
  if (pid === undefined || !signalGroup(pid, "SIGTERM")) return false;
  const ended = killWhatIsLeft(pid).finally(() => ending.delete(ended));
  ending.add(ended);
  return true;
}

/** Resolves once every process told to end has, or got SIGKILL. */
export async function allEnded(): Promise<void> {
  await Promise.all(ending);
}

export interface RunOptions {
  /** Written to its stdin, which is then closed. */
  input: string;
  cwd: string;
  timeoutMs: number;
  /** Output kept, in bytes. More stops the command. */
  maxBuffer: number;
  /** Stops the command once aborted. */
  signal?: AbortSignal;
}

export type RunCommand = (command: string, args: string[], opts: RunOptions) => Promise<ExecResult>;

/** Runs a command to its end, as ctx.exec does (it rejects with the same ExecError), with `input` on its stdin. */
export const runCommand: RunCommand = (command, args, opts) =>
  new Promise((resolve, reject) => {
    const fail = (message: string, about: { code?: number | string; killed: boolean; stdout?: string; stderr?: string }) =>
      reject(Object.assign(new Error(`${command}: ${message}`), { stdout: "", stderr: "", ...about }));
    if (opts.signal?.aborted) {
      fail("aborted before it started", { killed: true });
      return;
    }
    // With no file descriptor left (EMFILE), Node gives it no streams, which spawn's own type does not say; "error" follows.
    const child: ChildProcess = spawn(command, args, {
      cwd: opts.cwd,
      env: { ...process.env, NO_COLOR: "1" },
      stdio: ["pipe", "pipe", "pipe"],
      detached: true,
    });
    const out: Buffer[] = [];
    const err: Buffer[] = [];
    let size = 0;
    let killed = false;
    let tooMuch = false;
    const stop = () => {
      if (!killed) killed = killProcessTree(child);
    };
    const timer = setTimeout(stop, opts.timeoutMs);
    opts.signal?.addEventListener("abort", stop, { once: true });
    const settle = () => {
      clearTimeout(timer);
      opts.signal?.removeEventListener("abort", stop);
    };
    const keep = (into: Buffer[]) => (chunk: Buffer) => {
      size += chunk.length;
      if (size > opts.maxBuffer) {
        tooMuch = true;
        stop();
      } else {
        into.push(chunk);
      }
    };
    child.stdout?.on("data", keep(out));
    child.stderr?.on("data", keep(err));
    child.on("error", (e: NodeJS.ErrnoException) => {
      settle();
      fail(e.message, { code: e.code, killed: false });
    });
    child.on("close", (code) => {
      settle();
      const stdout = Buffer.concat(out).toString("utf8");
      const stderr = Buffer.concat(err).toString("utf8");
      if (code === 0 && !killed && !tooMuch) resolve({ stdout, stderr });
      else fail(tooMuch ? "output too large" : killed ? "stopped" : `exit code ${code}`, { code: code ?? undefined, killed, stdout, stderr });
    });
    // Writing to a command that has ended or closed its stdin fails here; "close" says how it ended.
    child.stdin?.on("error", () => {});
    child.stdin?.end(opts.input);
  });
