// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the web part asks the daemon part's `place` (src/places.ts), and that it runs nothing of a board plugin itself.
import assert from "node:assert/strict";
import fs from "node:fs/promises";
import path from "node:path";
import { test } from "node:test";
import type { MachineInfo } from "@gasho/plugin-sdk";
import { asksFor } from "../src/places.ts";
import type { Board } from "../src/types.ts";

/** What the daemon part may get in one call, as JSON (RequestTarget.params of the SDK). */
const PARAMS_MAX = 64 * 1024;

const machine: MachineInfo = { id: "m1", name: "mac", connected: true, lastSeen: 0, sessions: [] };

test("a board with more cards than one call takes is asked for in several, each card once", () => {
  const worktrees = Array.from({ length: 400 }, (_, i) => ({ path: `/r/${"深いフォルダー".repeat(5)}/wt-${i}`, branch: `feat/${i}-${"x".repeat(80)}` }));
  const repo = (name: string, trees: typeof worktrees, plugin?: string) => ({ repo: `o/${name}`, primary: { path: `/r/${name}` }, worktrees: trees, prs: [], closed: [], ...(plugin ? { plugin } : {}) });
  const board: Board = { watched: [], repos: [repo("many", worktrees, "a"), repo("none", [], "b"), repo("plain", worktrees.slice(0, 1))], errors: [] };
  const asks = asksFor(machine, board, "v");
  assert.ok(asks.length > 1);
  for (const ask of asks) assert.ok(JSON.stringify(ask).length <= PARAMS_MAX);
  assert.deepEqual(asks.flatMap((a) => a.repos.filter((r) => r.path === "/r/many").flatMap((r) => r.cards.map((c) => c.path))), worktrees.map((w) => w.path));
  // A repository without cards is asked for too, for its headings; one without a board plugin is not.
  assert.deepEqual([...new Set(asks.flatMap((a) => a.repos.map((r) => r.path)))], ["/r/many", "/r/none"]);
});

test("the web part makes no module of what it gets: its files have no import(), eval, Function or address of a Blob", async () => {
  const web = path.join(import.meta.dirname, "../src/web");
  const files = (await fs.readdir(web, { recursive: true })).filter((f) => /\.tsx?$/.test(f));
  assert.ok(files.includes("board.tsx"));
  for (const f of files) assert.doesNotMatch(await fs.readFile(path.join(web, f), "utf8"), /\bimport\s*\(|\bimport\s*\/\*|\beval\s*\(|\bFunction\s*\(|createObjectURL/, f);
});
