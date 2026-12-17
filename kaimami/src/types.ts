// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the web part and the daemon part of KAIMAMI say to each other.

/** The agents whose sessions can be forked, and so peeked at (SessionInfo.agent; absent means Claude Code). */
export const AGENTS = ["claude", "codex", "antigravity"] as const;
export type PeekAgent = (typeof AGENTS)[number];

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
