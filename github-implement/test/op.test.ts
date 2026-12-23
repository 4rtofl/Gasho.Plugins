// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import { test } from "node:test";
import type { DaemonContext } from "@gasho/plugin-sdk/daemon";
import { dispatch, opsByName, type Op } from "../src/daemon/op.ts";
import comment from "../src/daemon/ops/comment.ts";
import linkIssue from "../src/daemon/ops/link-issue.ts";

test("an operation runs by its file's name, and one that writes only through the method that is logged", async () => {
  const ran: string[] = [];
  const op = (kind: Op["kind"], name: string): { default: Op } => ({ default: { kind, run: async (p) => (ran.push(`${name}:${String(p.n)}`), name) } });
  const ops = opsByName({ "./ops/items.ts": op("read", "items"), "./ops/auto-remove.ts": op("write", "auto-remove") });
  const ctx = {} as DaemonContext;
  assert.equal(await dispatch(ops, "read", { op: "items", n: 1 }, ctx), "items");
  assert.equal(await dispatch(ops, "write", { op: "auto-remove", n: 2 }, ctx), "auto-remove");
  // "auto-remove" changes only what the daemon part keeps (no ctx.github.write that would refuse): the kind check stops it.
  await assert.rejects(dispatch(ops, "read", { op: "auto-remove", n: 3 }, ctx));
  await assert.rejects(dispatch(ops, "read", { op: "missing" }, ctx));
  await assert.rejects(dispatch(ops, "read", {}, ctx));
  assert.deepEqual(ran, ["items:1", "auto-remove:2"]);
});

/** What a gh that ran for 30 seconds fails with: gasho-daemon stops it. */
const stopped = () => Promise.reject(Object.assign(new Error("Command failed: gh … (stopped (took too long or was aborted))\n"), { killed: true, stdout: "", stderr: "" }));
const failed = (stderr: string) => () => Promise.reject(Object.assign(new Error(`Command failed: gh … (exit code 1)\n${stderr}`), { killed: false, stdout: "", stderr }));
/** The message the screen gets when the operation `name` runs with these for ctx.github. */
const messageOf = async (name: string, params: Record<string, unknown>, github: { read?: () => Promise<unknown>; write?: () => Promise<unknown> }): Promise<string> => {
  const ops = opsByName({ "./ops/comment.ts": { default: comment }, "./ops/link-issue.ts": { default: linkIssue } });
  const ctx = { github, log: () => {} } as unknown as DaemonContext;
  try {
    await dispatch(ops, "write", { op: name, repo: "o/r", number: 12, ...params }, ctx);
  } catch (e) {
    return (e as Error).message;
  }
  throw new Error(`${name} did not fail`);
};

test("a change whose gh was stopped may have been made: its message says so, not that something could not be read", async () => {
  const message = await messageOf("comment", { kind: "issues", body: "LGTM" }, { write: stopped });
  assert.match(message, /GitHub で行われたか分かりません/);
  assert.doesNotMatch(message, /読み込めませんでした/);
});

test("a change that failed, or whose read before it was stopped, keeps its message: nothing was made", async () => {
  assert.equal(await messageOf("comment", { kind: "issues", body: "LGTM" }, { write: failed("HTTP 403: Forbidden") }), "GitHub での処理に失敗しました：HTTP 403: Forbidden");
  assert.equal(await messageOf("link-issue", { issue: 3, linked: true }, { read: stopped }), "GitHub からの応答が遅く、読み込めませんでした。");
});
