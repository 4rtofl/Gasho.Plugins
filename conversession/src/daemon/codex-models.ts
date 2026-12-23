// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Reads the models Codex offers on this working server so Conversession's setup screen can list
// them even before gasho-daemon has opened a Codex session (and populated MachineInfo.agents.codex.models).
//
// Fast path: reads $CODEX_HOME/models_cache.json (same catalog Codex uses for its own picker).
// Fallback: spawns a short-lived `codex app-server` over stdio and calls `initialize` + `model/list`.
import { spawn } from "node:child_process";
import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import type { CodexModelInfo } from "../types.ts";
import { killProcessTree } from "./proc.ts";

const APP_SERVER_TIMEOUT_MS = 8_000;
const MODEL_PAGES_MAX = 5;
const CACHE_TTL_MS = 5 * 60_000;

const isRecord = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
const nonEmpty = (v: unknown): string | undefined => (typeof v === "string" && v.trim().length > 0 ? v.trim() : undefined);

/**
 * Parse Codex's `models_cache.json` (`{ models: [...] }`) into `CodexModelInfo[]`.
 * Keeps models with `visibility === "list"` (or not hidden when visibility is absent), sorted by `priority`.
 */
export function parseModelsCache(raw: unknown): CodexModelInfo[] {
  if (!isRecord(raw) || !Array.isArray(raw.models)) return [];
  const indexed: { priority: number; order: number; model: CodexModelInfo }[] = [];

  for (let i = 0; i < raw.models.length; i++) {
    const item = raw.models[i];
    if (!isRecord(item)) continue;
    const visibility = nonEmpty(item.visibility);
    if (visibility !== undefined) {
      if (visibility !== "list") continue;
    } else if (item.hidden === true) {
      continue;
    }
    const id = nonEmpty(item.slug) ?? nonEmpty(item.model) ?? nonEmpty(item.id);
    if (!id) continue;
    const name = nonEmpty(item.display_name) ?? nonEmpty(item.displayName) ?? id;
    const efforts: string[] = [];
    const levels = Array.isArray(item.supported_reasoning_levels)
      ? item.supported_reasoning_levels
      : Array.isArray(item.supportedReasoningEfforts)
        ? item.supportedReasoningEfforts
        : [];
    for (const lv of levels) {
      if (!isRecord(lv)) continue;
      const ef = nonEmpty(lv.effort) ?? nonEmpty(lv.reasoningEffort);
      if (ef && !efforts.includes(ef)) efforts.push(ef);
    }
    const defaultEffort = nonEmpty(item.default_reasoning_level) ?? nonEmpty(item.defaultReasoningEffort);
    const priority = typeof item.priority === "number" && Number.isFinite(item.priority) ? item.priority : Number.MAX_SAFE_INTEGER;
    indexed.push({
      priority,
      order: i,
      model: {
        id,
        name,
        efforts,
        ...(defaultEffort ? { defaultEffort } : {}),
      },
    });
  }

  indexed.sort((a, b) => a.priority - b.priority || a.order - b.order);
  const seen = new Set<string>();
  const out: CodexModelInfo[] = [];
  for (const x of indexed) {
    if (seen.has(x.model.id)) continue;
    seen.add(x.model.id);
    out.push(x.model);
  }
  return out;
}

/** Parse one page of `codex app-server`'s `model/list` result (matches Gasho.Daemon's codex_map.rs). */
export function parseAppServerModels(page: unknown): { models: CodexModelInfo[]; nextCursor?: string } {
  if (!isRecord(page) || !Array.isArray(page.data)) return { models: [] };
  const models: CodexModelInfo[] = [];
  for (const item of page.data) {
    if (!isRecord(item)) continue;
    if (item.hidden === true) continue;
    const id = nonEmpty(item.model) ?? nonEmpty(item.id);
    if (!id) continue;
    const name = nonEmpty(item.displayName) ?? id;
    const efforts: string[] = [];
    if (Array.isArray(item.supportedReasoningEfforts)) {
      for (const e of item.supportedReasoningEfforts) {
        if (!isRecord(e)) continue;
        const ef = nonEmpty(e.reasoningEffort);
        if (ef && !efforts.includes(ef)) efforts.push(ef);
      }
    }
    const defaultEffort = nonEmpty(item.defaultReasoningEffort);
    models.push({
      id,
      name,
      efforts,
      ...(defaultEffort ? { defaultEffort } : {}),
    });
  }
  const nextCursor = nonEmpty(page.nextCursor);
  return { models, ...(nextCursor ? { nextCursor } : {}) };
}

