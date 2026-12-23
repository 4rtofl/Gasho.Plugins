// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Fake claude, codex and agy that run as processes of their own, as the real ones do. They never call an AI.
import fs from "node:fs";
import path from "node:path";

/** Writes a Node.js script (ES module) that runs as the command `name`, and returns its path. */
export function writeScript(dir: string, name: string, body: string): string {
  const file = path.join(dir, `${name}.mjs`);
  fs.writeFileSync(file, `#!${process.execPath}\n${body}`, { mode: 0o755 });
  return file;
}

/** What a hanging fake noted: its process, and the `sleep` it started. */
export interface Hung {
  name: string;
  pid: number;
  child: number;
}

export interface HangingClis {
  claudeBin: string;
  codexBin: string;
  agyBin: string;
  /** Those that hang or hung, in the order they noted it. */
  hung(): Hung[];
  /** Ends what a failed test left. */
  clean(): void;
}

export const alive = (pid: number): boolean => {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
};

/** A claude, codex and agy that never answer a prompt, nor `codex app-server` and `agy models`; each starts a `sleep`. */
export function hangingClis(dir: string, opts: { ignoresTerm?: boolean } = {}): HangingClis {
  const notes = path.join(dir, "hung.jsonl");
  fs.writeFileSync(notes, "");
  const script = (name: string) =>
    writeScript(
      dir,
      name,
      `import { spawn } from "node:child_process";
import fs from "node:fs";
import readline from "node:readline";
const hang = () => {
  ${opts.ignoresTerm ? 'process.on("SIGTERM", () => {});' : ""}
  const child = spawn("sleep", ["60"], { stdio: "ignore" });
  fs.appendFileSync(${JSON.stringify(notes)}, JSON.stringify({ name: ${JSON.stringify(name)}, pid: process.pid, child: child.pid }) + "\\n");
  setInterval(() => {}, 1000);
};
if (process.argv[2] === "acp") {
  readline.createInterface({ input: process.stdin }).on("line", (line) => {
    const req = JSON.parse(line);
    if (req.method === "session/prompt") hang();
    else console.log(JSON.stringify({ jsonrpc: "2.0", id: req.id, result: { protocolVersion: 1, sessionId: "s1" } }));
  });
} else hang();
`,
    );
  const hung = () =>
    fs
      .readFileSync(notes, "utf8")
      .split("\n")
      .filter(Boolean)
      .map((line) => JSON.parse(line) as Hung);
  return {
    claudeBin: script("claude"),
    codexBin: script("codex"),
    agyBin: script("agy"),
    hung,
    clean() {
      for (const pid of hung().flatMap((h) => [h.pid, h.child])) if (alive(pid)) process.kill(pid, "SIGKILL");
    },
  };
}
