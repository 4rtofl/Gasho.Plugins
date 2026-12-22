// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { beforeEach, test } from "node:test";
import { fakeContext, loadDaemon } from "../../test/daemon.ts";
import { HISTORY } from "../src/daemon/history.ts";
import { configure } from "../src/daemon/peek.ts";
import type { History, Peek } from "../src/types.ts";
import { claudeAnswer, fakeSpawn, listed, tempDir, until, type Played } from "./fake.ts";

delete process.env.GASHO_CLAUDE_BIN;
process.env.HOME = tempDir("home");

const daemon = await loadDaemon("kaimami");

let claude: string;
beforeEach(() => {
  claude = tempDir("claude");
  fs.mkdirSync(path.join(claude, "projects", "-work-app"), { recursive: true });
  for (const id of ["s1", "s2"]) {
    const reply = { type: "assistant", message: { model: "claude-opus-5-5", content: [{ type: "text", text: "…" }] } };
    fs.writeFileSync(path.join(claude, "projects", "-work-app", `${id}.jsonl`), `${JSON.stringify(reply)}\n`);
  }
});

/** A Claude Code whose forks answer "<session>: <question>" at once, or as `play` says. */
function answering(play?: (p: Played) => void) {
  const questionOf = (p: Played) => /利用者の質問: (.*)/.exec(p.args[p.args.indexOf("-p") + 1]!)?.[1] ?? "";
  const fake = fakeSpawn(
    play ??
      ((p) => {
        p.say(claudeAnswer(`${p.args[p.args.indexOf("--resume") + 1]}: ${questionOf(p)}`));
        p.exit(0);
      }),
  );
  configure({ spawn: fake.spawn, claudeDir: () => claude });
  return fake;
}

const contextOf = (dataDir: string, sessionId = "s1", settings?: Record<string, unknown>) =>
  fakeContext({ session: { cwd: "/work/app", sessionId }, dataDir, settings }).ctx;
const peek = (ctx: ReturnType<typeof contextOf>, params: object) => daemon.call("peek", params, ctx) as Promise<Peek>;
const history = (ctx: ReturnType<typeof contextOf>, params: object = {}) => daemon.call("history", params, ctx) as Promise<History>;
const answersOf = (dataDir: string) => path.join(dataDir, "answers");
const DAY = 24 * 60 * 60 * 1000;

test("keeps each peek that answered, by its session, and gives the session's back with history, the newest first", async () => {
  answering();
  const dataDir = tempDir("data");
  const s1 = contextOf(dataDir);
  const s2 = contextOf(dataDir, "s2");
  assert.deepEqual(await history(s1), { peeks: [] });

  const first = await peek(s1, { waiter: "w1" });
  const second = await peek(s1, { waiter: "w2", question: "なぜ" });
  const other = await peek(s2, { waiter: "w3", question: "別の" });
  assert.deepEqual(await history(s1), {
    peeks: [
      { question: "なぜ", answer: "s1: なぜ", at: second.at },
      { question: "", answer: "s1:", at: first.at },
    ],
  });
  // Another session's panel has that session's alone.
  assert.deepEqual(await history(s2), { peeks: [{ question: "別の", answer: "s2: 別の", at: other.at }] });
  // In the plugin's folder on the working server, a file a session.
  assert.deepEqual(listed(answersOf(dataDir)).sort(), ["s1.json", "s2.json"]);
});

test("a peek shared by two browsers is kept once", async () => {
  const { played } = answering(() => {});
  const dataDir = tempDir("data");
  const ctx = contextOf(dataDir);
  const both = [peek(ctx, { waiter: "w1" }), peek(ctx, { waiter: "w2" })];
  await until(() => played.length === 1, "the fork");
  played[0]!.say(claudeAnswer("いま: 実装中"));
  played[0]!.exit(0);
  await Promise.all(both);
  assert.equal((await history(ctx)).peeks.length, 1);
});

test("keeps no peek that could not peek, nor one that was stopped", async () => {
  let play: (p: Played) => void = () => {};
  const { spawn, played } = answering((p) => play(p));
  const dataDir = tempDir("data");
  const ctx = contextOf(dataDir, "s1", { timeoutSeconds: 10 });

  play = (p) => {
    p.complain("No conversation found with session ID: s1\n");
    p.exit(1);
  };
  await assert.rejects(peek(ctx, { waiter: "w1" }));
  // Longer than timeoutSeconds, with seconds of 1 ms.
  play = () => {};
  configure({ spawn, claudeDir: () => claude, second: 1 });
  await assert.rejects(peek(ctx, { waiter: "w2" }), /答えが返らなかった/);
  // Stopped with 止める, or by closing the panel.
  configure({ spawn, claudeDir: () => claude });
  const stopped = peek(contextOf(dataDir), { waiter: "w3" });
  await until(() => played.length === 3, "the third fork");
  await daemon.call("cancel", { waiter: "w3" }, ctx);
  await assert.rejects(stopped, { message: "覗くのを止めました。" });

  assert.deepEqual(await history(ctx), { peeks: [] });
  assert.deepEqual(listed(answersOf(dataDir)), []);
});