/** Query a short-lived `codex app-server` via stdio JSON-RPC (`initialize` -> `model/list`). */
export function readCodexModelsFromAppServer(
  codexBin: string,
  cwd: string,
  timeoutMs = APP_SERVER_TIMEOUT_MS,
  signal?: AbortSignal,
): Promise<CodexModelInfo[]> {
  return new Promise((resolve) => {
    let settled = false;
    let child: ReturnType<typeof spawn> | undefined;
    let timer: NodeJS.Timeout | undefined;

    const finish = (models: CodexModelInfo[]) => {
      if (settled) return;
      settled = true;
      if (timer) clearTimeout(timer);
      signal?.removeEventListener("abort", onAbort);
      killProcessTree(child);
      resolve(models);
    };
    const onAbort = () => finish([]);
    if (signal?.aborted) {
      finish([]);
      return;
    }
    signal?.addEventListener("abort", onAbort, { once: true });

    try {
      child = spawn(codexBin, ["app-server"], {
        cwd,
        env: { ...process.env, NO_COLOR: "1" },
        stdio: ["pipe", "pipe", "ignore"],
        detached: true,
      });
    } catch {
      finish([]);
      return;
    }

    timer = setTimeout(() => finish([]), timeoutMs);
    timer.unref();

    const collected: CodexModelInfo[] = [];
    const seen = new Set<string>();
    let pageCount = 0;
    let nextId = 2;
    let pendingListId: number | undefined;
    let buf = "";

    const send = (msg: object) => {
      if (child?.stdin?.writable) {
        child.stdin.write(`${JSON.stringify(msg)}\n`);
      }
    };

    const requestPage = (cursor: string | null) => {
      pageCount += 1;
      const id = nextId++;
      pendingListId = id;
      send({ jsonrpc: "2.0", id, method: "model/list", params: { cursor } });
    };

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
        let msg: unknown;
        try {
          msg = JSON.parse(line);
        } catch {
          continue;
        }
        if (!isRecord(msg)) continue;
        if (msg.id === 1) {
          if (msg.error) {
            finish([]);
            return;
          }
          requestPage(null);
        } else if (pendingListId !== undefined && msg.id === pendingListId) {
          if (msg.error) {
            finish(collected);
            return;
          }
          const { models, nextCursor } = parseAppServerModels(msg.result);
          for (const m of models) {
            if (!seen.has(m.id)) {
              seen.add(m.id);
              collected.push(m);
            }
          }
          if (nextCursor && pageCount < MODEL_PAGES_MAX) {
            requestPage(nextCursor);
          } else {
            finish(collected);
            return;
          }
        }
      }
    });

    // Writing to a codex that has ended fails here; "close" follows.
    child.stdin?.on("error", () => {});
    child.on("error", () => finish([]));
    child.on("close", () => finish(collected));

    send({
      jsonrpc: "2.0",
      id: 1,
      method: "initialize",
      params: { clientInfo: { name: "gasho-conversession", version: "1.0.0" }, capabilities: {} },
    });
  });
}

export interface ReadCodexModelsOptions {
  codexHome?: string;
  codexBin?: string;
  cwd?: string;
  timeoutMs?: number;
  skipAppServer?: boolean;
  now?: () => number;
  /** Stops `codex app-server` once aborted. */
  signal?: AbortSignal;
}

const appServerCache = new Map<string, { at: number; models: CodexModelInfo[] }>();

/** Clear in-memory fallback cache (for tests). */
export function clearCodexModelsCache(): void {
  appServerCache.clear();
}

/** Read Codex's available models: fast from models_cache.json, falling back to `codex app-server` model/list. */
export async function readCodexModels(opts: ReadCodexModelsOptions = {}): Promise<CodexModelInfo[]> {
  const codexHome = opts.codexHome ?? process.env.CODEX_HOME ?? path.join(os.homedir(), ".codex");
  const cacheFile = path.join(codexHome, "models_cache.json");
  try {
    const text = await fs.readFile(cacheFile, "utf8");
    const parsed = parseModelsCache(JSON.parse(text));
    if (parsed.length > 0) return parsed;
  } catch {
    // Missing or unreadable cache: fall back to app-server below.
  }

  if (opts.skipAppServer) return [];
  const now = opts.now ?? Date.now;
  const codexBin = opts.codexBin ?? process.env.GASHO_CODEX_BIN ?? "codex";
  const cacheKey = `${codexHome}\0${codexBin}`;
  const cached = appServerCache.get(cacheKey);
  if (cached && now() - cached.at < CACHE_TTL_MS) {
    return cached.models;
  }

  const cwd = opts.cwd ?? os.tmpdir();
  await fs.mkdir(cwd, { recursive: true }).catch(() => undefined);
  const models = await readCodexModelsFromAppServer(codexBin, cwd, opts.timeoutMs, opts.signal);
  if (models.length > 0) {
    appServerCache.set(cacheKey, { at: now(), models });
  }
  return models;
}
