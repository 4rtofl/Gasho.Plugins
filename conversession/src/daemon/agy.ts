// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Antigravity (agy) minutes-only runner and model discovery.
//
// Calls the unmodified official `agy` binary via ACP (`agy acp --agent conversession-minutes`),
// never reads OAuth tokens or credentials, and disables file reading, command execution, web search,
// and MCP through three layers:
//   1. Custom agent `.agents/agents/conversession-minutes.md` (`tools: []`, `inheritMcp: false`).
//   2. Workspace PreToolUse hook `.agents/hooks.json` (`matcher: "*"`, unconditionally returns deny).
//   3. ACP `initialize` (`fs`/`terminal` disabled), `session/new` (`mcpServers: []`), and immediate
//      rejection + abort on any `session/request_permission` or `tool_call` update.
import { spawn, type ChildProcess } from "node:child_process";
import fs from "node:fs/promises";
import path from "node:path";
import type { CodexModelInfo, MinutesModelConfig } from "../types.ts";
import { classifyErrorMessage, type CliOutcome } from "./cli.ts";
import { killProcessTree } from "./proc.ts";

export const AGY_MINUTES_AGENT = "conversession-minutes";
export const AGY_MINUTES_HOOK = "conversession-minutes";
export const AGY_DENY_REASON = "Conversession の議事録作成では道具を使えません。";

const AGY_LEVEL_ORDER = ["low", "medium", "high", "xhigh"] as const;
const AGY_MODELS_TIMEOUT_MS = 8_000;
const AGY_MODELS_CACHE_TTL_MS = 5 * 60_000;
const AGY_OPEN_TIMEOUT_MS = 30_000;
const AGY_REQUEST_TIMEOUT_MS = 15_000;

const isRecord = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
const strAt = (v: unknown, key: string): string | undefined => {
  if (!isRecord(v)) return undefined;
  const val = v[key];
  return typeof val === "string" ? val : undefined;
};

/** Quote one argument for POSIX `sh -c` (how agy executes hook commands on Unix). */
function shellQuote(arg: string): string {
  return `'${arg.replace(/'/g, "'\\''")}'`;
}

/** Custom agent definition placed in `<dir>/.agents/agents/conversession-minutes.md`. */
export function agyMinutesAgentDefinition(): string {
  return [
    "---",
    `name: ${AGY_MINUTES_AGENT}`,
    "description: Conversession の議事録を作成する専用エージェント。ファイル読み取り・コマンド実行・MCP・Web 検索などの道具は一切使えません。",
    "mainAgent: true",
    "subagent: false",
    "inheritMcp: false",
    "tools: []",
    "---",
    "あなたは Conversession の議事録担当です。渡された会議ログだけを根拠に日本語の議事録を Markdown で作成してください。",
    "",
    "ファイル読み取り・書き込み・コマンド実行・Web 検索・MCP を含む一切の道具は使えません。道具を呼び出さずに応答してください。",
    "",
  ].join("\n");
}

/** Tiny zero-dependency Node script run by the PreToolUse hook to unconditionally deny every tool call. */
export function agyDenyHookScript(): string {
  const payload = JSON.stringify({ decision: "deny", reason: AGY_DENY_REASON });
  return [
    '"use strict";',
    "let answered = false;",
    "const reply = () => {",
    "  if (answered) return;",
    "  answered = true;",
    `  process.stdout.write(${JSON.stringify(`${payload}\n`)});`,
    "};",
    "process.stdin.resume();",
    'process.stdin.once("end", reply);',
    'process.stdin.once("error", reply);',
    "",
  ].join("\n");
}

/** Workspace `.agents/hooks.json` content denying all tools via PreToolUse. */
export function agyMinutesHooks(nodeBin: string, scriptPath: string): Record<string, unknown> {
  return {
    [AGY_MINUTES_HOOK]: {
      PreToolUse: [
        {
          matcher: "*",
          hooks: [
            {
              type: "command",
              command: `${shellQuote(nodeBin)} ${shellQuote(scriptPath)}`,
              timeout: 10,
            },
          ],
        },
      ],
    },
  };
}

