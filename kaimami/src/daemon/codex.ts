// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Codex's fork (README.md「エージェントごとの方法」): `codex exec fork <id>` finds the parent by its id from any folder,
// and --ephemeral keeps the fork out of ~/.codex (its rollout and its row of threads). Codex has no way to take the
// tools away: the read-only sandbox keeps the fork from changing files, and the prompt from running commands.
import { PluginError } from "@gasho/plugin-sdk/daemon";
import type { Job } from "./job.ts";
import { collect } from "./proc.ts";

export function codexArgs(prompt: string, sessionId: string, model: string | undefined): string[] {
  return [
    "exec",
    "fork",
    sessionId,
    prompt,
    "--ephemeral",
    "--skip-git-repo-check",
    "-c",
    'sandbox_mode="read-only"',
    "-c",
    'approval_policy="never"',
    ...(model ? ["-c", `model=${JSON.stringify(model)}`] : []),
  ];
}

/** The line of Codex's stderr that says why it failed: the last that says it is an error, else the last. */
function whyOf(stderr: string): string | undefined {
  const lines = stderr
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l.length > 0);
  return (lines.findLast((l) => /error/i.test(l)) ?? lines.at(-1))?.slice(0, 200);
}

/** Forks the parent in the peek's folder and gives what the fork answered (its last message, on stdout). */
export async function forkCodex(job: Job): Promise<string> {
  const codex = process.env.GASHO_CODEX_BIN ?? "codex";
  let ended;
  try {
    // Its stdin is closed (collect): Codex waits for more of the prompt on an open one.
    ended = await collect(job.spawn(codex, codexArgs(job.prompt, job.sessionId, job.model), job.dir), job.signal);
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code === "ENOENT") throw new PluginError("Codex が見つかりません（gasho-daemon の GASHO_CODEX_BIN）。");
    throw e;
  }
  if (job.signal.aborted) throw job.signal.reason;
  if (ended.code !== 0) {
    const why = whyOf(ended.stderr);
    if (why && /not logged in|401|unauthorized/i.test(why)) throw new PluginError("このマシンの Codex にログインしてから、もう一度覗いてください（codex login）。");
    throw new PluginError(why ? `覗けませんでした（${why}）。` : "覗けませんでした。");
  }
  const text = ended.stdout.trim();
  if (!text) throw new PluginError("Codex が何も答えませんでした。");
  return text;
}
