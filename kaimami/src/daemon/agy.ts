// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Antigravity's fork (README.md「エージェントごとの方法」): an `agy acp` of the plugin's own, spoken to over its stdin
// and stdout as conversession does (conversession/src/daemon/agy.ts), forks the parent's saved conversation with
// session/fork and asks once with session/prompt. agy asks before every command (session/request_permission): every
// request is refused, which fails the tool. The fork is a saved conversation from session/fork on, also when it is
// stopped, so its conversation and its brain/<id>/ are removed afterwards (cleanAgy).
import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { PluginError } from "@gasho/plugin-sdk/daemon";
import { ID, type Job } from "./job.ts";
import { collect, firstLine, type Proc, type Spawn } from "./proc.ts";

const agyBin = () => process.env.GASHO_AGY_BIN ?? "agy";

/** agy's own folder, where brain/<id>/ is. */
export const agyDir = () => path.join(os.homedir(), ".gemini", "antigravity-cli");

/** How long `agy acp` may take to end after SIGTERM before the peek goes on to clean up. */
const END_MS = 5_000;
/** How long `agy conversations clean` may take. */
const CLEAN_MS = 30_000;

type Message = Record<string, unknown>;
const isRecord = (v: unknown): v is Message => typeof v === "object" && v !== null && !Array.isArray(v);
const strAt = (v: unknown, key: string): string | undefined => (isRecord(v) && typeof v[key] === "string" ? v[key] : undefined);

class RpcError extends Error {
  readonly code: number | undefined;
  constructor(message: string, code: number | undefined) {
    super(message);
    this.code = code;
  }
}

/** The client side of ACP (JSON-RPC, one message a line) with `agy acp`. */
class Acp {
  private next = 1;
  private readonly pending = new Map<number, { resolve: (v: unknown) => void; reject: (e: unknown) => void }>();
  private buffer = "";
  /** Why nothing more can be asked, once the process ended. */
  private over: { why: unknown } | undefined;
  /** The session whose answer is kept, once it is asked. */
  answering: string | undefined;
  readonly chunks: string[] = [];
  stderr = "";

  private readonly proc: Proc;

  constructor(proc: Proc) {
    this.proc = proc;
    proc.stdout.setEncoding("utf8");
    proc.stdout.on("data", (chunk: string) => {
      this.buffer += chunk;
      for (let nl = this.buffer.indexOf("\n"); nl >= 0; nl = this.buffer.indexOf("\n")) {
        const line = this.buffer.slice(0, nl).trim();
        this.buffer = this.buffer.slice(nl + 1);
        if (line) this.receive(line);
      }
    });
    proc.stderr.setEncoding("utf8");
    proc.stderr.on("data", (chunk: string) => {
      if (this.stderr.length < 16 * 1024) this.stderr += chunk;
    });
  }

  request(method: string, params: Message): Promise<unknown> {
    if (this.over) return Promise.reject(this.over.why);
    const id = this.next++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.send({ jsonrpc: "2.0", id, method, params });
    });
  }

  /** The process ended: fails the requests not answered, and those made from now on. */
  end(why: unknown): void {
    this.over = { why };
    for (const p of this.pending.values()) p.reject(why);
    this.pending.clear();
  }

  private send(m: Message): void {
    this.proc.stdin.write(`${JSON.stringify(m)}\n`);
  }

  private receive(line: string): void {
    let m: unknown;
    try {
      m = JSON.parse(line);
    } catch {
      return;
    }
    if (!isRecord(m)) return;
    const method = strAt(m, "method");
    const params = isRecord(m.params) ? m.params : {};
    if (m.id !== undefined && method === undefined) {
      const p = this.pending.get(Number(m.id));
      if (!p) return;
      this.pending.delete(Number(m.id));
      if (isRecord(m.error)) p.reject(new RpcError(strAt(m.error, "message") ?? "", typeof m.error.code === "number" ? m.error.code : undefined));
      else p.resolve(m.result);
      return;
    }
    if (m.id !== undefined && method !== undefined) {
      if (method === "session/request_permission") {
        const options = Array.isArray(params.options) ? params.options : [];
        const optionId = strAt(
          options.find((o) => strAt(o, "kind") === "reject_once"),
          "optionId",
        );
        this.send({ jsonrpc: "2.0", id: m.id, result: { outcome: optionId ? { outcome: "selected", optionId } : { outcome: "cancelled" } } });
      } else if (method === "elicitation/create") {
        this.send({ jsonrpc: "2.0", id: m.id, result: { action: "decline" } });
      } else {
        this.send({ jsonrpc: "2.0", id: m.id, error: { code: -32601, message: "Method not found" } });
      }
      return;
    }
    if (method === "session/update" && this.answering !== undefined && strAt(params, "sessionId") === this.answering) {
      const update = isRecord(params.update) ? params.update : undefined;
      if (strAt(update, "sessionUpdate") !== "agent_message_chunk") return;
      const text = strAt(isRecord(update?.content) ? update.content : undefined, "text");
      if (text) this.chunks.push(text);
    }
  }
}

