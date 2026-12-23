// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Safe CLI runners and output parsers for Claude Code and Codex.
// Every invocation disables file reading and command execution; Web search is enabled ONLY when
// explicitly requested for a declared research call (Spec 11.2).
import type { ExecError } from "@gasho/plugin-sdk/daemon";
import { MAX_SOURCES, type ModelConfig } from "../types.ts";
import { runCommand, type RunCommand } from "./proc.ts";

/** Codex features explicitly disabled so it cannot execute shell commands, read files, or run apps/plugins. */
export const CODEX_DISABLED_FEATURES = [
  "shell_tool",
  "unified_exec",
  "shell_snapshot",
  "apps",
  "plugins",
  "view_image",
  "computer_use",
  "browser_use",
  "image_generation",
  "hooks",
  "multi_agent",
] as const;

export interface CliRunOptions {
  config: ModelConfig;
  prompt: string;
  cwd: string;
  timeoutMs: number;
  allowWebSearch: boolean;
  claudeBin?: string;
  codexBin?: string;
  /** Stops the CLI once aborted. */
  signal?: AbortSignal;
  /** Runs the CLI: runCommand unless a test gives its own. */
  run?: RunCommand;
}

export type CliFailureKind = "command_violation" | "auth" | "quota" | "timeout" | "error";

export interface CliResult {
  ok: true;
  text: string;
}

export interface CliFailure {
  ok: false;
  kind: CliFailureKind;
  reason: string;
}

export type CliOutcome = CliResult | CliFailure;

/** Build safe CLI arguments for Claude Code (Spec 11.2), which reads the prompt from stdin: Linux takes no argument over 128 KB. */
export function claudeArgs(config: Pick<ModelConfig, "model" | "effort">, allowWebSearch: boolean): string[] {
  const args: string[] = [
    "-p",
    "--output-format",
    "json",
    "--strict-mcp-config",
    "--setting-sources",
    "",
    "--disable-slash-commands",
    "--no-session-persistence",
    "--settings",
    JSON.stringify({ disableAllHooks: true }),
  ];
  if (allowWebSearch) {
    args.push("--tools", "WebSearch,WebFetch", "--allowedTools", "WebSearch,WebFetch");
  } else {
    args.push("--tools", "");
  }
  if (config.model) args.push("--model", config.model);
  if (config.effort) args.push("--effort", config.effort);
  return args;
}

/** Build safe CLI arguments for Codex (Spec 11.2), which reads the prompt from stdin, as Claude Code does. */
export function codexArgs(config: Pick<ModelConfig, "model" | "effort">, allowWebSearch: boolean): string[] {
  const args: string[] = [
    "exec",
    "--ephemeral",
    "--ignore-user-config",
    "--ignore-rules",
    "--skip-git-repo-check",
    "-s",
    "read-only",
    "-c",
    'approval_policy="never"',
    "--json",
    "--color",
    "never",
  ];
  for (const feat of CODEX_DISABLED_FEATURES) {
    args.push("--disable", feat);
  }
  args.push("-c", `web_search=${JSON.stringify(allowWebSearch ? "live" : "disabled")}`);
  if (config.model) args.push("-m", config.model);
  if (config.effort) args.push("-c", `model_reasoning_effort=${JSON.stringify(config.effort)}`);
  args.push("--", "-");
  return args;
}

const AUTH_PATTERNS = [
  /\bnot logged in\b/i,
  /\blogin required\b/i,
  /\bplease log ?in\b/i,
  /\bauthentication\b/i,
  /\bunauthenticated\b/i,
  /\bunauthorized\b/i,
  /\binvalid api key\b/i,
  /\btoken expired\b/i,
  /\bsession expired\b/i,
  /\b401\b/,
  /ログイン/,
  /認証/,
];

const QUOTA_PATTERNS = [
  // Claude Code says "(not your usage limit)" when the server itself is busy.
  /(?<!\bnot your )\busage limit\b/i,
  /\brate limit\b/i,
  // "You've hit your limit", "… your session limit", "… your weekly limit", "… your Opus limit".
  /\bhit your (?:\w+ )?limit\b/i,
  /\bout of (?:extra )?usage\b/i,
  /\bquota\b/i,
  /\btoo many requests\b/i,
  /\blimit reached\b/i,
  /\b429\b/,
  /使用量.*上限/,
  /利用上限/,
];

