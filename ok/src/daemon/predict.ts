// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The prompts the person is likely to send next, predicted from the end of a session's conversation. The conversation
// is read from Claude Code's transcript (~/.claude/projects/<folder>/<session id>.jsonl), and a Claude Code started
// with -p in this plugin's own folder (ctx.dataDir, where gasho-daemon does not take it for a session, plugin API 1.4)
// is asked for the prompts, with no tools and no hooks. With the setting learn on, what the person sent after earlier
// replies (history.ts) goes in as examples, those of the session's folder first.
import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { PluginError, type DaemonContext, type ExecError } from "@gasho/plugin-sdk/daemon";
import type { Prediction } from "../types.ts";
import { examplesFor, keepPending, recordSent, type Shown } from "./history.ts";

/** A message of the conversation, as the prediction reads it. */
export interface Turn {
  role: "user" | "assistant";
  text: string;
  /** The uuid of its last line in the transcript, which tells a reply from the next one. */
  uuid?: string;
}

/** The ranges of the settings count and maxChars (gasho-plugin.json). */
export const COUNT = { default: 3, min: 1, max: 9 };
export const CHARS = { default: 200, min: 1, max: 1000 };

/** How many prompts are asked for, and the length a longer one is cut to. */
export interface Limits {
  count: number;
  chars: number;
}

// The Gasho server checks the range, not the step: 2.5 can come.
const intOf = (v: unknown, r: typeof COUNT) =>
  typeof v === "number" && Number.isFinite(v) ? Math.min(r.max, Math.max(r.min, Math.round(v))) : r.default;

/** The limits of the settings count and maxChars, their defaults when they are not numbers. */
export const limitsOf = (settings: Record<string, unknown>): Limits => ({ count: intOf(settings.count, COUNT), chars: intOf(settings.maxChars, CHARS) });

/** How much of the end of the transcript is read: it can be hundreds of MB. */
export const TAIL_BYTES = 2 * 1024 * 1024;
/** The messages given to the model, the newest ones. */
export const MAX_TURNS = 8;
/** Each message is cut to this, except the last reply, which is what the person answers. */
export const TURN_CHARS = 1500;
export const LAST_REPLY_CHARS = 8000;
/** How long Claude Code may take; the method waits 100 s (gasho-plugin.json). */
export const RUN_MS = 90_000;
export const MODELS = ["haiku", "sonnet"] as const;
/** The examples given to the model, and how much of each reply and of what was sent after it goes in. */
export const EXAMPLES = 8;
export const EXAMPLE_CHARS = 300;
export const NOT_CHOSEN_CHARS = 120;
/** How much of a reply the history keeps (the end), to find it again in the transcript, and of what was sent after it. */
export const KEPT_REPLY_CHARS = 600;
export const KEPT_SENT_CHARS = 2000;

/** The setting learn: on unless it is false. */
export const learnOf = (settings: Record<string, unknown>) => settings.learn !== false;

/** Claude Code's folder for a session's folder: every character other than a letter or a digit becomes "-". */
export const projectFolder = (cwd: string) => cwd.replace(/[^a-zA-Z0-9]/g, "-");

const claudeDir = () => process.env.CLAUDE_CONFIG_DIR ?? path.join(os.homedir(), ".claude");

/**
 * The transcript of a session. Claude Code shortens the folder's name of a long path, so when it is not where the
 * folder's name says, every folder of projects/ is looked in.
 */
export async function findTranscript(sessionId: string, cwd: string, base = claudeDir()): Promise<string | undefined> {
  if (!/^[0-9a-zA-Z-]{1,100}$/.test(sessionId)) return undefined;
  const projects = path.join(base, "projects");
  const direct = path.join(projects, projectFolder(cwd), `${sessionId}.jsonl`);
  if (await exists(direct)) return direct;
  let folders: string[];
  try {
    folders = await fs.readdir(projects);
  } catch {
    return undefined;
  }
  for (const f of folders) {
    const p = path.join(projects, f, `${sessionId}.jsonl`);
    if (await exists(p)) return p;
  }
  return undefined;
}

async function exists(p: string): Promise<boolean> {
  try {
    return (await fs.stat(p)).isFile();
  } catch {
    return false;
  }
}

