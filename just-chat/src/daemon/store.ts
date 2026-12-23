// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The list of chats of this working server (chats.json in the plugin's dataDir) and their folders (dataDir/chats/<id>/).
// Each change reads the file, changes it and writes it again (to a file beside it, then renamed over it), one at a
// time, so that two calls at once lose neither change.
import { randomUUID } from "node:crypto";
import fs from "node:fs/promises";
import path from "node:path";
import type { EffortLevel, SessionModel } from "@gasho/plugin-sdk";
import { CHAT_AGENTS, MAX_TITLE, type Chat, type ChatAgent, type ChatWithDir, type CreateParams } from "../types.ts";

/** An error whose message the person reads (PluginError of the SDK, made by the caller). */
export type Refuse = (message: string) => Error;

const MODELS: readonly SessionModel[] = ["default", "opus", "fable", "sonnet", "haiku"];
const EFFORTS: readonly EffortLevel[] = ["low", "medium", "high", "xhigh", "max"];
const ID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
/** A session id as gasho-daemon gives them (a UUID, a Codex thread id): a word, without "/" or "..". */
const SESSION_RE = /^[\w-]{1,128}$/;

/**
 * How long (ms) a removal that began (startRemove) holds: a screen closed in the middle of it ends it neither way. Longer
 * than the Gasho server waits for the session to end (30 s), which comes between startRemove and remove.
 */
const REMOVING_MS = 60_000;
const BEING_REMOVED = "このチャットは、削除の途中です。";

const isObject = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

/** A title as kept: trimmed, on one line, at most MAX_TITLE characters; undefined when nothing is left. */
export function cleanTitle(v: unknown): string | undefined {
  if (typeof v !== "string") return undefined;
  const t = [...v.replace(/\s+/g, " ").trim()].slice(0, MAX_TITLE).join("");
  return t === "" ? undefined : t;
}

/** A chat read from the file, or undefined for one that is not right (it is dropped, not shown broken). */
function readChat(v: unknown): Chat | undefined {
  if (!isObject(v)) return undefined;
  const { id, title, agent, model, effort, createdAt, sessionId, removingAt } = v;
  if (typeof id !== "string" || !ID_RE.test(id)) return undefined;
  if (!CHAT_AGENTS.includes(agent as ChatAgent)) return undefined;
  if (typeof createdAt !== "number" || !Number.isFinite(createdAt)) return undefined;
  const t = cleanTitle(title);
  return {
    id,
    ...(t ? { title: t } : {}),
    agent: agent as ChatAgent,
    ...(MODELS.includes(model as SessionModel) ? { model: model as SessionModel } : {}),
    ...(EFFORTS.includes(effort as EffortLevel) ? { effort: effort as EffortLevel } : {}),
    createdAt,
    ...(typeof sessionId === "string" && SESSION_RE.test(sessionId) ? { sessionId } : {}),
    ...(typeof removingAt === "number" && Number.isFinite(removingAt) ? { removingAt } : {}),
  };
}

export class ChatStore {
  readonly file: string;
  readonly chatsDir: string;
  private queue: Promise<unknown> = Promise.resolve();
  private readonly refuse: Refuse;
  private readonly now: () => number;

  constructor(dataDir: string, refuse: Refuse, now: () => number = Date.now) {
    this.refuse = refuse;
    this.now = now;
    this.file = path.join(dataDir, "chats.json");
    this.chatsDir = path.join(dataDir, "chats");
  }

  /** The folder of a chat (whose id was checked). */
  dirOf(id: string): string {
    return path.join(this.chatsDir, id);
  }

  private isRemoving({ removingAt }: Chat): boolean {
    const now = this.now();
    return removingAt !== undefined && removingAt <= now && now - removingAt < REMOVING_MS;
  }

  private withDir = (c: Chat): ChatWithDir => {
    const { removingAt: _, ...kept } = c;
    return { ...kept, cwd: this.dirOf(c.id), ...(this.isRemoving(c) ? { removing: true } : {}) };
  };

  private async read(): Promise<Chat[]> {
    let text: string;
    try {
      text = await fs.readFile(this.file, "utf8");
    } catch (e) {
      if ((e as NodeJS.ErrnoException).code === "ENOENT") return [];
      throw e;
    }
    let raw: unknown;
    try {
      raw = JSON.parse(text);
    } catch {
      throw this.refuse(`チャットの一覧（${this.file}）が JSON として読めません。直すか消してください。`);
    }
    const list = isObject(raw) && Array.isArray(raw.chats) ? raw.chats : [];
    return list.flatMap((c) => readChat(c) ?? []);
  }

  private async write(chats: Chat[]): Promise<void> {
    await fs.mkdir(path.dirname(this.file), { recursive: true });
    const tmp = `${this.file}.${process.pid}.tmp`;
    await fs.writeFile(tmp, `${JSON.stringify({ chats }, null, 2)}\n`);
    await fs.rename(tmp, this.file);
  }