export function classifyErrorMessage(message: string): "auth" | "quota" | "error" {
  if (AUTH_PATTERNS.some((re) => re.test(message))) return "auth";
  if (QUOTA_PATTERNS.some((re) => re.test(message))) return "quota";
  return "error";
}

export function shortReason(message: string, fallback: string): string {
  const line = message
    .split("\n")
    .map((l) => l.trim())
    .find((l) => l.length > 0 && !l.startsWith("WARNING:"));
  return line ? line.slice(0, 160) : fallback;
}

/** The failure a CLI told in `text`, its own words only: never the arguments it ran with, which hold the prompt. */
function failureOf(text: string, fallback: string): CliFailure {
  const kind = classifyErrorMessage(text);
  return { ok: false, kind, reason: kind === "auth" ? "ログイン切れ" : kind === "quota" ? "使用量の上限" : shortReason(text, fallback) };
}

/** What the JSON of Claude Code's `--output-format json` says; undefined when stdout holds none. */
function readClaudeResult(stdout: string): { isError: boolean; text: string } | undefined {
  const trimmed = stdout.trim();
  let parsed: unknown;
  try {
    parsed = JSON.parse(trimmed);
  } catch {
    // Handle trailing JSON line if any warnings were prefixed.
    const lines = trimmed.split("\n").reverse();
    for (const line of lines) {
      try {
        parsed = JSON.parse(line);
        break;
      } catch {
        // continue
      }
    }
  }
  if (!parsed || typeof parsed !== "object") return undefined;
  const obj = parsed as { result?: unknown; is_error?: unknown; error?: unknown };
  const text = typeof obj.result === "string" ? obj.result : typeof obj.error === "string" ? obj.error : "";
  return { isError: obj.is_error === true, text };
}

/** Parse Claude Code `--output-format json` stdout. */
export function parseClaudeOutput(stdout: string): CliOutcome {
  if (!stdout.trim()) return { ok: false, kind: "error", reason: "応答が空でした" };
  const result = readClaudeResult(stdout);
  if (!result) return { ok: false, kind: "error", reason: "応答の形式が不正です" };
  if (result.isError) return failureOf(result.text, "実行に失敗しました");
  if (!result.text.trim()) return { ok: false, kind: "error", reason: "応答が空でした" };
  return { ok: true, text: result.text };
}

/** Item types allowed in Codex `--json` output. Anything else (command_execution, file_change, mcp_tool_call, …) is a violation. */
function isDisallowedCodexItem(itemType: string, allowWebSearch: boolean): boolean {
  const t = itemType.toLowerCase();
  // "error" is a warning Codex goes on after; what stops it comes as an `error` or `turn.failed` event.
  if (t === "agent_message" || t === "reasoning" || t === "plan" || t === "todo_list" || t === "error") return false;
  if (allowWebSearch && (t === "web_search" || t === "web_search_call")) return false;
  return true;
}

function isDisallowedCodexEventType(eventType: string): boolean {
  const t = eventType.toLowerCase();
  return (
    t.includes("command_execution") ||
    t.includes("exec_command") ||
    t.includes("shell_call") ||
    t.includes("file_change") ||
    t.includes("patch_apply")
  );
}

function extractCodexMessageText(item: Record<string, unknown>): string {
  if (typeof item.text === "string") return item.text;
  if (Array.isArray(item.content)) {
    return item.content
      .filter((b): b is { text: string } => !!b && typeof b === "object" && typeof (b as { text?: unknown }).text === "string")
      .map((b) => b.text)
      .join("\n");
  }
  return "";
}

interface CodexEvents {
  sawJson: boolean;
  /** A command, file or tool execution appeared (Spec 11.2). */
  violated: boolean;
  lastMessage: string;
  errorText: string;
  completed: boolean;
}

function readCodexEvents(stdout: string, allowWebSearch: boolean): CodexEvents {
  const lines = stdout
    .split("\n")
    .map((l) => l.trim())
    .filter(Boolean);
  const events: CodexEvents = { sawJson: false, violated: false, lastMessage: "", errorText: "", completed: false };

  for (const line of lines) {
    let ev: unknown;
    try {
      ev = JSON.parse(line);
    } catch {
      continue;
    }
    if (!ev || typeof ev !== "object") continue;
    events.sawJson = true;
    const rec = ev as Record<string, unknown>;
    const evType = typeof rec.type === "string" ? rec.type : "";
    if (isDisallowedCodexEventType(evType)) return { ...events, violated: true };
    if (rec.item && typeof rec.item === "object") {
      const item = rec.item as Record<string, unknown>;
      const itemType = typeof item.type === "string" ? item.type : "";
      if (itemType && isDisallowedCodexItem(itemType, allowWebSearch)) return { ...events, violated: true };
      if (itemType === "agent_message") {
        const text = extractCodexMessageText(item);
        if (text.trim()) events.lastMessage = text;
      }
    }
    if (evType === "error" && typeof rec.message === "string") {
      events.errorText = rec.message;
    } else if (evType === "turn.failed" && rec.error && typeof rec.error === "object") {
      const msg = (rec.error as Record<string, unknown>).message;
      if (typeof msg === "string") events.errorText = msg;
    } else if (evType === "turn.completed") {
      events.completed = true;
    }
  }
  return events;
}