test(`keeps the newest ${HISTORY.max} peeks of a session`, async () => {
  assert.deepEqual(HISTORY, { max: 50, days: 30 });
  answering();
  const dataDir = tempDir("data");
  const ctx = contextOf(dataDir);
  for (let i = 1; i <= HISTORY.max + 2; i++) await peek(ctx, { waiter: `w${i}`, question: `q${i}` });
  const { peeks } = await history(ctx);
  assert.equal(peeks.length, HISTORY.max);
  assert.equal(peeks[0]!.question, `q${HISTORY.max + 2}`);
  assert.equal(peeks.at(-1)!.question, "q3");
});

test(`forgets the sessions not peeked at for ${HISTORY.days} days, when it starts and when it keeps a peek`, async () => {
  answering();
  const dataDir = tempDir("data");
  const ctx = contextOf(dataDir);
  await peek(ctx, { waiter: "w1" });
  await peek(contextOf(dataDir, "s2"), { waiter: "w2" });
  const file = (id: string) => path.join(answersOf(dataDir), `${id}.json`);
  const peekedAgo = (id: string, days: number) => {
    const t = new Date(Date.now() - days * DAY);
    fs.utimesSync(file(id), t, t);
  };

  // s1 was last peeked at 31 days ago, s2 29: gasho-daemon starts again.
  peekedAgo("s1", HISTORY.days + 1);
  peekedAgo("s2", HISTORY.days - 1);
  await daemon.start(ctx);
  assert.deepEqual(listed(answersOf(dataDir)), ["s2.json"]);
  assert.deepEqual(await history(ctx), { peeks: [] });

  // While it runs, keeping a peek of a session forgets the others gone stale meanwhile.
  peekedAgo("s2", HISTORY.days + 1);
  await peek(ctx, { waiter: "w3" });
  assert.deepEqual(listed(answersOf(dataDir)), ["s1.json"]);
});

test("history gives the saved peeks of the session of the call only", async () => {
  const dataDir = tempDir("data");
  await assert.rejects(daemon.call("history", {}, fakeContext({ dataDir }).ctx), { message: "セッションが見つかりません。" });
  await assert.rejects(history(contextOf(dataDir, "../s1")), { message: "セッションの ID が正しくありません。" });
  // A file that is not of its shape gives nothing rather than fail.
  fs.mkdirSync(answersOf(dataDir), { recursive: true });
  fs.writeFileSync(path.join(answersOf(dataDir), "s1.json"), "{");
  assert.deepEqual(await history(contextOf(dataDir)), { peeks: [] });
});

test("gives the peeks kept under the session's earlier ids too (/clear, /resume), the newest first, and keeps new ones under its id", async () => {
  answering();
  const dataDir = tempDir("data");
  const before = await peek(contextOf(dataDir, "s1"), { waiter: "w1", question: "前" });
  // After /clear, the same session goes on as s2, with s1 in SessionInfo.previousSessionIds.
  const now = contextOf(dataDir, "s2");
  const after = await peek(now, { waiter: "w2", question: "後" });
  assert.deepEqual(await history(now, { previousSessionIds: ["s1"] }), {
    peeks: [
      { question: "後", answer: "s2: 後", at: after.at },
      { question: "前", answer: "s1: 前", at: before.at },
    ],
  });
  assert.deepEqual(listed(answersOf(dataDir)).sort(), ["s1.json", "s2.json"]);
  // Without the earlier ids, the session's own.
  assert.equal((await history(now)).peeks.length, 1);
});

test("reads no earlier id that is not of the shape of an id, and keeps the newest of all the ids within the limit", async () => {
  const dataDir = tempDir("data");
  const write = (file: string, peeks: object[]) => {
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, JSON.stringify({ peeks }));
  };
  const saved = (q: string, at: number) => ({ question: q, answer: q, at });
  write(path.join(dataDir, "x.json"), [saved("外", 5)]);
  write(path.join(answersOf(dataDir), "s1.json"), Array.from({ length: HISTORY.max }, (_, i) => saved(`前${i}`, 2 * i)));
  write(path.join(answersOf(dataDir), "s2.json"), [saved("今", 1)]);
  const { peeks } = await history(contextOf(dataDir, "s2"), { previousSessionIds: ["../x", "s1", 7, "s1"] });
  assert.equal(peeks.length, HISTORY.max);
  assert.ok(!peeks.some((p) => p.question === "外"));
  assert.deepEqual(peeks.slice(0, 2).map((p) => p.question), [`前${HISTORY.max - 1}`, `前${HISTORY.max - 2}`]);
  // The oldest of all 51 goes: 前0 (at 0); 今 (at 1) stays.
  assert.ok(!peeks.some((p) => p.question === "前0"));
  assert.equal(peeks.at(-1)?.question, "今");
  await assert.rejects(history(contextOf(dataDir, "s2"), { previousSessionIds: "s1" }), { message: "セッションの前の ID が正しくありません。" });
});
