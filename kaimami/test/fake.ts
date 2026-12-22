// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Fake agents for the tests of the daemon part: a Spawn whose processes are played by the test, so that no agent's CLI
// runs. Each process keeps the lines written to its stdin, and ends when the test says (exit) or when it is stopped.
import { once } from "node:events";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { PassThrough } from "node:stream";
import type { Proc, Spawn } from "../src/daemon/proc.ts";

export interface Played {
  command: string;
  args: string[];
  cwd: string;
  /** The lines written to its stdin. */
  lines: string[];
  /** Whether its stdin was closed. */
  closed: boolean;
  /** Whether it was stopped (SIGTERM to its group). */
  stopped: boolean;
  /** Set for one that goes on after SIGTERM, until the test ends it. */
  stubborn?: boolean;
  /** Writes a line (JSON when not a string) to its stdout. */
  say(m: unknown): void;
  /** Writes to its stderr. */
  complain(text: string): void;
  /** Ends it with `code` once what it wrote was read. */
  exit(code: number | null): void;
  /** Makes it fail to start, as a command that is not there. */
  missing(): void;
  /** Called with each line written to its stdin while it runs. */
  onLine?: (line: string) => void;
}

export function fakeSpawn(play: (p: Played) => void = () => {}) {
  const played: Played[] = [];
  const spawn: Spawn = (command, args, cwd) => {
    const stdin = new PassThrough();
    const stdout = new PassThrough();
    const stderr = new PassThrough();
    let settle!: { resolve: (code: number | null) => void; reject: (e: unknown) => void };
    const exited = new Promise<number | null>((resolve, reject) => (settle = { resolve, reject }));
    let ended = false;
    const p: Played = {
      command,
      args,
      cwd,
      lines: [],
      closed: false,
      stopped: false,
      say: (m) => void stdout.write(`${typeof m === "string" ? m : JSON.stringify(m)}\n`),
      complain: (text) => void stderr.write(text),
      exit(code) {
        if (ended) return;
        ended = true;
        stdout.end();
        stderr.end();
        void Promise.all([once(stdout, "end"), once(stderr, "end")]).then(() => settle.resolve(code));
      },
      missing() {
        ended = true;
        settle.reject(Object.assign(new Error(`spawn ${command} ENOENT`), { code: "ENOENT" }));
      },
    };
    let buffer = "";
    stdin.setEncoding("utf8");
    stdin.on("data", (chunk: string) => {
      buffer += chunk;
      for (let nl = buffer.indexOf("\n"); nl >= 0; nl = buffer.indexOf("\n")) {
        const line = buffer.slice(0, nl);
        buffer = buffer.slice(nl + 1);
        p.lines.push(line);
        if (!ended) p.onLine?.(line);
      }
    });
    stdin.on("end", () => (p.closed = true));
    const proc: Proc = {
      stdin,
      stdout,
      stderr,
      exited,
      stop() {
        p.stopped = true;
        if (!p.stubborn) p.exit(null);
      },
    };
    played.push(p);
    play(p);
    return proc;
  };
  return { spawn, played };
}

/** How long, in ms, a test waits for what is to happen: longer than a slow machine takes, so that only what never does fails. */
const LONGEST = 20_000;

/** Waits until `ok` holds, for at most LONGEST. */
export async function until(ok: () => boolean, what = "the condition"): Promise<void> {
  const end = Date.now() + LONGEST;
  while (!ok()) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 5));
  }
}

/** What `p` gives, waited for at most LONGEST: a peek that never ends fails the test rather than hold it. */
export async function soon<T>(p: Promise<T>, what: string): Promise<T> {
  let timer: NodeJS.Timeout | undefined;
  const late = new Promise<never>((_, reject) => (timer = setTimeout(() => reject(new Error(`timed out waiting for ${what}`)), LONGEST)));
  try {
    return await Promise.race([p, late]);
  } finally {
    clearTimeout(timer);
  }
}

/** A new empty folder in the system's temporary folder. */
export const tempDir = (name: string) => fs.mkdtempSync(path.join(os.tmpdir(), `kaimami-${name}-`));

/** What is in a folder, [] when it is not there. */
export const listed = (dir: string) => (fs.existsSync(dir) ? fs.readdirSync(dir) : []);

/** Claude Code's answer (--output-format json). */
export const claudeAnswer = (result: string, more: object = {}) => JSON.stringify({ type: "result", subtype: "success", is_error: false, result, ...more });