/**
 * Parse Codex `exec --json` JSONL stdout.
 * If ANY command/file/tool execution event appears, returns `kind: "command_violation"` so the
 * caller discards the utterance and departs the participant immediately (Spec 11.2).
 */
export function parseCodexOutput(stdout: string, allowWebSearch: boolean): CliOutcome {
  const { sawJson, violated, lastMessage, errorText, completed } = readCodexEvents(stdout, allowWebSearch);
  if (violated) {
    return { ok: false, kind: "command_violation", reason: "許可されていないコマンドを実行しようとしたため退席にしました" };
  }
  // Codex tells each reconnection as an `error` too, and goes on: a completed turn with a message did not fail.
  if (errorText && !(completed && lastMessage)) return failureOf(errorText, "実行に失敗しました");
  if (lastMessage.trim()) return { ok: true, text: lastMessage };
  if (!sawJson && stdout.trim()) {
    return { ok: true, text: stdout.trim() };
  }
  return { ok: false, kind: "error", reason: "応答が空でした" };
}

/** Why a run that ended with an error did so, in the CLI's own words: its JSON when it printed one, else what it printed. */
function errorTextOf(agent: ModelConfig["agent"], stdout: string, stderr: string): string {
  if (agent === "claude") {
    const result = readClaudeResult(stdout);
    if (result) return (result.isError && result.text) || stderr;
  } else {
    const events = readCodexEvents(stdout, true);
    if (events.sawJson) return events.errorText || stderr;
  }
  return `${stderr}\n${stdout}`;
}

/** Run Claude Code or Codex once and parse its output safely. */
export async function runModelCli(opts: CliRunOptions): Promise<CliOutcome> {
  const bin =
    opts.config.agent === "claude"
      ? (opts.claudeBin ?? process.env.GASHO_CLAUDE_BIN ?? "claude")
      : (opts.codexBin ?? process.env.GASHO_CODEX_BIN ?? "codex");
  const args =
    opts.config.agent === "claude"
      ? claudeArgs(opts.config, opts.allowWebSearch)
      : codexArgs(opts.config, opts.allowWebSearch);
  try {
    const { stdout } = await (opts.run ?? runCommand)(bin, args, {
      input: opts.prompt,
      cwd: opts.cwd,
      timeoutMs: opts.timeoutMs,
      maxBuffer: 4 * 1024 * 1024,
      signal: opts.signal,
    });
    return opts.config.agent === "claude" ? parseClaudeOutput(stdout) : parseCodexOutput(stdout, opts.allowWebSearch);
  } catch (e) {
    if (opts.signal?.aborted) return { ok: false, kind: "error", reason: "中断されました" };
    const err = e as ExecError;
    // Codex may have emitted a command_execution event before failing or being killed: check stdout first.
    if (opts.config.agent === "codex" && err.stdout) {
      const inspected = parseCodexOutput(err.stdout, opts.allowWebSearch);
      if (!inspected.ok && inspected.kind === "command_violation") return inspected;
    }
    if (err.killed) {
      return { ok: false, kind: "timeout", reason: `時間切れ（${Math.round(opts.timeoutMs / 1000)}秒）` };
    }
    if (err.code === "ENOENT" || err.code === 127) {
      const name = opts.config.agent === "claude" ? "Claude Code" : "Codex";
      return { ok: false, kind: "error", reason: `${name} が見つかりません` };
    }
    // Not err.message, which tells of the command: the reason is what the CLI said.
    const code = err.code === undefined ? "" : typeof err.code === "number" ? `（終了コード ${err.code}）` : `（${err.code}）`;
    return failureOf(errorTextOf(opts.config.agent, err.stdout ?? "", err.stderr ?? ""), `発言の生成に失敗しました${code}`);
  }
}

