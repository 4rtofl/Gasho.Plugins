// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import { test } from "node:test";
import { numberFrom } from "../src/number.ts";
import { leftAfter, withDraft } from "../src/web/ui/input.ts";

test("a number is taken from 17, #17, or a URL of the same repository only", () => {
  assert.equal(numberFrom(" #17 ", "4rtofl/Gasho"), 17);
  assert.equal(numberFrom("https://github.com/4rtofl/Gasho/pull/36/files", "4rtofl/Gasho"), 36);
  assert.equal(numberFrom("http://github.com/4rtofl/Gasho/issues/3", "4rtofl/Gasho"), 3);
  assert.equal(numberFrom("https://github.com/4rtofl/GashoPlugins/issues/4", "4rtofl/Gasho"), undefined);
  assert.equal(numberFrom("abc", "4rtofl/Gasho"), undefined);
});

test("a number typed in full-width (a Japanese input method) is the same number", () => {
  assert.equal(numberFrom("１７", "4rtofl/Gasho"), 17);
  assert.equal(numberFrom("＃１７", "4rtofl/Gasho"), 17);
  assert.equal(numberFrom("　#17　", "4rtofl/Gasho"), 17);
  assert.equal(numberFrom("１７の件", "4rtofl/Gasho"), undefined);
});

test("what was typed while a comment was being sent stays, and only that", () => {
  assert.equal(leftAfter("LGTM", "LGTM"), "");
  assert.equal(leftAfter("LGTM\n\n追記です", "LGTM"), "追記です");
  // Changed inside what was sent: all of it stays, to be looked at again.
  assert.equal(leftAfter("LGTM!", "LGTM?"), "LGTM!");
});

test("a draft is kept for the number it is typed for, beside those of the other numbers", () => {
  const typed = withDraft<string>(undefined, "issues#1", "comment", "LGTM");
  assert.deepEqual(typed, { "issues#1": { comment: "LGTM" } });
  assert.deepEqual(withDraft<string>(typed, "issues#1", "comment", (d) => `${d}!`), { "issues#1": { comment: "LGTM!" } });
  // A link of #1 opened #2, and something is typed there: #1's stays, to show when #1 is opened again.
  const both = withDraft<string>(typed, "issues#2", "title", "#2 の題");
  assert.deepEqual(both, { "issues#1": { comment: "LGTM" }, "issues#2": { title: "#2 の題" } });
  // #1's comment was sent, and the worktree's screen shows #2 when it ends: only #1's goes.
  assert.deepEqual(withDraft<string>(both, "issues#1", "comment", () => undefined), { "issues#2": { title: "#2 の題" } });
  assert.equal(withDraft<string>(undefined, "issues#1", "comment", () => undefined), undefined);
});
