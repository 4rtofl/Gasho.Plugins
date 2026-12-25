// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import { test } from "node:test";
import { changesProblem, cleanable } from "../src/cleanup.ts";

test("changes: what would be lost with a worktree is named as why it was not removed", () => {
  assert.equal(changesProblem({ uncommitted: 2, unpushed: 0 }), "未コミットの変更（2 件）があるので、自動では片付けませんでした。");
  assert.equal(changesProblem({ uncommitted: 1, unpushed: 3 }), "未コミットの変更（1 件）と push していない commit（3 個）があるので、自動では片付けませんでした。");
});

test("cleanable: a merge takes a worktree of any name, a send-back only a review worktree, neither the primary checkout", () => {
  const named = { path: "/r/my-work", review: false };
  const review = { path: "/r/review-r-5", review: true };
  assert.equal(cleanable("merge", named, "/r/main"), true);
  assert.equal(cleanable("merge", review, "/r/main"), true);
  assert.equal(cleanable("sendBack", named, "/r/main"), false);
  assert.equal(cleanable("sendBack", review, "/r/main"), true);
  assert.equal(cleanable("merge", { path: "/r/main", review: false }, "/r/main"), false);
});
