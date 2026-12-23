// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The rounds that remove the worktrees of merged pull requests without asking (src/web/auto-remove.ts): what keeps one.
import { act, render } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { MachineInfo, SessionInfo } from "@gasho/plugin-sdk";
import { answerCalls, callsOf, machine, NOW, scene, sdk, session } from "../../test/sdk.tsx";
import { useAutoRemove } from "../src/web/auto-remove.ts";
import type { MergedWorktree } from "../src/types.ts";

type ScheduledMessage = NonNullable<MachineInfo["scheduledMessages"]>[number];

const HOUR = 60 * 60_000;
const merged: MergedWorktree = { path: "/work/r-feat", repoDir: "/work/r", branch: "feat/7-x", repo: "o/r", number: 7, head: "a".repeat(40), seenAt: NOW - HOUR };
const idle = (over: Partial<SessionInfo> = {}) => session({ sessionId: "s7", cwd: "/work/r-feat", lastActivityAt: NOW - HOUR, ...over });
const message = (over: Partial<ScheduledMessage> = {}): ScheduledMessage => ({ id: "x", sessionId: "s7", text: "続けて", sendAt: NOW + HOUR, createdAt: NOW - HOUR, state: "waiting", ...over });

function Shown() {
  useAutoRemove("m1", "/work/app");
  return null;
}

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

/** A page that shows another worktree has its first round, with "removeMergedMinutes" 1: the folders it removed. */
async function round(over: Partial<MachineInfo>): Promise<string[]> {
  scene.settings = { removeMergedMinutes: 1 };
  scene.machines = [machine({ canRemoveWorktree: true, ...over })];
  answerCalls({
    read: { ok: true, data: { now: NOW, worktrees: [merged] } },
    write: (p: { action: string }) => ({ ok: true, data: p.action === "claim" ? { claimed: true } : { ok: true } }),
  });
  const page = render(<Shown />);
  await act(() => vi.advanceTimersByTimeAsync(10_000));
  page.unmount();
  expect(callsOf("read")).toEqual([{ op: "merged", shown: ["/work/app"] }]);
  const removed = sdk.removeWorktree.mock.calls.map(([w]) => w.path);
  // One it keeps is not claimed either.
  expect(callsOf("write")).toHaveLength(removed.length * 2);
  return removed;
}

it("removes one nobody used for the minutes set", async () => {
  expect(await round({ sessions: [idle()] })).toEqual(["/work/r-feat"]);
});

it("keeps one whose session goes on later by itself", async () => {
  expect(await round({ sessions: [idle({ awaiting: { for: "CI の終了", then: "結果を報告する", at: NOW - HOUR } })] })).toEqual([]);
});

it("keeps one while a message is to be sent to a session in it", async () => {
  expect(await round({ sessions: [idle()], scheduledMessages: [message({ id: "f", state: "failed" }), message()] })).toEqual([]);
});

it("removes one whose messages could not be sent, or go to a session elsewhere", async () => {
  const sessions = [idle(), session({ sessionId: "s1", cwd: "/work/app" })];
  expect(await round({ sessions, scheduledMessages: [message({ state: "failed", error: "x" }), message({ id: "y", sessionId: "s1" })] })).toEqual(["/work/r-feat"]);
});

it("says when each was last shown as it read it, and keeps one the working server refuses for being opened since", async () => {
  const second: MergedWorktree = { ...merged, path: "/work/r-second", branch: "feat/8-y", number: 8, seenAt: NOW - 2 * HOUR };
  scene.settings = { removeMergedMinutes: 1 };
  scene.machines = [machine({ canRemoveWorktree: true })];
  answerCalls({
    read: { ok: true, data: { now: NOW, worktrees: [merged, second] } },
    write: (p: { action: string; worktree: string }) => ({ ok: true, data: p.action === "claim" ? { claimed: p.worktree === merged.path } : { ok: true } }),
  });
  const page = render(<Shown />);
  await act(() => vi.advanceTimersByTimeAsync(10_000));
  page.unmount();
  expect(callsOf("write")).toEqual([
    { op: "auto-remove", worktree: merged.path, action: "claim", seenAt: merged.seenAt },
    { op: "auto-remove", worktree: merged.path, action: "removed" },
    { op: "auto-remove", worktree: second.path, action: "claim", seenAt: second.seenAt },
  ]);
  expect(sdk.removeWorktree.mock.calls.map(([w]) => w.path)).toEqual([merged.path]);
});
