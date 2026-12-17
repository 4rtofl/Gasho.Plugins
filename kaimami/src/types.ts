// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the web part and the daemon part of KAIMAMI say to each other.

/** The agents whose sessions can be forked, and so peeked at (SessionInfo.agent; absent means Claude Code). */
export const AGENTS = ["claude", "codex", "antigravity"] as const;
export type PeekAgent = (typeof AGENTS)[number];

/**
 * The plugin API from which gasho-daemon runs the fork with the session's account and connection (ctx.session.run,
 * Gasho.Daemon#311): a session of another account than home, or of an API connection, is peeked at only where both
 * gasho-daemon and the SDK this plugin is built with have it (README.md「プラグインの API の版」).
 */
export const SESSION_RUN_API = "1.31";

/** Whether the plugin API `v` (x.y) is `min` or newer; false when it is not known. */
export function apiAtLeast(v: string | undefined, min: string): boolean {
  const [x, y] = (v ?? "").split(".").map(Number);
  const [mx, my] = min.split(".").map(Number);
  if (!Number.isInteger(x) || !Number.isInteger(y)) return false;
  return x! > mx! || (x === mx && y! >= my!);
}

/**
 * The account of a session (SessionInfo.account: "home", or an account's id), which the SDK this repository builds with
 * lacks; absent for a session Gasho did not start with an account of its choosing.
 */
export const accountOf = (session: object): string | undefined => {
  const a = (session as { account?: unknown }).account;
  return typeof a === "string" ? a : undefined;
};

/** The longest question the person can write. */
export const MAX_QUESTION = 1000;

/** The params of `peek`. */
export interface PeekParams {
  /** The person's question; empty or absent: only the built-in prompt. */
  question?: string;
  /** This browser's id of the peek, which `cancel` names. */
  waiter: string;
  /** The session's model (SessionInfo.model), for Codex and Antigravity, whose ids it holds. */
  model?: string;
  /**
   * The session's account (SessionInfo.account). The daemon part refuses one other than home where gasho-daemon cannot
   * run the fork with it (ctx.session.run), rather than fork it with home's.
   */
  account?: string;
}

/** What `peek` answers. */
export interface Peek {
  answer: string;
  /** When the fork was made (ms since the epoch): the answer is of that moment. */
  at: number;
}

/** The params of `cancel`. */
export interface CancelParams {
  waiter: string;
}

/** The event of the peeks waiting for their turn (the limits of runs at a time), retained. */
export const WAITING_TOPIC = "waiting";
export interface Waiting {
  /** The waiters (PeekParams.waiter) of the peeks that have not started. */
  waiters: string[];
}
