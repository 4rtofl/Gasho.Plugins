// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the background reads: the worktrees shown in the last day, those of them shown in the last hour (read every
// round), and the interval → { worktrees, recent, refreshSeconds }.
import { RECENT_MS } from "../background.ts";
import { current, refreshSeconds, SHOWN_WITHIN_MS } from "../core.ts";
import type { Op } from "../op.ts";

export default {
  kind: "read",
  async run() {
    const s = current();
    await s.load();
    const now = Date.now();
    return { worktrees: s.shownSince(now - SHOWN_WITHIN_MS).length, recent: s.shownSince(now - RECENT_MS).length, refreshSeconds: refreshSeconds() };
  },
} satisfies Op;
