// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import { test } from "node:test";
import type { GitHubItemDetail } from "../src/types.ts";
import { marksOf } from "../src/news.ts";

const item = (over: Partial<GitHubItemDetail>): GitHubItemDetail => ({ kind: "pulls", number: 1, title: "t", url: "https://github.com/o/r/pull/1", createdAt: "", updatedAt: "", labels: [], state: "open", assignees: [], body: "", ...over });
const comment = (createdAt: string) => ({ createdAt, body: "" });

test("the marks are the latest of each kind an item's screen showed, and none of a kind it has none of", () => {
  const comments = [comment("2026-11-15T10:00:00Z"), comment("2026-11-15T11:00:00Z"), comment("2026-11-15T10:30:00Z"), comment("")];
  assert.deepEqual(marksOf(item({ comments, reviews: [], checksFinishedAt: ["2026-11-15T10:20:00Z"] })), { comment: "2026-11-15T11:00:00Z", check: "2026-11-15T10:20:00Z" });
});