let writeSeq = 0;

/** Write `text` atomically with mode 0o600 so only the owner can read or edit it. */
async function writePrivate(file: string, text: string): Promise<void> {
  const tmp = `${file}.${process.pid}.${++writeSeq}.tmp`;
  await fs.writeFile(tmp, text, { encoding: "utf8", mode: 0o600 });
  await fs.chmod(tmp, 0o600);
  await fs.rename(tmp, file);
}

/**
 * Prepare the isolated directory for Antigravity minutes generation:
 * writes `.agents/agents/conversession-minutes.md`, `.agents/deny-tool.cjs`, and `.agents/hooks.json`.
 */
export async function prepareAgyMinutesDir(dir: string, nodeBin = process.execPath): Promise<void> {
  const agentsDir = path.join(dir, ".agents", "agents");
  await fs.mkdir(agentsDir, { recursive: true });
  const scriptPath = path.join(dir, ".agents", "deny-tool.cjs");
  await writePrivate(path.join(agentsDir, `${AGY_MINUTES_AGENT}.md`), agyMinutesAgentDefinition());
  await writePrivate(scriptPath, agyDenyHookScript());
  const hooks = `${JSON.stringify(agyMinutesHooks(nodeBin, scriptPath), null, 2)}\n`;
  await writePrivate(path.join(dir, ".agents", "hooks.json"), hooks);
}

// ---- `agy models` parser (non-prompt model listing) ----

