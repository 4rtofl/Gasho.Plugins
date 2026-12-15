// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Safe CLI runners and output parsers for Claude Code and Codex.
// Every invocation disables file reading and command execution; Web search is enabled ONLY when
// explicitly requested for a declared research call (Spec 11.2).
import type { DaemonContext, ExecError } from "@gasho/plugin-sdk/daemon";
import { MAX_SOURCES, type ModelConfig } from "../types.ts";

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

/** Build safe CLI arguments for Claude Code (Spec 11.2). */
export function claudeArgs(prompt: string, config: Pick<ModelConfig, "model" | "effort">, allowWebSearch: boolean): string[] {
  const args: string[] = [
    "-p",
    prompt,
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

/** Build safe CLI arguments for Codex (Spec 11.2). */
export function codexArgs(prompt: string, config: Pick<ModelConfig, "model" | "effort">, allowWebSearch: boolean): string[] {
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
  args.push("--", prompt);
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
  /\busage limit\b/i,
  /\brate limit\b/i,
  /\bhit your limit\b/i,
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

function shortReason(message: string, fallback: string): string {
  const line = message
    .split("\n")
    .map((l) => l.trim())
    .find((l) => l.length > 0 && !l.startsWith("WARNING:"));
  return line ? line.slice(0, 160) : fallback;
}

/** Parse Claude Code `--output-format json` stdout. */
export function parseClaudeOutput(stdout: string): CliOutcome {
  const trimmed = stdout.trim();
  if (!trimmed) return { ok: false, kind: "error", reason: "応答が空でした" };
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
  if (!parsed || typeof parsed !== "object") {
    return { ok: false, kind: "error", reason: "応答の形式が不正です" };
  }
  const obj = parsed as { result?: unknown; is_error?: unknown; error?: unknown };
  const text = typeof obj.result === "string" ? obj.result : typeof obj.error === "string" ? obj.error : "";
  if (obj.is_error === true) {
    const kind = classifyErrorMessage(text);
    const label = kind === "auth" ? "ログイン切れ" : kind === "quota" ? "使用量の上限" : shortReason(text, "実行に失敗しました");
    return { ok: false, kind, reason: label };
  }
  if (!text.trim()) {
    return { ok: false, kind: "error", reason: "応答が空でした" };
  }
  return { ok: true, text };
}

/** Item types allowed in Codex `--json` output. Anything else (command_execution, file_change, mcp_tool_call, …) is a violation. */
function isDisallowedCodexItem(itemType: string, allowWebSearch: boolean): boolean {
  const t = itemType.toLowerCase();
  if (t === "agent_message" || t === "reasoning" || t === "plan" || t === "todo_list") return false;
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

/**
 * Parse Codex `exec --json` JSONL stdout.
 * If ANY command/file/tool execution event appears, returns `kind: "command_violation"` so the
 * caller discards the utterance and departs the participant immediately (Spec 11.2).
 */
export function parseCodexOutput(stdout: string, allowWebSearch: boolean): CliOutcome {
  const lines = stdout
    .split("\n")
    .map((l) => l.trim())
    .filter(Boolean);
  let lastMessage = "";
  let errorText = "";
  let sawJson = false;

  for (const line of lines) {
    let ev: unknown;
    try {
      ev = JSON.parse(line);
    } catch {
      continue;
    }
    if (!ev || typeof ev !== "object") continue;
    sawJson = true;
    const rec = ev as Record<string, unknown>;
    const evType = typeof rec.type === "string" ? rec.type : "";
    if (isDisallowedCodexEventType(evType)) {
      return { ok: false, kind: "command_violation", reason: "許可されていないコマンドを実行しようとしたため退席にしました" };
    }
    if (rec.item && typeof rec.item === "object") {
      const item = rec.item as Record<string, unknown>;
      const itemType = typeof item.type === "string" ? item.type : "";
      if (itemType && isDisallowedCodexItem(itemType, allowWebSearch)) {
        return { ok: false, kind: "command_violation", reason: "許可されていないコマンドを実行しようとしたため退席にしました" };
      }
      if (itemType === "agent_message") {
        const text = extractCodexMessageText(item);
        if (text.trim()) lastMessage = text;
      }
    }
    if (evType === "error" && typeof rec.message === "string") {
      errorText = rec.message;
    } else if (evType === "turn.failed" && rec.error && typeof rec.error === "object") {
      const msg = (rec.error as Record<string, unknown>).message;
      if (typeof msg === "string") errorText = msg;
    }
  }

  if (errorText) {
    const kind = classifyErrorMessage(errorText);
    const label = kind === "auth" ? "ログイン切れ" : kind === "quota" ? "使用量の上限" : shortReason(errorText, "実行に失敗しました");
    return { ok: false, kind, reason: label };
  }
  if (lastMessage.trim()) return { ok: true, text: lastMessage };
  if (!sawJson && stdout.trim()) {
    return { ok: true, text: stdout.trim() };
  }
  return { ok: false, kind: "error", reason: "応答が空でした" };
}

/** Run Claude Code or Codex once via `ctx.exec` and parse its output safely. */
export async function runModelCli(ctx: Pick<DaemonContext, "exec">, opts: CliRunOptions): Promise<CliOutcome> {
  const bin =
    opts.config.agent === "claude"
      ? (opts.claudeBin ?? process.env.GASHO_CLAUDE_BIN ?? "claude")
      : (opts.codexBin ?? process.env.GASHO_CODEX_BIN ?? "codex");
  const args =
    opts.config.agent === "claude"
      ? claudeArgs(opts.prompt, opts.config, opts.allowWebSearch)
      : codexArgs(opts.prompt, opts.config, opts.allowWebSearch);
  try {
    const { stdout } = await ctx.exec(bin, args, {
      cwd: opts.cwd,
      timeoutMs: opts.timeoutMs,
      maxBuffer: 4 * 1024 * 1024,
    });
    return opts.config.agent === "claude" ? parseClaudeOutput(stdout) : parseCodexOutput(stdout, opts.allowWebSearch);
  } catch (e) {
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
    const combined = `${err.stderr ?? ""}\n${err.stdout ?? ""}\n${err.message ?? ""}`;
    const kind = classifyErrorMessage(combined);
    if (kind === "auth") return { ok: false, kind: "auth", reason: "ログイン切れ" };
    if (kind === "quota") return { ok: false, kind: "quota", reason: "使用量の上限" };
    return { ok: false, kind: "error", reason: shortReason(combined, "発言の生成に失敗しました") };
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