/** The last TAIL_BYTES of a file, without the first line when it was cut. */
export async function readTail(file: string, bytes = TAIL_BYTES): Promise<string> {
  const h = await fs.open(file, "r");
  try {
    const { size } = await h.stat();
    const start = Math.max(0, size - bytes);
    const buf = Buffer.alloc(size - start);
    await h.read(buf, 0, buf.length, start);
    const text = buf.toString("utf8");
    return start === 0 ? text : text.slice(text.indexOf("\n") + 1);
  } finally {
    await h.close();
  }
}

/** Text Claude Code puts in a user's message that the person did not write: commands, their output, notices. */
const NOT_TYPED = /^<(command-|local-command-|task-notification|bash-|user-memory-input)/;
const REMINDER = /<system-reminder>[\s\S]*?<\/system-reminder>/g;

function textOf(content: unknown): string {
  if (typeof content === "string") return content;
  if (!Array.isArray(content)) return "";
  return content
    .filter((b): b is { type: "text"; text: string } => !!b && typeof b === "object" && b.type === "text" && typeof b.text === "string")
    .map((b) => b.text)
    .join("\n");
}

/**
 * The person's messages and Claude's replies in a transcript (JSON lines), oldest first: tool calls, their results,
 * thinking, subagents' messages and what Claude Code added are left out. Claude's texts in a row are one reply.
 *
 * Resuming a session, Claude Code records "No response requested." as a reply of the model "<synthetic>": it answers
 * nobody, so it is left out too. An error of the API is of that model as well, and is what the person answers.
 */
export function turnsOf(jsonl: string): Turn[] {
  const turns: Turn[] = [];
  for (const line of jsonl.split("\n")) {
    if (!line.includes('"message"')) continue;
    let m: { type?: unknown; uuid?: unknown; isMeta?: unknown; isSidechain?: unknown; isApiErrorMessage?: unknown; message?: { model?: unknown; content?: unknown } };
    try {
      m = JSON.parse(line);
    } catch {
      continue;
    }
    if ((m.type !== "user" && m.type !== "assistant") || m.isMeta === true || m.isSidechain === true) continue;
    if (m.message?.model === "<synthetic>" && m.isApiErrorMessage !== true) continue;
    const text = textOf(m.message?.content).replace(REMINDER, "").trim();
    if (!text || (m.type === "user" && NOT_TYPED.test(text))) continue;
    const uuid = typeof m.uuid === "string" ? { uuid: m.uuid } : {};
    const last = turns.at(-1);
    if (last && last.role === m.type) Object.assign(last, uuid, { text: `${last.text}\n\n${text}` });
    else turns.push({ role: m.type, text, ...uuid });
  }
  return turns;
}

const cut = (s: string, n: number) => (s.length > n ? `${s.slice(0, n)}…` : s);
const cutHead = (s: string, n: number) => (s.length > n ? `…${s.slice(-n)}` : s);

/** The end of a reply, as the history keeps it. */
export const replyOf = (text: string) => cutHead(text, KEPT_REPLY_CHARS);

/**
 * What the person sent after the reply whose end is `reply` (replyOf): the message after the newest such reply before
 * the last one, which is the reply predicted for. Undefined when the transcript's end does not have it, and when the
 * last reply ends the same: the time of a reply can change while the person has not answered it, and an earlier reply
 * of the same text is not the one.
 */
export function sentAfter(turns: Turn[], reply: string): string | undefined {
  const last = turns.at(-1);
  if (last?.role === "assistant" && replyOf(last.text) === reply) return undefined;
  // Messages of one role in a row are one turn, so the turn after a reply is the person's.
  for (let i = turns.length - 2; i >= 0; i--) {
    const t = turns[i]!;
    if (t.role === "assistant" && replyOf(t.text) === reply) return cut(turns[i + 1]!.text, KEPT_SENT_CHARS);
  }
  return undefined;
}

/** The examples as the prompt shows them, before the conversation. */
function examplesBlock(examples: Shown[]): string[] {
  if (examples.length === 0) return [];
  const one = (e: Shown) => {
    const notChosen = e.prompts.filter((_, i) => i + 1 !== e.picked).map((p) => cut(p, NOT_CHOSEN_CHARS));
    return [
      `<example folder="${e.here ? "this" : "other"}">`,
      `<agent>\n${cutHead(e.reply, EXAMPLE_CHARS)}\n</agent>`,
      `<human>\n${cut(e.sent, EXAMPLE_CHARS)}\n</human>`,
      ...(notChosen.length > 0 ? [`<not_chosen>${JSON.stringify(notChosen)}</not_chosen>`] : []),
      "</example>",
    ].join("\n");
  };
  return ["<examples>", ...examples.map(one), "</examples>", ""];
}