/** Extract the outermost JSON object from text (handles optional Markdown code fences). */
export function extractJsonObject(text: string): Record<string, unknown> | undefined {
  const trimmed = text.trim();
  const fenced = /```(?:json)?\s*([\s\S]*?)```/i.exec(trimmed);
  const candidate = fenced?.[1]?.trim() ?? trimmed;
  const start = candidate.indexOf("{");
  const end = candidate.lastIndexOf("}");
  if (start < 0 || end <= start) return undefined;
  try {
    const parsed: unknown = JSON.parse(candidate.slice(start, end + 1));
    return parsed && typeof parsed === "object" && !Array.isArray(parsed) ? (parsed as Record<string, unknown>) : undefined;
  } catch {
    return undefined;
  }
}

function cleanHttpUrls(raw: unknown): string[] {
  if (!Array.isArray(raw)) return [];
  const urls: string[] = [];
  for (const item of raw) {
    if (typeof item !== "string") continue;
    const trimmed = item.trim();
    try {
      const u = new URL(trimmed);
      if ((u.protocol === "http:" || u.protocol === "https:") && !urls.includes(u.href)) {
        urls.push(u.href);
        if (urls.length >= MAX_SOURCES) break;
      }
    } catch {
      // ignore invalid URL
    }
  }
  return urls;
}

export interface ParsedTurn {
  speech: string | null;
  monologue: string | null;
  research: string | null;
  sources?: string[];
}

/** Validate and normalize an AI turn JSON object per Spec 5.2. */
export function parseTurnJson(text: string): ParsedTurn | undefined {
  const obj = extractJsonObject(text);
  if (!obj) return undefined;

  const parseNullableString = (v: unknown): string | null | "invalid" => {
    if (v === null || v === undefined) return null;
    if (typeof v !== "string") return "invalid";
    const t = v.trim();
    return t.length > 0 ? t : null;
  };

  const speech = parseNullableString(obj.speech);
  const monologue = parseNullableString(obj.monologue);
  const research = parseNullableString(obj.research);
  if (speech === "invalid" || monologue === "invalid" || research === "invalid") return undefined;
  // Spec 5.2: at least one of speech or monologue must be present.
  if (speech === null && monologue === null) return undefined;

  const sources = cleanHttpUrls(obj.sources);
  return {
    speech,
    monologue,
    research,
    ...(sources.length > 0 ? { sources } : {}),
  };
}

export interface ParsedRouterDecision {
  next: string;
  prompt: string | null;
}

export function parseRouterJson(text: string): ParsedRouterDecision | undefined {
  const obj = extractJsonObject(text);
  if (!obj || typeof obj.next !== "string" || !obj.next.trim()) return undefined;
  const prompt = typeof obj.prompt === "string" && obj.prompt.trim() ? obj.prompt.trim() : null;
  return { next: obj.next.trim(), prompt };
}

export interface ParsedOpeningRewrite {
  rewrite: boolean;
  prompts: string[];
}

export function parseOpeningRewriteJson(text: string, expectedCount: number): ParsedOpeningRewrite | undefined {
  const obj = extractJsonObject(text);
  if (!obj || typeof obj.rewrite !== "boolean") return undefined;
  if (!obj.rewrite) return { rewrite: false, prompts: [] };
  if (!Array.isArray(obj.prompts)) return undefined;
  const prompts = obj.prompts
    .filter((p): p is string => typeof p === "string")
    .map((p) => p.trim())
    .filter((p) => p.length > 0);
  if (prompts.length < expectedCount) return undefined;
  return { rewrite: true, prompts: prompts.slice(0, expectedCount) };
}

export interface ParsedResearch {
  found: boolean;
  summary: string;
  sources: string[];
}

export function parseResearchJson(text: string): ParsedResearch {
  const obj = extractJsonObject(text);
  if (obj) {
    const found = typeof obj.found === "boolean" ? obj.found : Boolean(obj.summary);
    const summary = typeof obj.summary === "string" && obj.summary.trim() ? obj.summary.trim() : text.trim().slice(0, 600);
    const sources = cleanHttpUrls(obj.sources);
    return { found, summary, sources };
  }
  // Fallback: extract any http(s) URLs from raw text.
  const urlMatches = text.match(/https?:\/\/[^\s)>"'\]）」】]+/g) ?? [];
  return {
    found: text.trim().length > 0,
    summary: text.trim().slice(0, 600),
    sources: cleanHttpUrls(urlMatches),
  };
}
