// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import { test } from "node:test";
import { bodyEditParams } from "../src/edit-was.ts";

test("the screen's edit of a body of 60,000 characters fits in the params of a call (the Gasho server takes 64 KB of JSON)", () => {
  const body = Array.from({ length: 1600 }, (_, i) => `${"本文".repeat(19)}${i % 10}`).join("\n").slice(0, 60_000);
  const params = { op: "edit", repo: "4rtofl/GashoPlugins", kind: "pulls", number: 144, ...bodyEditParams(`${body}足す`, body) };
  assert.ok(JSON.stringify(params).length <= 64 * 1024);
});
