// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The conversation last used for each board plugin in the board's 「プラグインを作る」 panel, kept in chats.json of the
// kanban's folder of the working server, beside the watched repositories: the panel opens it again for that plugin.
// Only the session's id is kept; the conversation itself is Claude Code's, on the working server.
import fs from "node:fs/promises";
import { PluginError } from "@gasho/plugin-sdk/daemon";
import { pluginName, writeWhole } from "./reader.ts";

/** A session's id, as Gasho gives it. */
const sessionIdOf = (v: unknown): v is string => typeof v === "string" && v.length > 0 && v.length <= 200;

/** The conversations of `v` ({ plugin: sessionId }); anything else is left out. */
function chatsOf(v: unknown): Record<string, string> {
  if (typeof v !== "object" || v === null || Array.isArray(v)) return {};
  return Object.fromEntries(Object.entries(v).filter(([name, id]) => pluginName(name) && sessionIdOf(id)));
}

export class ChatMemory {
  private file: string;
  private chats: Record<string, string> | undefined;
  /** The last write: one at a time, each with what is here when it starts. */
  private writing: Promise<unknown> = Promise.resolve();

  constructor(file: string) {
    this.file = file;
  }

  /** The conversation last used for each board plugin: { plugin: sessionId }. A broken file is taken for none. */
  async all(): Promise<Record<string, string>> {
    if (!this.chats) {
      const text = await fs.readFile(this.file, "utf8").catch(() => undefined);
      let v: unknown;
      try {
        v = text === undefined ? undefined : JSON.parse(text);
      } catch {
        v = undefined;
      }
      this.chats ??= chatsOf(v);
    }
    return { ...this.chats };
  }

  /** Keeps { plugin, sessionId } as the plugin's conversation, or forgets the plugin's without `sessionId`; all of them. */
  remember(params: unknown): Promise<Record<string, string>> {
    const { plugin, sessionId } = (typeof params === "object" && params !== null ? params : {}) as { plugin?: unknown; sessionId?: unknown };
    if (!pluginName(plugin) || (sessionId !== undefined && !sessionIdOf(sessionId))) throw new PluginError("覚える会話の指定が正しくありません。");
    const done = this.writing.then(async () => {
      const next = await this.all();
      if (sessionId === undefined) delete next[plugin];
      else next[plugin] = sessionId;
      try {
        await writeWhole(this.file, `${JSON.stringify(next, null, 2)}\n`);
      } catch (e) {
        throw new PluginError(`会話を覚えられませんでした：${e instanceof Error ? e.message : String(e)}`);
      }
      this.chats = next;
      return { ...next };
    });
    this.writing = done.catch(() => undefined);
    return done;
  }
}
