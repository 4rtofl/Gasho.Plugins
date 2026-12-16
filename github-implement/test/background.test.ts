// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The rounds of the background reads (src/daemon/background.ts): the worktrees shown in the last hour every round, the
// others of the last day every KEEP_MAX_SECONDS, while the tabs read as before.
import assert from "node:assert/strict";
import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { test, type TestContext } from "node:test";
import type { DaemonContext, GitHubReadOptions } from "@gasho/plugin-sdk/daemon";
import { forgetRounds, round } from "../src/daemon/background.ts";
import { begin, current, end, keepSeconds } from "../src/daemon/core.ts";
import itemsOp from "../src/daemon/ops/items.ts";
import status from "../src/daemon/ops/status.ts";

const START = 1_800_000_000_000;
const MINUTE = 60_000;
const HOUR = 60 * MINUTE;

/** A working server whose gh reads every worktree's items without an issue or a pull request, counting the reads by repository. */
async function server(t: TestContext) {
  t.mock.timers.enable({ apis: ["Date"], now: START });
  const dir = await fs.mkdtemp(path.join(os.tmpdir(), "gi-background-"));
  const reads: { repo: string; maxAge: number | undefined }[] = [];
  const ctx = {
    github: {
      read: async (args: string[], o: GitHubReadOptions = {}) => {
        assert.equal(args[0], "api");
        reads.push({ repo: o.repo ?? "", maxAge: o.maxAgeSeconds });
        return { stdout: JSON.stringify({ data: { repository: { __typename: "Repository" } } }), stderr: "" };
      },
    },
    log: () => undefined,
  } as unknown as DaemonContext;
  forgetRounds();
  begin(dir, { refreshSeconds: 60 }, () => undefined);
  t.after(async () => {
    end();
    await fs.rm(dir, { recursive: true, force: true });
  });
  /** Gasho showed the worktree of o/<name> `ago` ms ago. */
  const shown = (name: string, ago: number) => current().seen(`/w/${name}`, `o/${name}`, undefined, START - ago);
  const readOf = (name: string) => reads.filter((r) => r.repo === `o/${name}`).length;
  /** A round `at` ms after START. */
  const roundAt = async (at: number) => {
    t.mock.timers.setTime(START + at);
    await round(ctx, () => false);
  };
  return { ctx, reads, shown, readOf, roundAt };
}

test("a worktree shown 2 hours ago is read again only once 600 seconds passed since the background last read it", async (t) => {
  const { shown, readOf, roundAt } = await server(t);
  await shown("old", 2 * HOUR);
  await roundAt(0);
  assert.equal(readOf("old"), 1);
  for (let m = 1; m < 10; m++) await roundAt(m * MINUTE);
  assert.equal(readOf("old"), 1);
  await roundAt(10 * MINUTE);
  assert.equal(readOf("old"), 2);
  await roundAt(11 * MINUTE);
  assert.equal(readOf("old"), 2);
});

test("a worktree shown in the last hour is read again every round", async (t) => {
  const { shown, readOf, roundAt } = await server(t);
  await shown("new", 59 * MINUTE);
  await shown("now", 0);
  await roundAt(0);
  assert.deepEqual([readOf("new"), readOf("now")], [1, 1]);
  // Shown 59 minutes before START: 60 minutes old at the next round, still the last hour.
  await roundAt(MINUTE);
  assert.deepEqual([readOf("new"), readOf("now")], [2, 2]);
  for (let m = 2; m < 30; m++) await roundAt(m * MINUTE);
  // "new" left the last hour after the round at 1 minute: read 10 and 20 minutes after it.
  assert.deepEqual([readOf("new"), readOf("now")], [4, 30]);
});

test("26 worktrees of the last day, 3 of them of the last hour, are read at most 318 times an hour in the background", async (t) => {
  const { reads, shown, roundAt } = await server(t);
  for (let i = 0; i < 3; i++) await shown(`recent${i}`, 0);
  for (let i = 0; i < 23; i++) await shown(`older${i}`, 2 * HOUR + i * 30 * MINUTE);
  // A round every 60 seconds, for an hour: the worktrees shown at START stay in the last hour.
  for (let m = 0; m < 60; m++) await roundAt(m * MINUTE);
  assert.equal(reads.length, 3 * 60 + 23 * 6);
  assert.ok(reads.length <= 318);
});

test("the tab of a worktree the background has not read for a while reads its items as before, and it is read every round again", async (t) => {
  const { ctx, reads, shown, readOf, roundAt } = await server(t);
  await shown("old", 3 * HOUR);
  await roundAt(0);
  await roundAt(MINUTE);
  assert.equal(readOf("old"), 1);
  reads.length = 0;
  t.mock.timers.setTime(START + 2 * MINUTE);
  await itemsOp.run({ repo: "o/old", worktree: "/w/old" }, ctx);
  assert.deepEqual(reads, [{ repo: "o/old", maxAge: keepSeconds() }]);
  assert.equal(keepSeconds(), 55);
  // Opened now: in the last hour.
  await roundAt(3 * MINUTE);
  assert.equal(readOf("old"), 2);
});

test("the status tells the worktrees of the last hour from the others of the last day", async (t) => {
  const { shown } = await server(t);
  await shown("a", 0);
  await shown("b", 30 * MINUTE);
  await shown("c", 2 * HOUR);
  await shown("d", 25 * HOUR);
  assert.deepEqual(await status.run(), { worktrees: 3, recent: 2, refreshSeconds: 60 });
});