/**
 * What Claude Code is asked, or undefined when the conversation does not end with a reply of Claude's. Without
 * examples, it is what OK asked before it kept a history.
 */
export function promptOf(turns: Turn[], { count, chars }: Limits, examples: Shown[] = []): string | undefined {
  const recent = turns.slice(-MAX_TURNS);
  if (recent.at(-1)?.role !== "assistant") return undefined;
  const log = recent
    .map((t, i) => {
      const lastReply = i === recent.length - 1;
      // The end of a long reply is where it asks or sums up.
      const text = lastReply ? cutHead(t.text, LAST_REPLY_CHARS) : cut(t.text, TURN_CHARS);
      return `<${t.role === "user" ? "human" : "agent"}>\n${text}\n</${t.role === "user" ? "human" : "agent"}>`;
    })
    .join("\n");
  return [
    "Below is the end of a conversation between a human and a coding agent. The agent has just replied.",
    `Predict the ${count} message${count === 1 ? "" : "s"} the human is most likely to type next, the likeliest first.`,
    `Write each as the human would type it: at most ${chars} characters, in the language the human uses, and something the agent can act on.`,
    'When the agent asked a question or offered choices, answer it ("はい、進めて", "2 で"). Do not repeat what was already done.',
    ...(examples.length > 0
      ? [
          'Before the conversation, <examples> has earlier replies to this human and what the human typed next, the newest first; folder="this" is the folder of this conversation.',
          "Write the way the human writes, and prefer what they often ask for. <not_chosen> has suggestions the human was shown and did not choose: do not suggest the like.",
        ]
      : []),
    `Answer with a JSON array of strings only, such as [${Array(count).fill('"..."').join(", ")}], with nothing else.`,
    "",
    ...examplesBlock(examples),
    "<conversation>",
    log,
    "</conversation>",
  ].join("\n");
}

/** The prompts in what Claude Code answered (`--output-format json`: its `result`, which should be a JSON array). */
export function promptsOf(stdout: string, { count, chars }: Limits): string[] {
  let result: unknown;
  try {
    result = (JSON.parse(stdout) as { result?: unknown }).result;
  } catch {
    return [];
  }
  if (typeof result !== "string") return [];
  // The array, even inside a ```json fence or after a sentence.
  const start = result.indexOf("[");
  const end = result.lastIndexOf("]");
  if (start < 0 || end <= start) return [];
  let list: unknown;
  try {
    list = JSON.parse(result.slice(start, end + 1));
  } catch {
    return [];
  }
  if (!Array.isArray(list)) return [];
  const prompts: string[] = [];
  for (const p of list) {
    if (typeof p !== "string") continue;
    const text = cut(p.replace(/\s+/g, " ").trim(), chars);
    if (text && !prompts.includes(text)) prompts.push(text);
    if (prompts.length === count) break;
  }
  return prompts;
}

/** Claude Code's arguments: no tools, hooks, MCP servers, skills or saved session, so it only answers. */
export function argsOf(prompt: string, model: string): string[] {
  return [
    "-p",
    prompt,
    "--model",
    model,
    "--output-format",
    "json",
    "--tools",
    "",
    "--strict-mcp-config",
    "--disable-slash-commands",
    "--no-session-persistence",
    "--settings",
    JSON.stringify({ disableAllHooks: true }),
  ];
}

const modelOf = (v: unknown): string => (MODELS.includes(v as (typeof MODELS)[number]) ? (v as string) : "haiku");

/**
 * Why a Claude Code that failed says it did: the `result` of its JSON on stdout, empty when there is none. A stdout that
 * is not JSON is given as it is.
 */
function reasonOf(stdout: string): string {
  let result: unknown;
  try {
    result = (JSON.parse(stdout) as { result?: unknown } | null)?.result;
  } catch {
    return stdout;
  }
  if (typeof result !== "string") return "";
  // An error of the API has its body in it, `API Error: 529 {"type":"error","error":{"message":"Overloaded",…}}`, in some
  // versions with words before or after it: `Failed to authenticate. API Error: 401 {…}`, `API Error: 401 {…} · Please run /login`.
  const body = /API Error: \d+ (\{.*\})/s.exec(result)?.[1];
  if (!body) return result;
  try {
    const message = (JSON.parse(body) as { error?: { message?: unknown } }).error?.message;
    return typeof message === "string" && message.trim() ? result.replace(body, () => message.trim()) : result;
  } catch {
    return result;
  }
}

