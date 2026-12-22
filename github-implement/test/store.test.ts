// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import type { DaemonContext } from "@gasho/plugin-sdk/daemon";
import { begin, current, end } from "../src/daemon/core.ts";
import itemsOp from "../src/daemon/ops/items.ts";
import newsOp from "../src/daemon/ops/news.ts";
import { SeenStore } from "../src/daemon/seen.ts";
import { Store } from "../src/daemon/store.ts";
import type { WorktreeItems } from "../src/types.ts";

test("a file of what is kept that is broken starts empty, says so in the log, and is written over", async () => {
  const dir = await fs.mkdtemp(path.join(os.tmpdir(), "implement-store-"));
  try {
    for (const broken of ["", '{"worktrees": {"/w": {"repo"', "null", '"text"', '{"worktrees": null, "items": 3}']) {
      const logged: unknown[][] = [];
      const log = (...args: unknown[]) => void logged.push(args);
      const kept = path.join(dir, "worktrees.json");
      await fs.writeFile(kept, broken);
      const store = new Store(kept, log);
      await store.seen("/w", "o/r", "feat/7", 1000);
      assert.equal(store.get("/w")?.branch, "feat/7");
      assert.deepEqual(Object.keys((JSON.parse(await fs.readFile(kept, "utf8")) as { worktrees: object }).worktrees), ["/w"]);

      const seenFile = path.join(dir, "seen.json");
      await fs.writeFile(seenFile, broken);
      const seen = new SeenStore(seenFile, log);
      assert.equal(await seen.get("o/r#7"), undefined);
      await seen.mark("o/r#7", { comment: "2026-11-18T00:00:00Z" }, 1000);
      assert.deepEqual(await new SeenStore(seenFile, log).get("o/r#7"), { comment: "2026-11-18T00:00:00Z" });

      // What is not JSON is told; JSON of another shape is just nothing kept.
      const json = broken === "null" || broken.startsWith('"') || broken.startsWith('{"worktrees": null');
      assert.equal(logged.length, json ? 0 : 2, broken);
    }
    // A file written when numbers were added to a worktree by hand keeps its worktrees, and the next write leaves them out.
    await fs.writeFile(path.join(dir, "old.json"), JSON.stringify({ worktrees: { "/w": { repo: "o/r", branch: "feat/7", added: [8], seenAt: 5 } } }));
    const old = new Store(path.join(dir, "old.json"), () => undefined);
    await old.load();
    assert.deepEqual(old.get("/w"), { repo: "o/r", branch: "feat/7", seenAt: 5 });
    // No file yet is nothing to tell.
    const logged: unknown[] = [];
    await new Store(path.join(dir, "none.json"), (...a) => void logged.push(a)).load();
    assert.equal(logged.length, 0);
  } finally {
    await fs.rm(dir, { recursive: true, force: true });
  }
});

test("why a worktree was not removed stays while it has the same branch, and goes with it", async () => {
  const dir = await fs.mkdtemp(path.join(os.tmpdir(), "implement-store-"));
  try {
    const file = path.join(dir, "worktrees.json");
    const store = new Store(file, () => undefined);
    await store.seen("/w", "o/r", "feat/7", 1000, "/r");
    await store.notRemoved("/w", "未コミットの変更が 1 件あります。", 2000);
    // Shown again, without the repository's folder: what was kept of it stays, and the file has it all.
    await store.seen("/w", "o/r", "feat/7", 3000);
    const reread = new Store(file, () => undefined);
    await reread.load();
    assert.equal(reread.get("/w")?.repoDir, "/r");
    assert.deepEqual(reread.get("/w")?.notRemoved, { problem: "未コミットの変更が 1 件あります。", at: 2000 });
    await store.seen("/w", "o/r", "other", 4000);
    assert.equal(store.get("/w")?.notRemoved, undefined);
    await store.forget("/w");
    assert.equal(store.get("/w"), undefined);
  } finally {
    await fs.rm(dir, { recursive: true, force: true });
  }
});

test("when a page last showed a worktree is written down every 10 minutes, so that a restart does not take it back further", async () => {
  const dir = await fs.mkdtemp(path.join(os.tmpdir(), "implement-store-"));
  const minute = 60_000;
  try {
    const file = path.join(dir, "worktrees.json");
    const store = new Store(file, () => undefined);
    const start = 1_800_000_000_000;
    await store.seen("/w", "o/r", "feat/7", start);
    for (let m = 1; m <= 25; m++) await store.touch("/w", start + m * minute);
    const reread = new Store(file, () => undefined);
    await reread.load();
    // Not on every look: at 10 and 20 minutes.
    assert.equal(reread.get("/w")?.seenAt, start + 20 * minute);
  } finally {
    await fs.rm(dir, { recursive: true, force: true });
  }
});

test("what GitHub gave is shown also when nothing can be written, which the log says", async () => {
  const dir = await fs.mkdtemp(path.join(os.tmpdir(), "implement-store-"));
  try {
    // A file where the plugin's folder should be: every write in it fails.
    const dataDir = path.join(dir, "data");
    await fs.writeFile(dataDir, "");
    const logged: string[] = [];
    const log = (...args: unknown[]) => void logged.push(String(args[0]));
    const failures = () => logged.splice(0).filter((l) => l.startsWith("could not write")).length;
    const issue = { number: 7, title: "t", state: "OPEN", url: "https://github.com/o/full/issues/7" };
    const ctx = {
      dataDir,
      folders: () => [],
      github: {
        read: async (args: string[]) => ({ stdout: JSON.stringify(args[0] === "api" ? { data: { repository: { n7: { __typename: "Issue", ...issue } } } } : issue), stderr: "" }),
      },
      log,
    } as unknown as DaemonContext;
    begin(dataDir, {}, log);
    const items = (await itemsOp.run({ repo: "o/full", branch: "feat/7-x", worktree: "/w" }, ctx)) as WorktreeItems;
    assert.equal(items.named?.number, 7);
    assert.equal(failures(), 1);
    assert.deepEqual(await newsOp.run({ repo: "o/full", items: [{ kind: "issues", number: 7 }] }, ctx), {});
    assert.equal(failures(), 1);
    await current().touch("/w", Date.now() + 60_000);
    assert.equal(failures(), 1);
  } finally {
    end();
    await fs.rm(dir, { recursive: true, force: true });
  }
});
