// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Removing the session a review was sent to, once it has posted the result. The page says which session it sent the
// review to; the daemon part keeps that (daemon/session_removals.rs) and tells, with each list, the sessions whose
// review is posted. Once such a session is at rest, the page removes it (useRemoveSession). Its worktree stays, and so
// does its conversation on the working server. Only the session the review was sent to goes: on my own pull request, the
// session that made the changes shares the worktree.

/** A session that has ended its turn, with nothing waiting to be typed into it and no work running in the background. */
export const atRest = (s: { status: string; pendingInputs?: number; background?: readonly unknown[] }): boolean =>
  s.status === "idle" && (s.pendingInputs ?? 0) === 0 && (s.background?.length ?? 0) === 0;
