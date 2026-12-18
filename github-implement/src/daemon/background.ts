// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// A round of the background reads: the worktrees Gasho showed in the last hour every round, the others of the last day
// only once KEEP_MAX_SECONDS have passed since the background last read them, so that the ones not opened for a while
// take less of GitHub's hourly limit. When the background last read each worktree is kept only here, in memory: a
// worktree opened again is read by its tab (ops/items.ts) as before, whatever this read.
import { current, KEEP_MAX_SECONDS, readAgain, SHOWN_WITHIN_MS, type Ctx } from "./core.ts";

/** Worktrees shown within this are read every round; the others shown in the last day every KEEP_MAX_SECONDS. */
export const RECENT_MS = 60 * 60_000;

/** When a round last read the worktree again (ms since the epoch), by its folder. */
const readAt = new Map<string, number>();

/** Whether a round at `now` reads again a worktree shown at `seenAt`, which the background last read at `last`. */
export function dueAgain(seenAt: number, last: number | undefined, now: number): boolean {
  return now - seenAt <= RECENT_MS || last === undefined || now - last >= KEEP_MAX_SECONDS * 1000;
}

/** Reads again the worktrees due, one after another. A worktree is counted read at the round's start. */
export async function round(ctx: Ctx, stopped: () => boolean): Promise<void> {
  const s = current();
  await s.load();
  const now = Date.now();
  const shown = s.shownSince(now - SHOWN_WITHIN_MS);
  const keys = new Set(shown.map(([key]) => key));
  for (const key of readAt.keys()) if (!keys.has(key)) readAt.delete(key);
  for (const [key, w] of shown) {
    if (stopped()) return;
    if (!dueAgain(w.seenAt, readAt.get(key), now)) continue;
    readAt.set(key, now);
    await readAgain(ctx, w, stopped);
  }
}

/** Nothing read in the background is remembered: the next round reads every worktree of the last day. */
export function forgetRounds(): void {
  readAt.clear();
}
