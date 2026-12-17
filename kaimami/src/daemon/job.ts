// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// One peek, as each agent's way of forking (claude.ts, codex.ts, agy.ts) gets it from peek.ts.
import type { Spawn } from "./proc.ts";

/** What a peek leaves until it is cleaned up, kept in its folder (peek.json) for the sweep after a crash. */
export interface Leftovers {
  /** Claude Code's folder of the peek's folder in ~/.claude/projects/, with the link to the transcript. */
  claudeProject?: string;
  /** The conversation of agy's fork. */
  agyConversation?: string;
}

export interface Job {
  /** The parent session. */
  sessionId: string;
  /** The parent's folder. */
  cwd: string;
  /** The peek's own folder (ctx.dataDir/peeks/<id>/, its real path): the fork runs in it. */
  dir: string;
  prompt: string;
  /**
   * The model to ask with. Claude Code: the setting's, or undefined for the session's, read from its transcript. Codex
   * and Antigravity: the session's (SessionInfo.model), undefined to leave it to the fork.
   */
  model?: string;
  /** Aborted when the peek is stopped: the time is up, or nobody waits for it. */
  signal: AbortSignal;
  spawn: Spawn;
  /** Claude Code's folder (CLAUDE_CONFIG_DIR, else ~/.claude). */
  claudeDir: string;
  /** Records what is left to clean up, before it is made. */
  mark(leftovers: Leftovers): Promise<void>;
}

/** An id of a session or a conversation, as it goes into a path. */
export const ID = /^[0-9a-zA-Z_-]{1,128}$/;