/** Why Claude Code gave no answer, for the person. */
function failure(e: ExecError): PluginError {
  if (e.killed) return new PluginError("次の指示を、時間内に予測できませんでした。");
  if (e.code === "ENOENT" || e.code === 127) return new PluginError("Claude Code が見つかりません（gasho-daemon の GASHO_CLAUDE_BIN）。");
  // Not logged in or at a usage limit, Claude Code exits with 1 and has nothing on stderr.
  const why = (e.stderr || reasonOf(e.stdout || "")).trim().split("\n")[0]?.slice(0, 200);
  return new PluginError(why ? `次の指示を予測できませんでした（${why}）。` : "次の指示を予測できませんでした。");
}

/**
 * Records what the person sent after the session's previous suggestions, and gives the examples for this prediction.
 * The history only helps: when it cannot be read or written, the prediction goes on without it.
 */
async function examplesOf(ctx: DaemonContext, session: { sessionId: string; cwd: string }, at: number, turns: Turn[]): Promise<Shown[]> {
  try {
    const h = await recordSent(ctx.dataDir, session.sessionId, at, (reply) => sentAfter(turns, reply));
    return examplesFor(h.examples, session.cwd, EXAMPLES);
  } catch (e) {
    ctx.log("could not read the history", e);
    return [];
  }
}

/**
 * The answers already given, by session, its last reply and the settings, so that browsers share one run, one made
 * before the settings changed is not given after, and what is recorded with no new reply (how long the turn took, a
 * command) starts no other run.
 */
const known = new Map<string, Promise<Prediction>>();
const KNOWN_MAX = 100;

/**
 * The prompts the person of ctx.session is likely to send next, after its last reply. `at`: the time of the session's
 * last activity, which the history keeps as the reply's.
 */
export async function predict(ctx: DaemonContext, at: number, o: { base?: string; claude?: string } = {}): Promise<Prediction> {
  const session = ctx.session;
  if (!session) throw new PluginError("セッションが見つかりません。");
  // DaemonSession.agent (plugin API 1.16) is not in the SDK this repository builds with yet.
  const agent = (session as { agent?: unknown }).agent;
  if (agent !== undefined && agent !== "claude") throw new PluginError("Claude Code のセッションでだけ予測します。");
  const model = modelOf(ctx.settings.model);
  const limits = limitsOf(ctx.settings);
  const learn = learnOf(ctx.settings);
  const file = await findTranscript(session.sessionId, session.cwd, o.base);
  const turns = file ? turnsOf(await readTail(file)) : [];
  const last = turns.at(-1);
  // Not kept: the reply can be recorded a moment later.
  if (last?.role !== "assistant") return { prompts: [] };
  const reply = last.uuid ?? String(at);
  const key = `${session.sessionId}@${reply}:${model}:${limits.count}:${limits.chars}:${learn}`;
  const had = known.get(key);
  if (had) return had;
  const run = (async (): Promise<Prediction> => {
    const examples = learn ? await examplesOf(ctx, session, at, turns) : [];
    const prompt = promptOf(turns, limits, examples);
    if (!prompt) return { prompts: [], reply };
    await fs.mkdir(ctx.dataDir, { recursive: true });
    const claude = o.claude ?? process.env.GASHO_CLAUDE_BIN ?? "claude";
    let stdout: string;
    try {
      ({ stdout } = await ctx.exec(claude, argsOf(prompt, model), { cwd: ctx.dataDir, timeoutMs: RUN_MS, maxBuffer: 1024 * 1024 }));
    } catch (e) {
      throw failure(e as ExecError);
    }
    const prompts = promptsOf(stdout, limits);
    if (learn) {
      await keepPending(ctx.dataDir, session.sessionId, { cwd: session.cwd, at, reply: replyOf(last.text), prompts }).catch((e: unknown) =>
        ctx.log("could not keep the suggestions in the history", e),
      );
    }
    return { prompts, reply };
  })();
  known.set(key, run);
  // A failure is not kept: the next showing tries again.
  run.catch(() => known.delete(key));
  while (known.size > KNOWN_MAX) known.delete(known.keys().next().value as string);
  return run;
}

/** Forgets the answers (for the tests). */
export function forget(): void {
  known.clear();
}
