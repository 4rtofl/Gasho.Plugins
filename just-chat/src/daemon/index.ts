// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The daemon part of Just Chat: the list of this working server's chats and their folders (store.ts). The web part
// starts and removes the sessions (useLaunchSession, useRemoveSession); these methods are what GPUI and Mobile call too.
import { defineDaemonPlugin, PluginError, type DaemonContext } from "@gasho/plugin-sdk/daemon";
import type { ChatList } from "../types.ts";
import { ChatStore } from "./store.ts";

const refuse = (message: string) => new PluginError(message);

// One per dataDir, so that the changes of one working server's calls wait for each other.
const stores = new Map<string, ChatStore>();
function store(ctx: Pick<DaemonContext, "dataDir">): ChatStore {
  let s = stores.get(ctx.dataDir);
  if (!s) {
    s = new ChatStore(ctx.dataDir, refuse);
    stores.set(ctx.dataDir, s);
  }
  return s;
}

const field = (params: unknown, key: string): unknown => (typeof params === "object" && params !== null ? (params as Record<string, unknown>)[key] : undefined);

export default defineDaemonPlugin({
  methods: {
    /** The chats, the newest first (ChatList). */
    async list(_params, ctx): Promise<ChatList> {
      return { chats: await store(ctx).list() };
    },
    /** A chat, with its folder ({ id }). */
    open: (params, ctx) => store(ctx).open(field(params, "id")),
    /** A new chat and its empty folder (CreateParams): the web part starts its session there, then calls attach. */
    create: (params, ctx) => store(ctx).create(params),
    /** Keeps the session of a chat ({ id, sessionId }). */
    attach: (params, ctx) => store(ctx).attach(field(params, "id"), field(params, "sessionId")),
    /** Names a chat ({ id, title }); an empty title takes the name away. */
    rename: (params, ctx) => store(ctx).rename(field(params, "id"), field(params, "title")),
    /** Tells that the chat's removal begins ({ id }): the web part ends its session next, then calls remove. */
    startRemove: (params, ctx) => store(ctx).startRemove(field(params, "id")),
    /** Gives up a removal that began ({ id }). */
    cancelRemove: (params, ctx) => store(ctx).cancelRemove(field(params, "id")),
    /** Takes a chat off the list and removes its folder ({ id }). */
    remove: (params, ctx) => store(ctx).remove(field(params, "id")),
  },
});
