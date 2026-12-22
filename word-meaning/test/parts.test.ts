// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import path from "node:path";
import { test } from "node:test";
import { cargoRuns } from "../../scripts/component.ts";

const ROOT = path.resolve(import.meta.dirname, "..", "..");

test("cargo runs test word-meaning's daemon part and app part, each alone", () => {
  const runs = cargoRuns(ROOT, "test", []);
  assert.deepEqual(
    runs.filter((r) => r[2] === "gasho-plugin-word-meaning"),
    [
      ["test", "-p", "gasho-plugin-word-meaning", "--no-default-features", "--features", "daemon"],
      ["test", "-p", "gasho-plugin-word-meaning", "--no-default-features", "--features", "app"],
    ],
  );
  assert.deepEqual(
    runs.filter((r) => r[2] === "gasho-plugin").map((r) => r[4]),
    ["daemon", "hub", "app"],
  );
});