/** The model's choice of the fork's config options, as session/new and session/fork give them. */
function modelOption(configOptions: unknown): { configId: string; current: string; values: string[] } | undefined {
  if (!Array.isArray(configOptions)) return undefined;
  const opt = configOptions.find((o) => strAt(o, "category") === "model");
  if (!isRecord(opt)) return undefined;
  const values: string[] = [];
  for (const item of Array.isArray(opt.options) ? opt.options : []) {
    for (const o of isRecord(item) && Array.isArray(item.options) ? item.options : [item]) {
      const v = strAt(o, "value");
      if (v !== undefined) values.push(v);
    }
  }
  return { configId: strAt(opt, "id") ?? "model", current: strAt(opt, "currentValue") ?? "", values };
}

function failure(e: unknown): unknown {
  if (!(e instanceof RpcError)) return e;
  if (e.code === -32000) return new PluginError("このマシンの Antigravity にログインしてから、もう一度覗いてください（agy login）。");
  const why = firstLine(e.message);
  return new PluginError(why ? `覗けませんでした（${why}）。` : "覗けませんでした。");
}

/** Forks the parent with an `agy acp` in the peek's folder and gives what the fork answered. */
export async function forkAgy(job: Job): Promise<string> {
  // Stopped while its folder was made: the listener below would not hear of it.
  job.signal.throwIfAborted();
  const proc = job.spawn(agyBin(), ["acp"], job.dir);
  const acp = new Acp(proc);
  const ended = proc.exited.then(
    (code) => acp.end(new PluginError(`Antigravity が答える前に終わりました（${firstLine(acp.stderr) ?? `終了コード ${code}`}）。`)),
    (e: NodeJS.ErrnoException) =>
      acp.end(e.code === "ENOENT" ? new PluginError("Antigravity (agy) が見つかりません（gasho-daemon の GASHO_AGY_BIN）。") : e),
  );
  let stop = () => {};
  const stopped = new Promise<never>((_, reject) => {
    stop = () => {
      proc.stop();
      reject(job.signal.reason);
    };
  });
  stopped.catch(() => {});
  job.signal.addEventListener("abort", stop, { once: true });
  /** What `ask` gives, unless the peek is stopped: agy, which may go on after SIGTERM, is not waited for then. */
  const unlessStopped = <T>(ask: () => Promise<T>): Promise<T> => (job.signal.aborted ? stopped : Promise.race([ask(), stopped]));
  /** The fork, once its conversation is noted: also when the peek is stopped before agy's reply is read. */
  const fork = async () => {
    const forked = await acp.request("session/fork", { sessionId: job.sessionId, cwd: job.dir, mcpServers: [] });
    const id = strAt(forked, "sessionId");
    if (!id || !ID.test(id)) throw new PluginError("Antigravity がフォークの ID を返しませんでした。");
    await job.mark({ agyConversation: id });
    return { id, model: modelOption(isRecord(forked) ? forked.configOptions : undefined) };
  };
  let forking: ReturnType<typeof fork> | undefined;
  try {
    await unlessStopped(() =>
      acp.request("initialize", {
        protocolVersion: 1,
        clientInfo: { name: "gasho-kaimami", title: "KAIMAMI", version: "1.0.0" },
        clientCapabilities: { fs: { readTextFile: false, writeTextFile: false }, terminal: false },
      }),
    );
    const { id, model } = await unlessStopped(() => (forking = fork()));
    const value = job.model;
    if (model && value && model.current !== value && model.values.includes(value)) {
      await unlessStopped(() => acp.request("session/set_config_option", { sessionId: id, configId: model.configId, value }));
    }
    acp.answering = id;
    const answered = await unlessStopped(() => acp.request("session/prompt", { sessionId: id, prompt: [{ type: "text", text: job.prompt }] }));
    if (strAt(answered, "stopReason") === "cancelled") throw new PluginError("Antigravity が答えるのを止めました。");
    const text = acp.chunks.join("").trim();
    if (!text) throw new PluginError("Antigravity が何も答えませんでした。");
    return text;
  } catch (e) {
    if (job.signal.aborted) throw job.signal.reason;
    throw failure(e);
  } finally {
    job.signal.removeEventListener("abort", stop);
    proc.stop();
    proc.stdin.end();
    // The conversation is removed once it is noted, and after the process ends, so that it does not write it again.
    await Promise.race([Promise.allSettled([ended, forking]), new Promise((r) => setTimeout(r, END_MS).unref())]);
  }
}

/** Removes the conversation of a fork and its brain/<id>/, which `agy conversations clean` leaves. */
export async function cleanAgy(conversation: string, spawn: Spawn, dir: string): Promise<void> {
  if (!ID.test(conversation)) return;
  const ended = await collect(spawn(agyBin(), ["conversations", "clean", "--yes", conversation], dir), AbortSignal.timeout(CLEAN_MS));
  if (ended.code !== 0) throw new Error(`agy conversations clean ${conversation}: ${firstLine(ended.stderr) ?? `exit ${ended.code}`}`);
  await fs.rm(path.join(agyDir(), "brain", conversation), { recursive: true, force: true });
}
