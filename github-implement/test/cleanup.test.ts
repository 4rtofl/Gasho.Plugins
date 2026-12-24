// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import { test } from "node:test";
import type { SessionInfo } from "@gasho/plugin-sdk";
import { changesText, dueForRemoval, isMergedHeadWorktree, pushedOf, sessionName, sessionsIn } from "../src/web/item/cleanup.ts";
import type { GitHubItemDetail, WorktreeItems } from "../src/types.ts";

const pull = (over: Partial<GitHubItemDetail> = {}): GitHubItemDetail => ({
  kind: "pulls",
  number: 7,
  title: "t",
  url: "https://github.com/o/r/pull/7",
  createdAt: "",
  updatedAt: "",
  labels: [],
  state: "merged",
  assignees: [],
  body: "",
  head: "feat/7",
  base: "main",
  ...over,
});

const tree = { path: "/home/u/r-feat", branch: "feat/7", repo: "/home/u/r", github: { owner: "o", name: "r", url: "https://github.com/o/r" } };
const items: WorktreeItems = { pulls: [{ kind: "pulls", number: 7, title: "t", state: "merged", url: "https://github.com/o/r/pull/7" }], at: 0 };

test("only a merged pull request opened in its head branch's worktree, not the main one, offers the removal", () => {
  assert.equal(isMergedHeadWorktree(pull(), "o/r", tree, items), true);
  assert.equal(isMergedHeadWorktree(pull(), "o/r", { ...tree, path: "/home/u/r-feat/" }, items), true);
  assert.equal(isMergedHeadWorktree(pull({ state: "open" }), "o/r", tree, items), false);
  assert.equal(isMergedHeadWorktree(pull({ state: "closed" }), "o/r", tree, items), false);
  assert.equal(isMergedHeadWorktree(pull({ kind: "issues" }), "o/r", tree, items), false);
  assert.equal(isMergedHeadWorktree(pull(), "o/r", { ...tree, branch: "other" }, items), false);
  assert.equal(isMergedHeadWorktree(pull(), "o/r", { ...tree, branch: undefined }, items), false);
  // The repository's main worktree, even with the head branch checked out, and a folder outside a repository.
  assert.equal(isMergedHeadWorktree(pull(), "o/r", { ...tree, path: "/home/u/r" }, items), false);
  assert.equal(isMergedHeadWorktree(pull(), "o/r", { ...tree, path: "/home/u/r/", repo: "/home/u/r" }, items), false);
  assert.equal(isMergedHeadWorktree(pull(), "o/r", { ...tree, repo: undefined }, items), false);
  assert.equal(isMergedHeadWorktree(pull({ head: undefined }), "o/r", tree, items), false);
  // One merged before from a branch of the same name, or from a fork's: the worktree's items do not count it. Nor
  // before they are read.
  assert.equal(isMergedHeadWorktree(pull(), "o/r", tree, { ...items, pulls: [] }), false);
  assert.equal(isMergedHeadWorktree(pull(), "o/r", tree, undefined), false);
  // Another repository's pull request of the same number and head branch, opened by its ref (item/open.ts); the name of
  // the worktree's own in another case is the same repository.
  assert.equal(isMergedHeadWorktree(pull({ url: "https://github.com/o/other/pull/7" }), "o/other", tree, items), false);
  assert.equal(isMergedHeadWorktree(pull(), "O/R", tree, items), true);
  assert.equal(isMergedHeadWorktree(pull(), "o/r", { ...tree, github: undefined }, items), false);
});

test("the sessions that end are those in the worktree's folder or below it", () => {
  const s = (sessionId: string, cwd: string, name?: string) => ({ sessionId, cwd, ...(name ? { name } : {}) }) as SessionInfo;
  const sessions = [s("a", "/home/u/r-feat"), s("b", "/home/u/r-feat/sub"), s("c", "/home/u/r-feat2"), s("d", "/home/u/r")];
  assert.deepEqual(
    sessionsIn({ sessions }, "/home/u/r-feat").map((x) => x.sessionId),
    ["a", "b"],
  );
  assert.equal(sessionName({ sessionId: "0123456789", name: " 実装 " }), "実装");
  assert.equal(sessionName({ sessionId: "0123456789", title: "Fix" }), "Fix");
  assert.equal(sessionName({ sessionId: "0123456789" }), "01234567");
});

test("the refusal says how many changes would be lost", () => {
  assert.equal(changesText({ uncommitted: 2, unpushed: 0 }), "未コミットの変更が 2 件あります。");
  assert.equal(changesText({ uncommitted: 0, unpushed: 1 }), "push していない commit が 1 件あります。");
  assert.equal(changesText({ uncommitted: 3, unpushed: 4 }), "未コミットの変更が 3 件と、push していない commit が 4 件あります。");
});

test("the head commit goes as pushed when GitHub gave it", () => {
  assert.deepEqual(pushedOf({ headOid: "a".repeat(40) }), ["a".repeat(40)]);
  assert.equal(pushedOf({}), undefined);
});

test("a merged worktree is removed without asking once nobody used it for the minutes set, and no session in it is at work", () => {
  const min = 60_000;
  const w = { seenAt: 0 };
  const idle = (lastActivityAt?: number, over: Partial<SessionInfo> = {}) => ({ status: "idle", ...(lastActivityAt === undefined ? {} : { lastActivityAt }), ...over }) as SessionInfo;
  assert.equal(dueForRemoval(w, [], 30, 30 * min), true);
  assert.equal(dueForRemoval(w, [], 30, 30 * min - 1), false);
  // 0 turns it off.
  assert.equal(dueForRemoval(w, [], 0, 999 * min), false);
  // Used is the latest of the sessions' activity (or start) and when Gasho showed it.
  assert.equal(dueForRemoval(w, [idle(10 * min), idle(2 * min)], 30, 39 * min), false);
  assert.equal(dueForRemoval(w, [idle(10 * min), idle(2 * min)], 30, 40 * min), true);
  assert.equal(dueForRemoval(w, [idle(undefined, { startedAt: 10 * min })], 30, 39 * min), false);
  assert.equal(dueForRemoval({ seenAt: 10 * min }, [idle(0)], 30, 39 * min), false);
  // A session at work or waiting for an answer keeps it, however long ago it was used.
  for (const over of [{ status: "busy" }, { status: "waiting" }, { pendingInputs: 1 }, { background: [{}] }] as Partial<SessionInfo>[]) {
    assert.equal(dueForRemoval(w, [idle(0), idle(0, over)], 30, 999 * min), false, JSON.stringify(over));
  }
  // One that was not removed is tried again only once it is used after that.
  const refused = { seenAt: 0, notRemoved: { problem: "未コミットの変更が 1 件あります。", at: 5 * min } };
  assert.equal(dueForRemoval(refused, [idle(4 * min)], 30, 999 * min), false);
  assert.equal(dueForRemoval(refused, [idle(6 * min)], 30, 36 * min), true);
});

test("a merged worktree whose session said it goes on later by itself is not removed, however long ago it was used", () => {
  const min = 60_000;
  // `gasho-daemon session wait --for "CI の終了" --then "結果を報告する"`, and the turn ended.
  const waits = { status: "idle", lastActivityAt: 0, awaiting: { for: "CI の終了", then: "結果を報告する", at: 0 } } as SessionInfo;
  assert.equal(dueForRemoval({ seenAt: 0 }, [waits], 1, 999 * min), false);
  // It went on, and its turn ended without waiting for more.
  const done: SessionInfo = { ...waits, awaiting: undefined };
  assert.equal(dueForRemoval({ seenAt: 0 }, [done], 1, 999 * min), true);
});
