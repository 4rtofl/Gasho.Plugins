// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the web part and the daemon part of KAIMAMI say to each other.

/** The agents whose sessions can be forked, and so peeked at (SessionInfo.agent; absent means Claude Code). */
export const AGENTS = ["claude", "codex", "antigravity"] as const;
export type PeekAgent = (typeof AGENTS)[number];
export const isPeekAgent = (agent: string): agent is PeekAgent => (AGENTS as readonly string[]).includes(agent);

/**
 * The plugin API from which gasho-daemon runs an agent with the session's account and connection. The daemon part needs a
 * newer one (gasho-plugin.json `wasm`); an older one, which cannot peek, shows 「覗く」 for the sessions of home only.
 */
export const SESSION_RUN_API = "1.31";

/** Whether the plugin API `v` (x.y) is `min` or newer; false when it is not known. */
export function apiAtLeast(v: string | undefined, min: string): boolean {
  const [x, y] = (v ?? "").split(".").map(Number);
  const [mx, my] = min.split(".").map(Number);
  if (!Number.isInteger(x) || !Number.isInteger(y)) return false;
  return x! > mx! || (x === mx && y! >= my!);
}

/** The longest question the person can write. */
export const MAX_QUESTION = 1000;

/** The params of `peek`. */
export interface PeekParams {
  /** The person's question; empty or absent: only the built-in prompt. */
  question?: string;
  /** This browser's id of the peek, which `cancel` names. */
  waiter: string;
  /** The session's model (SessionInfo.model), for Codex and Antigravity: only peeks of the same one share a copy. */
  model?: string;
  /** The session's account (SessionInfo.account). gasho-daemon runs the copy with it, whatever is sent here. */
  account?: string;
}

/** What `peek` answers. */
export interface Peek {
  answer: string;
  /** When the fork was made (ms since the epoch): the answer is of that moment. */
  at: number;
}

/** A peek that answered, as the daemon part keeps it for its session. */
export interface SavedPeek extends Peek {
  /** The person's question; empty: only the built-in prompt. */
  question: string;
}

/** The params of `history`. */
export interface HistoryParams {
  /** The ids the session had before /clear or /resume (SessionInfo.previousSessionIds): their peeks are its own. */
  previousSessionIds?: string[];
}

/** What `history` answers: the saved peeks of the session of the call and of its earlier ids, the newest first. */
export interface History {
  peeks: SavedPeek[];
}

/** The params of `cancel`. */
export interface CancelParams {
  waiter: string;
}

/** What `waiting` answers: the peeks waiting for their turn (the limits of copies at a time). */
export interface Waiting {
  /** The waiters (PeekParams.waiter) of the peeks that have not started. */
  waiters: string[];
}
