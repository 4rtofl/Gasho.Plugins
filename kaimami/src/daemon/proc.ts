// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The agents' processes. ctx.exec cannot be stopped when the person closes the panel, and cannot talk to agy acp over
// stdin, so every agent runs with node:child_process's spawn, in a process group of its own (detached), and is stopped
// with SIGTERM to the group, never SIGKILL (README.md「長引いたとき・やめたとき」). The tests give a Spawn of their own.
import { spawn } from "node:child_process";
import type { Readable, Writable } from "node:stream";

/** A running process. */
export interface Proc {
  stdin: Writable;
  stdout: Readable;
  stderr: Readable;
  /** Its exit code (null when a signal stopped it); rejects when it could not start (code ENOENT when not found). */
  exited: Promise<number | null>;
  /** SIGTERM to its process group. */
  stop(): void;
}

export type Spawn = (command: string, args: string[], cwd: string) => Proc;

export const spawnProc: Spawn = (command, args, cwd) => {
  const child = spawn(command, args, { cwd, stdio: ["pipe", "pipe", "pipe"], detached: true, env: { ...process.env, NO_COLOR: "1" } });
  let closed = false;
  const exited = new Promise<number | null>((resolve, reject) => {
    child.once("error", reject);
    child.once("close", (code) => {
      closed = true;
      resolve(code);
    });
  });
  // A process that ends before reading what was written to it fails the write with EPIPE: what it says is in its exit.
  child.stdin.on("error", () => {});
  return {
    stdin: child.stdin,
    stdout: child.stdout,
    stderr: child.stderr,
    exited,
    stop() {
      if (closed || child.pid === undefined) return;
      try {
        process.kill(-child.pid, "SIGTERM");
      } catch {
        // It ended meanwhile.
      }
    },
  };
};

/** What a process said before it ended. */
export interface Ended {
  code: number | null;
  stdout: string;
  stderr: string;
}

/** Output kept per stream: a longer answer is cut afterwards anyway. */
const MAX_OUTPUT = 4 * 1024 * 1024;

const keep = (stream: Readable, to: { text: string }) => {
  stream.setEncoding("utf8");
  stream.on("data", (chunk: string) => {
    if (to.text.length < MAX_OUTPUT) to.text += chunk;
  });
};

/** Runs `proc` to its end with its stdin closed, stopping it once `signal` is aborted. */
export async function collect(proc: Proc, signal: AbortSignal): Promise<Ended> {
  proc.stdin.end();
  const stdout = { text: "" };
  const stderr = { text: "" };
  keep(proc.stdout, stdout);
  keep(proc.stderr, stderr);
  const stop = () => proc.stop();
  if (signal.aborted) stop();
  else signal.addEventListener("abort", stop, { once: true });
  try {
    const code = await proc.exited;
    return { code, stdout: stdout.text, stderr: stderr.text };
  } finally {
    signal.removeEventListener("abort", stop);
  }
}

/** The first line of `text` that says something, cut to 200 characters. */
export const firstLine = (text: string): string | undefined =>
  text
    .split("\n")
    .map((l) => l.trim())
    .find((l) => l.length > 0)
    ?.slice(0, 200);