  /** Runs `f` after the changes before it. */
  private serial<T>(f: () => Promise<T>): Promise<T> {
    const run = this.queue.then(f, f);
    this.queue = run.catch(() => undefined);
    return run;
  }

  /** Changes the list: `f` gets the chats and gives what to answer; the list it changed is written. */
  private change<T>(f: (chats: Chat[]) => T | Promise<T>): Promise<T> {
    return this.serial(async () => {
      const chats = await this.read();
      const r = await f(chats);
      await this.write(chats);
      return r;
    });
  }

  private checkId(id: unknown): string {
    if (typeof id !== "string" || !ID_RE.test(id)) throw this.refuse("チャットの ID が正しくありません。");
    return id;
  }

  private find(chats: Chat[], id: unknown): Chat {
    const checked = this.checkId(id);
    const c = chats.find((x) => x.id === checked);
    if (!c) throw this.refuse("このチャットは見つかりません。削除されたかもしれません。");
    return c;
  }

  /** The chats, the newest first. */
  async list(): Promise<ChatWithDir[]> {
    const chats = await this.serial(() => this.read());
    return chats.sort((a, b) => b.createdAt - a.createdAt).map(this.withDir);
  }

  async open(id: unknown): Promise<ChatWithDir> {
    const chats = await this.serial(() => this.read());
    return this.withDir(this.find(chats, id));
  }

  /** A new chat, with its empty folder made. */
  async create(params: unknown): Promise<ChatWithDir> {
    if (!isObject(params)) throw this.refuse("チャットの作り方が正しくありません。");
    const { agent, model, effort, title } = params as Partial<CreateParams>;
    if (!CHAT_AGENTS.includes(agent as ChatAgent)) throw this.refuse("エージェントは Claude Code・Codex・Antigravity から選んでください。");
    if (model !== undefined && !MODELS.includes(model)) throw this.refuse("モデルの指定が正しくありません。");
    if (effort !== undefined && !EFFORTS.includes(effort)) throw this.refuse("effort の指定が正しくありません。");
    return this.change(async (chats) => {
      const id = randomUUID();
      // Empty: the session's agent has nothing to read there, and may not write there either.
      await fs.mkdir(this.dirOf(id), { recursive: true });
      const t = cleanTitle(title);
      const chat: Chat = {
        id,
        ...(t ? { title: t } : {}),
        agent: agent as ChatAgent,
        ...(model ? { model } : {}),
        ...(effort ? { effort } : {}),
        createdAt: this.now(),
      };
      chats.push(chat);
      return this.withDir(chat);
    });
  }

  /** Keeps the session that runs a chat: the one started for it, or the id it goes on under. Not while it is removed. */
  async attach(id: unknown, sessionId: unknown): Promise<ChatWithDir> {
    if (typeof sessionId !== "string" || !SESSION_RE.test(sessionId)) throw this.refuse("セッションの ID が正しくありません。");
    return this.change((chats) => {
      const c = this.find(chats, id);
      if (this.isRemoving(c)) throw this.refuse(BEING_REMOVED);
      c.sessionId = sessionId;
      return this.withDir(c);
    });
  }

  async rename(id: unknown, title: unknown): Promise<ChatWithDir> {
    if (typeof title !== "string") throw this.refuse("題名が正しくありません。");
    return this.change((chats) => {
      const c = this.find(chats, id);
      const t = cleanTitle(title);
      if (t) c.title = t;
      else delete c.title;
      return this.withDir(c);
    });
  }

  /**
   * Keeps that a screen began to remove a chat, before it ends the chat's session: the other screens, which see the
   * session gone, then do not open its conversation again. It holds until remove, cancelRemove or REMOVING_MS.
   */
  async startRemove(id: unknown): Promise<ChatWithDir> {
    return this.change((chats) => {
      const c = this.find(chats, id);
      if (this.isRemoving(c)) throw this.refuse(BEING_REMOVED);
      c.removingAt = this.now();
      return this.withDir(c);
    });
  }

  /** Gives up a removal that began: the chat stays, and can be used as before. */
  async cancelRemove(id: unknown): Promise<ChatWithDir> {
    return this.change((chats) => {
      const c = this.find(chats, id);
      delete c.removingAt;
      return this.withDir(c);
    });
  }

  /** Takes a chat off the list and removes its folder. Its session is the web part's to remove first. */
  async remove(id: unknown): Promise<{ id: string }> {
    return this.change(async (chats) => {
      const c = this.find(chats, id);
      chats.splice(chats.indexOf(c), 1);
      await fs.rm(this.dirOf(c.id), { recursive: true, force: true });
      return { id: c.id };
    });
  }
}
