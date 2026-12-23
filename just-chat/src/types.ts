// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the daemon part keeps and the web part shows: the list of chats of one working server. Only what names a chat
// and finds its session is kept; the conversation is the session's transcript, which the plugin never copies.
import type { EffortLevel, SessionModel } from "@gasho/plugin-sdk";

/** The agents a chat can be started with (Antigravity: on a gasho-daemon that starts it as a chat, 4rtofl/Gasho.Epic#649). */
export type ChatAgent = "claude" | "codex" | "antigravity";

export const CHAT_AGENTS: readonly ChatAgent[] = ["claude", "codex", "antigravity"];

/** A chat of a working server, as its list keeps it (chats.json in the plugin's dataDir). */
export interface Chat {
  /** A UUID: also the name of its folder, dataDir/chats/<id>/. */
  id: string;
  /** The name the person gave it. Absent until then: the screen shows the session's title meanwhile. */
  title?: string;
  agent: ChatAgent;
  /** What it was started with (Claude Code: Opus); absent: the Gasho server's default. */
  model?: SessionModel;
  effort?: EffortLevel;
  /** When it was made (ms since the epoch). */
  createdAt: number;
  /** The session that runs its conversation. Absent until it has been started (or when starting it failed). */
  sessionId?: string;
  /** When a screen began to remove it (ms since the epoch; `startRemove`). */
  removingAt?: number;
}

/** A chat with the folder its session runs in (an absolute path on the working server). */
export interface ChatWithDir extends Omit<Chat, "removingAt"> {
  cwd: string;
  /** A screen is removing it, so its conversation is not to be opened again. */
  removing?: true;
}

/** What `list` answers. */
export interface ChatList {
  chats: ChatWithDir[];
}

export interface CreateParams {
  agent: ChatAgent;
  model?: SessionModel;
  effort?: EffortLevel;
  title?: string;
}

export interface AttachParams {
  id: string;
  sessionId: string;
}

export interface RenameParams {
  id: string;
  /** An empty title takes the name away (the session's title shows again). */
  title: string;
}

export interface IdParams {
  id: string;
}

/** The longest title kept, in characters. */
export const MAX_TITLE = 200;