const ANSI_RE = /\x1b\[[0-9;?]*[A-Za-z]/g;
const EFFORT_ID_RE = /^(.*)-(low|medium|high|xhigh)$/i;
const EFFORT_NAME_RE = /\s*\((low|medium|high|xhigh)\)\s*$/i;

/**
 * Parse stdout from `agy models` into `CodexModelInfo[]` matching the base model IDs and
 * thinking levels that `agy acp`'s `configOptions` exposes (e.g., `gemini-4-neon` + `["low","medium","high","xhigh"]`).
 */
export function parseAgyModelsOutput(stdout: string): CodexModelInfo[] {
  const cleaned = stdout.replace(ANSI_RE, "");
  const order: string[] = [];
  const byId = new Map<string, { id: string; name: string; efforts: string[]; defaultEffort?: string }>();

  for (const rawLine of cleaned.split("\n")) {
    // `agy models` prints a spinner on stdout separated by `\r`; keep the final segment of each line.
    const line = (rawLine.split("\r").pop() ?? "").trim();
    if (!line) continue;
    const match = /^([a-z0-9][a-z0-9._-]*)\s{2,}(.+)$/i.exec(line);
    if (!match?.[1] || !match[2]) continue;
    const rawId = match[1].trim();
    const rawName = match[2].trim();

    const effortMatch = EFFORT_ID_RE.exec(rawId);
    if (effortMatch?.[1] && effortMatch[2]) {
      const baseId = effortMatch[1];
      const level = effortMatch[2].toLowerCase();
      const baseName = rawName.replace(EFFORT_NAME_RE, "").trim() || baseId;
      let entry = byId.get(baseId);
      if (!entry) {
        entry = { id: baseId, name: baseName, efforts: [], defaultEffort: level };
        byId.set(baseId, entry);
        order.push(baseId);
      }
      if (!entry.efforts.includes(level)) {
        entry.efforts.push(level);
      }
    } else if (!byId.has(rawId)) {
      byId.set(rawId, { id: rawId, name: rawName, efforts: [] });
      order.push(rawId);
    }
  }

  return order.map((id) => {
    const m = byId.get(id)!;
    const efforts = [...m.efforts].sort((a, b) => {
      const ia = AGY_LEVEL_ORDER.indexOf(a as (typeof AGY_LEVEL_ORDER)[number]);
      const ib = AGY_LEVEL_ORDER.indexOf(b as (typeof AGY_LEVEL_ORDER)[number]);
      return (ia === -1 ? AGY_LEVEL_ORDER.length : ia) - (ib === -1 ? AGY_LEVEL_ORDER.length : ib);
    });
    return {
      id: m.id,
      name: m.name,
      efforts,
      ...(m.defaultEffort && efforts.includes(m.defaultEffort) ? { defaultEffort: m.defaultEffort } : {}),
    };
  });
}

let cachedAgyModels: { key: string; models: CodexModelInfo[]; at: number } | undefined;

export function clearAgyModelsCache(): void {
  cachedAgyModels = undefined;
}

export interface ReadAgyModelsOptions {
  agyBin?: string;
  cwd?: string;
  timeoutMs?: number;
  now?: () => number;
  skipCache?: boolean;
  /** Stops agy once aborted. */
  signal?: AbortSignal;
}

/** Run the non-prompt `agy models` command and parse its output. Returns `[]` on any failure. */
export async function readAgyModels(opts: ReadAgyModelsOptions = {}): Promise<CodexModelInfo[]> {
  const agyBin = opts.agyBin ?? process.env.GASHO_AGY_BIN ?? "agy";
  const now = opts.now ?? Date.now;
  if (!opts.skipCache && cachedAgyModels && cachedAgyModels.key === agyBin && now() - cachedAgyModels.at < AGY_MODELS_CACHE_TTL_MS) {
    return cachedAgyModels.models;
  }

  const models = await new Promise<CodexModelInfo[]>((resolve) => {
    let settled = false;
    let child: ChildProcess | undefined;
    let timer: NodeJS.Timeout | undefined;
    let stdout = "";

    const finish = (list: CodexModelInfo[]) => {
      if (settled) return;
      settled = true;
      if (timer) clearTimeout(timer);
      opts.signal?.removeEventListener("abort", onAbort);
      killProcessTree(child);
      resolve(list);
    };
    const onAbort = () => finish([]);
    if (opts.signal?.aborted) {
      finish([]);
      return;
    }
    opts.signal?.addEventListener("abort", onAbort, { once: true });

    try {
      child = spawn(agyBin, ["models"], {
        cwd: opts.cwd ?? process.cwd(),
        env: { ...process.env, NO_COLOR: "1" },
        stdio: ["ignore", "pipe", "ignore"],
        detached: true,
      });
    } catch {
      finish([]);
      return;
    }

    timer = setTimeout(() => finish([]), opts.timeoutMs ?? AGY_MODELS_TIMEOUT_MS);
    timer.unref();

    child.stdout?.setEncoding("utf8");
    child.stdout?.on("data", (chunk: string) => {
      if (stdout.length < 256 * 1024) stdout += chunk;
    });
    child.on("error", () => finish([]));
    child.on("close", (code) => {
      if (code !== 0) {
        finish([]);
        return;
      }
      finish(parseAgyModelsOutput(stdout));
    });
  });

  if (models.length > 0 && !opts.skipCache) {
    cachedAgyModels = { key: agyBin, models, at: now() };
  }
  return models;
}

// ---- ACP client for one-shot minutes generation ----

interface ConfigSelect {
  configId: string;
  currentValue: string;
  values: string[];
}

function selectConfigOption(configOptions: unknown, category: string): ConfigSelect | undefined {
  if (!Array.isArray(configOptions)) return undefined;
  const opt = configOptions.find((o) => strAt(o, "category") === category);
  if (!isRecord(opt)) return undefined;
  const configId = strAt(opt, "id") ?? category;
  const currentValue = strAt(opt, "currentValue") ?? "";
  const values: string[] = [];
  const rawOptions = Array.isArray(opt.options) ? opt.options : [];
  for (const item of rawOptions) {
    if (!isRecord(item)) continue;
    if (Array.isArray(item.options)) {
      for (const inner of item.options) {
        const val = strAt(inner, "value");
        if (val !== undefined) values.push(val);
      }
    } else {
      const val = strAt(item, "value");
      if (val !== undefined) values.push(val);
    }
  }
  return { configId, currentValue, values };
}

function shortErrorLine(text: string, fallback: string): string {
  const line = text
    .split("\n")
    .map((l) => l.trim())
    .find((l) => l.length > 0);
  return line ? line.slice(0, 160) : fallback;
}

function mapRpcError(code: number | undefined, message: string): Extract<CliOutcome, { ok: false }> {
  if (code === -32000) {
    return { ok: false, kind: "auth", reason: "Antigravity にログインしていません" };
  }
  const kind = classifyErrorMessage(message);
  if (kind === "auth") return { ok: false, kind: "auth", reason: "ログイン切れ" };
  if (kind === "quota") return { ok: false, kind: "quota", reason: "使用量の上限" };
  return { ok: false, kind: "error", reason: shortErrorLine(message, "議事録の生成に失敗しました") };
}

export interface AgyMinutesOptions {
  config: MinutesModelConfig;
  prompt: string;
  agyDir: string;
  timeoutMs: number;
  agyBin?: string;
  nodeBin?: string;
  /** Stops agy once aborted. */
  signal?: AbortSignal;
}

interface PendingRpc {
  resolve: (result: unknown) => void;
  reject: (err: { code?: number; message: string }) => void;
  timer: NodeJS.Timeout;
}

/**
 * Generate meeting minutes once via unmodified `agy acp --agent conversession-minutes`.
 * Never retries automatically and never falls back to another model.
 */
export async function runAgyMinutes(opts: AgyMinutesOptions): Promise<CliOutcome> {
  try {
    await prepareAgyMinutesDir(opts.agyDir, opts.nodeBin);
  } catch (e) {
    const err = e as NodeJS.ErrnoException;
    return { ok: false, kind: "error", reason: `Antigravity の作業フォルダー ${opts.agyDir} を用意できませんでした（${err.code ?? err.message}）` };
  }
  const bin = opts.agyBin ?? process.env.GASHO_AGY_BIN ?? "agy";
  const args = ["acp", "--agent", AGY_MINUTES_AGENT];

  return new Promise<CliOutcome>((resolve) => {
    let settled = false;
    let child: ChildProcess | undefined;
    let overallTimer: NodeJS.Timeout | undefined;
    let nextId = 1;
    const pending = new Map<number, PendingRpc>();
    const chunks: string[] = [];
    let stderr = "";
    let buf = "";

    const cleanup = () => {
      opts.signal?.removeEventListener("abort", onAbort);
      if (overallTimer) {
        clearTimeout(overallTimer);
        overallTimer = undefined;
      }
      for (const p of pending.values()) {
        clearTimeout(p.timer);
      }
      pending.clear();
      if (child?.stdin?.writable) {
        try {
          child.stdin.end();
        } catch {
          // ignore
        }
      }
      killProcessTree(child);
    };

    const finish = (outcome: CliOutcome) => {
      if (settled) return;
      settled = true;
      cleanup();
      resolve(outcome);
    };
    const onAbort = () => finish({ ok: false, kind: "error", reason: "中断されました" });
    if (opts.signal?.aborted) {
      onAbort();
      return;
    }
    opts.signal?.addEventListener("abort", onAbort, { once: true });

    const send = (msg: object) => {
      if (child?.stdin?.writable) {
        child.stdin.write(`${JSON.stringify(msg)}\n`);
      }
    };

    const request = (method: string, params: Record<string, unknown>, timeoutMs: number): Promise<unknown> => {
      return new Promise((res, rej) => {
        if (settled) {
          rej({ message: "中断されました" });
          return;
        }
        const id = nextId++;
        const timer = setTimeout(() => {
          pending.delete(id);
          rej({ message: `時間切れ（${Math.round(timeoutMs / 1000)}秒）` });
        }, timeoutMs);
        timer.unref();
        pending.set(id, { resolve: res, reject: rej, timer });
        send({ jsonrpc: "2.0", id, method, params });
      });
    };

    const rejectPermission = (rid: unknown, params: Record<string, unknown>) => {
      const options = Array.isArray(params.options) ? params.options : [];
      const rejectOpt = options.find((o) => strAt(o, "kind") === "reject_once");
      const optionId = strAt(rejectOpt, "optionId");
      const result = optionId
        ? { outcome: { outcome: "selected", optionId } }
        : { outcome: { outcome: "cancelled" } };
      send({ jsonrpc: "2.0", id: rid, result });
    };

    const handleMessage = (msg: Record<string, unknown>) => {
      // Response to one of our requests.
      if (msg.id !== undefined && msg.method === undefined) {
        const id = typeof msg.id === "number" ? msg.id : Number(msg.id);
        const p = pending.get(id);
        if (!p) return;
        pending.delete(id);
        clearTimeout(p.timer);
        if (isRecord(msg.error)) {
          const code = typeof msg.error.code === "number" ? msg.error.code : undefined;
          const message = strAt(msg.error, "message") ?? "Antigravity の呼び出しに失敗しました";
          p.reject({ ...(code !== undefined ? { code } : {}), message });
        } else {
          p.resolve(msg.result);
        }
        return;
      }

      const method = strAt(msg, "method");
      const params = isRecord(msg.params) ? msg.params : {};

      // Server -> client request.
      if (msg.id !== undefined && method) {
        if (method === "session/request_permission") {
          rejectPermission(msg.id, params);
          finish({
            ok: false,
            kind: "command_violation",
            reason: "議事録作成中に許可されていない道具を使おうとしたため中断しました",
          });
          return;
        }
        if (method === "elicitation/create") {
          send({ jsonrpc: "2.0", id: msg.id, result: { action: "decline" } });
          return;
        }
        send({ jsonrpc: "2.0", id: msg.id, error: { code: -32601, message: "Method not found" } });
        return;
      }

      // Server -> client notification.
      if (method === "session/update") {
        const update = isRecord(params.update) ? params.update : undefined;
        if (!update) return;
        const kind = strAt(update, "sessionUpdate");
        if (kind === "agent_message_chunk") {
          const content = isRecord(update.content) ? update.content : undefined;
          const text = strAt(content, "text");
          if (text) chunks.push(text);
        } else if (kind === "tool_call" || kind === "tool_call_update") {
          finish({
            ok: false,
            kind: "command_violation",
            reason: "議事録作成中に許可されていない道具を使おうとしたため中断しました",
          });
        }
      }
    };

    try {
      child = spawn(bin, args, {
        cwd: opts.agyDir,
        env: { ...process.env, NO_COLOR: "1" },
        stdio: ["pipe", "pipe", "pipe"],
        detached: true,
      });
    } catch (e) {
      const err = e as NodeJS.ErrnoException;
      if (err.code === "ENOENT") {
        finish({ ok: false, kind: "error", reason: "Antigravity (agy) が見つかりません" });
      } else {
        finish({ ok: false, kind: "error", reason: shortErrorLine(err.message ?? "", "Antigravity を起動できませんでした") });
      }
      return;
    }

    overallTimer = setTimeout(() => {
      finish({ ok: false, kind: "timeout", reason: `時間切れ（${Math.round(opts.timeoutMs / 1000)}秒）` });
    }, opts.timeoutMs);
    overallTimer.unref();

    // Writing to an agy that has ended fails here; "close" says why it ended.
    child.stdin?.on("error", () => {});

    child.stderr?.setEncoding("utf8");
    child.stderr?.on("data", (chunk: string) => {
      if (stderr.length < 16 * 1024) stderr += chunk;
    });

    child.stdout?.setEncoding("utf8");
    child.stdout?.on("data", (chunk: string) => {
      if (settled) return;
      buf += chunk;
      let nl = buf.indexOf("\n");
      while (nl !== -1) {
        const line = buf.slice(0, nl).trim();
        buf = buf.slice(nl + 1);
        nl = buf.indexOf("\n");
        if (!line) continue;
        try {
          const parsed = JSON.parse(line) as unknown;
          if (isRecord(parsed)) handleMessage(parsed);
        } catch {
          // Ignore non-JSON diagnostic lines if any.
        }
        if (settled) return;
      }
    });

    child.on("error", (err: NodeJS.ErrnoException) => {
      if (err.code === "ENOENT") {
        finish({ ok: false, kind: "error", reason: "Antigravity (agy) が見つかりません" });
      } else {
        finish({ ok: false, kind: "error", reason: shortErrorLine(err.message, "Antigravity の実行に失敗しました") });
      }
    });

    child.on("close", (code) => {
      if (settled) return;
      if (code === 127) {
        finish({ ok: false, kind: "error", reason: "Antigravity (agy) が見つかりません" });
        return;
      }
      const combined = stderr.trim();
      const kind = classifyErrorMessage(combined);
      if (kind === "auth") {
        finish({ ok: false, kind: "auth", reason: "ログイン切れ" });
      } else if (kind === "quota") {
        finish({ ok: false, kind: "quota", reason: "使用量の上限" });
      } else {
        finish({
          ok: false,
          kind: "error",
          reason: shortErrorLine(combined, "Antigravity との接続が切れました"),
        });
      }
    });

    void (async () => {
      try {
        await request(
          "initialize",
          {
            protocolVersion: 1,
            clientInfo: { name: "gasho-conversession", title: "Conversession", version: "1.0.0" },
            clientCapabilities: {
              fs: { readTextFile: false, writeTextFile: false },
              terminal: false,
            },
          },
          Math.min(AGY_OPEN_TIMEOUT_MS, opts.timeoutMs),
        );
        if (settled) return;

        const opened = await request(
          "session/new",
          { cwd: opts.agyDir, mcpServers: [] },
          Math.min(AGY_OPEN_TIMEOUT_MS, opts.timeoutMs),
        );
        if (settled) return;

        const sessionId = strAt(opened, "sessionId");
        if (!sessionId) {
          finish({ ok: false, kind: "error", reason: "Antigravity がセッションの ID を返しませんでした" });
          return;
        }

        let configOptions: unknown = isRecord(opened) ? opened.configOptions : undefined;

        if (opts.config.model) {
          const modelSel = selectConfigOption(configOptions, "model");
          if (!modelSel || (modelSel.values.length > 0 && !modelSel.values.includes(opts.config.model))) {
            finish({
              ok: false,
              kind: "error",
              reason: `このモデルは、この Antigravity にありません：${opts.config.model}`,
            });
            return;
          }
          if (modelSel.currentValue !== opts.config.model) {
            const switched = await request(
              "session/set_config_option",
              { sessionId, configId: modelSel.configId, value: opts.config.model },
              Math.min(AGY_REQUEST_TIMEOUT_MS, opts.timeoutMs),
            );
            if (settled) return;
            if (isRecord(switched) && switched.configOptions !== undefined) {
              configOptions = switched.configOptions;
            }
          }
        }

        if (opts.config.effort) {
          const levelSel = selectConfigOption(configOptions, "thought_level");
          if (levelSel) {
            if (levelSel.values.length > 0 && !levelSel.values.includes(opts.config.effort)) {
              finish({
                ok: false,
                kind: "error",
                reason: `この思考レベルは選べません：${opts.config.effort}`,
              });
              return;
            }
            if (levelSel.currentValue !== opts.config.effort) {
              await request(
                "session/set_config_option",
                { sessionId, configId: levelSel.configId, value: opts.config.effort },
                Math.min(AGY_REQUEST_TIMEOUT_MS, opts.timeoutMs),
              );
              if (settled) return;
            }
          }
        }

        const promptRes = await request(
          "session/prompt",
          { sessionId, prompt: [{ type: "text", text: opts.prompt }] },
          opts.timeoutMs,
        );
        if (settled) return;

        if (strAt(promptRes, "stopReason") === "cancelled") {
          finish({ ok: false, kind: "error", reason: "議事録の生成が中断されました" });
          return;
        }

        const text = chunks.join("").trim();
        if (!text) {
          finish({ ok: false, kind: "error", reason: "応答が空でした" });
          return;
        }
        finish({ ok: true, text });
      } catch (e) {
        if (settled) return;
        const err = e as { code?: number; message?: string };
        const message = err.message ?? "議事録の生成に失敗しました";
        if (message.startsWith("時間切れ")) {
          finish({ ok: false, kind: "timeout", reason: message });
        } else {
          finish(mapRpcError(err.code, message));
        }
      }
    })();
  });
}
