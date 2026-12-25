// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the merged section (sections/merged.tsx) needs to know before it offers removing a worktree, apart from Gasho:
// whether the screen is open in the worktree of the merged pull request's head branch, the sessions that end with it,
// and how to say why gasho-daemon would not remove it yet; and when a merged worktree is removed without asking
// (auto-remove.ts). Kept free of the SDK's functions, so the tests can run it.
import type { MachineInfo, SessionInfo, WorktreeInfo } from "@gasho/plugin-sdk";
import type { GitHubItemDetail, MergedWorktree, WorktreeItems } from "../../types.ts";

/** Why gasho-daemon did not remove a worktree (the SDK's WorktreeChanges). */
export interface Changes {
  /** Uncommitted changes, untracked files included. */
  uncommitted: number;
  /** Commits on no remote and in none of the commits passed as pushed. */
  unpushed: number;
}

export const trimSlash = (p: string): string => (p.length > 1 ? p.replace(/\/+$/, "") : p);

/**
 * Whether the merged section shows for this worktree: a merged pull request of the worktree's repository (`repo`, the
 * screen's: it shows other repositories' too), opened in a worktree that has its head branch checked out and is not its
 * repository's main worktree (which cannot be removed), and that the worktree's items (`items`, ops/items.ts) count
 * among its branch's pull requests: one merged before from a branch of the same name, or from a fork's, is not. Another
 * branch's worktree, the main one, or a folder outside a repository shows nothing.
 */
export function isMergedHeadWorktree(
  item: GitHubItemDetail,
  repo: string,
  worktree: Pick<WorktreeInfo, "path" | "branch" | "repo" | "github">,
  items: WorktreeItems | undefined,
): boolean {
  if (item.kind !== "pulls" || item.state !== "merged" || !item.head) return false;
  const own = worktree.github && `${worktree.github.owner}/${worktree.github.name}`;
  if (!own || own.toLowerCase() !== repo.toLowerCase()) return false;
  if (worktree.branch !== item.head || !worktree.repo) return false;
  if (!items?.pulls.some((p) => p.number === item.number)) return false;
  return trimSlash(worktree.path) !== trimSlash(worktree.repo);
}

/**
 * The sessions that end with the worktree, as Gasho's own dialog lists them: every session of the working server whose
 * folder is the worktree or inside it, those started outside Gasho too.
 */
export function sessionsIn(machine: Pick<MachineInfo, "sessions">, path: string): SessionInfo[] {
  const top = trimSlash(path);
  return machine.sessions.filter((s) => {
    const cwd = trimSlash(s.cwd);
    return cwd === top || cwd.startsWith(`${top}/`);
  });
}

/** A session as the dialog names it. */
export function sessionName(s: Pick<SessionInfo, "sessionId" | "name" | "title">): string {
  return s.name?.trim() || s.title?.trim() || s.sessionId.slice(0, 8);
}

/** Why it was not removed, in a sentence ("未コミットの変更が 2 件と、push していない commit が 1 件あります。"). */
export function changesText(c: Changes): string {
  const parts = [c.uncommitted > 0 && `未コミットの変更が ${c.uncommitted} 件`, c.unpushed > 0 && `push していない commit が ${c.unpushed} 件`].filter(Boolean);
  if (parts.length === 0) return "消すと失われる変更があります。";
  return `${parts.join("と、")}あります。`;
}

/** The commits gasho-daemon counts as pushed: the pull request's head, which GitHub keeps after a squash merge too. */
export function pushedOf(item: Pick<GitHubItemDetail, "headOid">): string[] | undefined {
  return item.headOid ? [item.headOid] : undefined;
}

type SessionTimes = Pick<SessionInfo, "status" | "lastActivityAt" | "startedAt" | "pendingInputs" | "background" | "awaiting">;

/**
 * At work, or waiting for an answer: also with inputs waiting to be sent, or work going on in the background, or when
 * it said it goes on later by itself (`gasho-daemon session wait`).
 */
const atWork = (s: SessionTimes): boolean =>
  s.status === "busy" || s.status === "waiting" || (s.pendingInputs ?? 0) > 0 || (s.background?.length ?? 0) > 0 || s.awaiting !== undefined;

/** Whether a message is to be sent to one of `sessions` at a time to come: one that could not be sent does not count. */
export function messageToCome(machine: Pick<MachineInfo, "scheduledMessages">, sessions: Pick<SessionInfo, "sessionId">[]): boolean {
  return (machine.scheduledMessages ?? []).some((m) => m.state === "waiting" && sessions.some((s) => s.sessionId === m.sessionId));
}

/**
 * Whether a merged worktree (the operation "merged") is removed now, without asking: no session in it (`sessions`,
 * sessionsIn) is at work, and nobody used it for `minutes`, at `now` (the working server's clock). Used is the latest of
 * its sessions' last activity and when Gasho last showed it. One that was not removed waits until it is used again.
 */
export function dueForRemoval(w: Pick<MergedWorktree, "seenAt" | "notRemoved">, sessions: SessionTimes[], minutes: number, now: number): boolean {
  if (!(minutes > 0) || sessions.some(atWork)) return false;
  const used = Math.max(w.seenAt, ...sessions.map((s) => s.lastActivityAt ?? s.startedAt ?? 0));
  if (w.notRemoved && w.notRemoved.at >= used) return false;
  return now - used >= minutes * 60_000;
}
