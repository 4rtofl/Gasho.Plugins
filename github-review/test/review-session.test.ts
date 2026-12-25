// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import { test } from "node:test";
import { atRest } from "../src/review-session.ts";

test("at rest: idle with nothing waiting to be typed in", () => {
  assert.equal(atRest({ status: "idle" }), true);
  assert.equal(atRest({ status: "idle", pendingInputs: 0 }), true);
  assert.equal(atRest({ status: "idle", pendingInputs: 1 }), false);
  assert.equal(atRest({ status: "idle", background: [{ id: "t" }] }), false);
  assert.equal(atRest({ status: "idle", background: [] }), true);
  assert.equal(atRest({ status: "busy" }), false);
  assert.equal(atRest({ status: "waiting" }), false);
});
