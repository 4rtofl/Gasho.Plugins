// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Claude Code's fork (README.md「エージェントごとの方法」): `claude -p --resume <id> --fork-session` looks for the
// transcript among those of the folder it runs in, so a link to the parent's transcript is put in the peek folder's
// share of ~/.claude/projects/. --no-session-persistence keeps the fork's own transcript from being written, and
// `--tools ""` takes its tools away: it carries on the parent's conversation, and could otherwise go on with its work.
// It runs in the plugin's own folder, where gasho-daemon does not take it for a session (plugin API 1.4).
import fs from "node:fs/promises";
import path from "node:path";
import { PluginError } from "@gasho/plugin-sdk/daemon";
import type { Job } from "./job.ts";
import { collect, firstLine } from "./proc.ts";

/** Claude Code's folder in projects/ for a folder: every character other than a letter or a digit becomes "-". */
export const projectFolder = (dir: string) => dir.replace(/[^a-zA-Z0-9]/g, "-");

async function isFile(p: string): Promise<boolean> {
  try {
    return (await fs.stat(p)).isFile();
  } catch {
    return false;
  }
}

/**
 * The transcript of a session. Claude Code shortens the folder's name of a long path, so when it is not where the
 * folder's name says, every folder of projects/ is looked in.
 */
export async function findTranscript(sessionId: string, cwd: string, claudeDir: string): Promise<string | undefined> {
  const projects = path.join(claudeDir, "projects");
  const direct = path.join(projects, projectFolder(cwd), `${sessionId}.jsonl`);
  if (await isFile(direct)) return direct;
  let folders: string[];
  try {
    folders = await fs.readdir(projects);
  } catch {
    return undefined;
  }
  for (const f of folders) {
    const p = path.join(projects, f, `${sessionId}.jsonl`);
    if (await isFile(p)) return p;
  }
  return undefined;
}

/** How much of the end of the transcript is read for its model: it can be hundreds of MB. */
const TAIL_BYTES = 256 * 1024;

/** The model of the transcript's last reply (`message.model`), undefined when its end has none. */
export async function lastModel(file: string): Promise<string | undefined> {
  const h = await fs.open(file, "r");
  let text: string;
  try {
    const { size } = await h.stat();
    const start = Math.max(0, size - TAIL_BYTES);
    const buf = Buffer.alloc(size - start);
    await h.read(buf, 0, buf.length, start);
    text = buf.toString("utf8");
  } finally {
    await h.close();
  }
  const lines = text.split("\n");
  for (let i = lines.length - 1; i >= 0; i--) {
    const line = lines[i]!;
    if (!line.includes('"assistant"') || !line.includes('"model"')) continue;
    let m: { type?: unknown; message?: { model?: unknown } };
    try {
      m = JSON.parse(line);
    } catch {
      continue;
    }
    // "<synthetic>": a message Claude Code wrote itself (an error, an interruption), not a model's.
    const model = m.type === "assistant" ? m.message?.model : undefined;
    if (typeof model === "string" && /^[\w.:[\]/-]{1,100}$/.test(model)) return model;
  }
  return undefined;
}

/**
 * Claude Code's arguments: the fork of the parent, without tools, hooks, MCP servers, skills or a saved session, so
 * that it only answers. A low effort thinks less, so that the answer comes sooner.
 */
export function claudeArgs(prompt: string, sessionId: string, model: string | undefined): string[] {
  return [
    "-p",
    prompt,
    "--resume",
    sessionId,
    "--fork-session",
    "--no-session-persistence",
    "--tools",
    "",
    ...(model ? ["--model", model] : []),
    "--effort",
    "low",
    "--output-format",
    "json",
    "--strict-mcp-config",
    "--disable-slash-commands",
    "--settings",
    JSON.stringify({ disableAllHooks: true }),
  ];
}

/** What Claude Code answered (`--output-format json`: its `result`), undefined when stdout is not that. */
function resultOf(stdout: string): { text: string; isError: boolean } | undefined {
  let out: { result?: unknown; is_error?: unknown } | null;
  try {
    out = JSON.parse(stdout) as typeof out;
  } catch {
    return undefined;
  }
  if (typeof out !== "object" || out === null) return undefined;
  return { text: typeof out.result === "string" ? out.result.trim() : "", isError: out.is_error === true };
}

function notAnswered(why: string | undefined): PluginError {
  // "Not logged in · Please run /login": pressing again does not help.
  if (why && /\/login\b/.test(why)) return new PluginError("このマシンの Claude Code にログインしてから、もう一度覗いてください（claude を開いて /login）。");
  return new PluginError(why ? `覗けませんでした（${why}）。` : "覗けませんでした。");
}

/** Forks the parent in the peek's folder and gives what the fork answered. */
export async function forkClaude(job: Job): Promise<string> {
  const transcript = await findTranscript(job.sessionId, job.cwd, job.claudeDir);
  if (!transcript) throw new PluginError("このセッションの会話の記録が見つかりません。");
  const model = job.model ?? (await lastModel(transcript));
  const project = path.join(job.claudeDir, "projects", projectFolder(job.dir));
  await job.mark({ claudeProject: project });
  await fs.mkdir(project, { recursive: true });
  await fs.symlink(transcript, path.join(project, `${job.sessionId}.jsonl`));

  const claude = process.env.GASHO_CLAUDE_BIN ?? "claude";
  let ended;
  try {
    ended = await collect(job.spawn(claude, claudeArgs(job.prompt, job.sessionId, model), job.dir), job.signal);
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code === "ENOENT") throw new PluginError("Claude Code が見つかりません（gasho-daemon の GASHO_CLAUDE_BIN）。");
    throw e;
  }
  if (job.signal.aborted) throw job.signal.reason;
  // A Claude Code that fails (not logged in, a usage limit) exits with 1 and says why in its JSON on stdout.
  const out = resultOf(ended.stdout);
  if (!out) throw notAnswered(firstLine(ended.stderr) ?? firstLine(ended.stdout));
  if (out.isError || ended.code !== 0) throw notAnswered(firstLine(out.text) ?? firstLine(ended.stderr));
  if (!out.text) throw new PluginError("Claude Code が何も答えませんでした。");
  return out.text;
}
