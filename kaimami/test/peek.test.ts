// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { beforeEach, mock, test } from "node:test";
import { fakeContext, loadDaemon } from "../../test/daemon.ts";
import { projectFolder } from "../src/daemon/claude.ts";
import { configure, LIMITS } from "../src/daemon/peek.ts";
import type { Spawn } from "../src/daemon/proc.ts";
import { CHARS, promptOf } from "../src/daemon/prompt.ts";
import type { Peek } from "../src/types.ts";
import { claudeAnswer, fakeSpawn, listed, soon, tempDir, until, type Played } from "./fake.ts";

// The agents' commands by their names, and agy's folder in a home of the test's.
delete process.env.GASHO_CLAUDE_BIN;
delete process.env.GASHO_CODEX_BIN;
delete process.env.GASHO_AGY_BIN;
const home = tempDir("home");
process.env.HOME = home;
const agyBrain = path.join(home, ".gemini", "antigravity-cli", "brain");

const daemon = await loadDaemon("kaimami");

const PARENT_LINES = [
  JSON.stringify({ type: "user", message: { role: "user", content: "ベンチを作って" } }),
  JSON.stringify({ type: "assistant", message: { model: "claude-opus-5-5", content: [{ type: "tool_use", id: "t1", name: "Bash", input: { command: "sleep 25" } }] } }),
  JSON.stringify({ type: "assistant", message: { model: "<synthetic>", content: [{ type: "text", text: "…" }] } }),
].join("\n");

let claude: string;
beforeEach(() => {
  claude = tempDir("claude");
  for (const id of ["s1", "s2"]) {
    fs.mkdirSync(path.join(claude, "projects", "-work-app"), { recursive: true });
    fs.writeFileSync(path.join(claude, "projects", "-work-app", `${id}.jsonl`), `${PARENT_LINES}\n`);
  }
  agents();
});

/**
 * Plays the agents with `spawn`. `second`: the ms of a second of the setting timeoutSeconds, shorter only to run out of
 * time, which a slow machine would otherwise do in the other tests.
 */
const agents = (spawn?: Spawn, second = 1000) => configure({ ...(spawn ? { spawn } : {}), claudeDir: () => claude, second });

const promptIn = (p: Played) => p.args[p.args.indexOf("-p") + 1]!;
const after = (p: Played, flag: string) => p.args[p.args.indexOf(flag) + 1];
const peeksOf = (dataDir: string) => path.join(dataDir, "peeks");
/** A context of the session s1 (or `sessionId`) in /work/app, of `agent`. */
const contextOf = (o: { sessionId?: string; agent?: string; settings?: Record<string, unknown>; dataDir?: string } = {}) => {
  const fake = fakeContext({ session: { cwd: "/work/app", sessionId: o.sessionId ?? "s1" }, settings: o.settings, dataDir: o.dataDir });
  if (o.agent) (fake.ctx.session as { agent?: string }).agent = o.agent;
  return fake;
};
const peek = (ctx: ReturnType<typeof contextOf>["ctx"], params: object) => daemon.call("peek", params, ctx) as Promise<Peek>;

test("the built-in prompt says a tool call without its result still runs, leaves out the peek's folder and empty items, fits maxChars, and ends with the question", () => {
  const plain = promptOf("", 600);
  assert.match(plain, /結果がまだ返っていないツール呼び出しは、例外なく、いま実行中である/);
  assert.match(plain, /「中断された」「結果が不明」「推測」とは書かず、「いま」の項目に、その呼び出し（コマンド）を実行中と書く/);
  // Claude Code gives the copy's call a result of its own ("session ended"): the call still runs.
  assert.match(plain, /結果が「session ended」「中断」などと返っていても、それは覗くための写しの都合で、実際には実行中である。そのことは書かない/);
  // The fork runs in the peek's own folder, which is not the session's news.
  assert.match(plain, /覗くための一時のフォルダーである。そのことは書かない/);
  // No item that says there is nothing.
  assert.match(plain, /あてはまることが無い項目は、項目ごと書かない（「特にありません」「なし」とも書かない）/);
  assert.match(plain, /ツールは使わない/);
  assert.match(plain, /全体で 600 字ほど/);
  assert.doesNotMatch(plain, /利用者の質問/);
  const asked = promptOf("なぜ sleep？", 300);
  assert.match(asked, /全体で 300 字ほど/);
  assert.ok(asked.endsWith("利用者の質問: なぜ sleep？\nこの質問の答えを先に 1〜3 行で書き、そのあとに、上の項目のうち、答えに関わるものだけを書く。"));
});

test("Claude Code: forks the parent from a link to its transcript, without tools or a saved session, and leaves nothing", async () => {
  let seen: { link: string; leftovers: unknown } | undefined;
  const { spawn, played } = fakeSpawn((p) => {
    const project = path.join(claude, "projects", projectFolder(p.cwd));
    seen = { link: fs.readlinkSync(path.join(project, "s1.jsonl")), leftovers: JSON.parse(fs.readFileSync(path.join(p.cwd, "peek.json"), "utf8")) };
    p.say(claudeAnswer("いま: `sleep 25` を実行中"));
    p.exit(0);
  });
  agents(spawn);
  const { ctx } = contextOf();
  const before = Date.now();
  const r = await peek(ctx, { waiter: "w1" });
  assert.equal(r.answer, "いま: `sleep 25` を実行中");
  assert.ok(r.at >= before && r.at <= Date.now());

  const p = played[0]!;
  assert.equal(p.command, "claude");
  // In a folder of its own in the plugin's folder, where gasho-daemon does not list it.
  assert.equal(path.dirname(p.cwd), fs.realpathSync(peeksOf(ctx.dataDir)));
  assert.equal(after(p, "--resume"), "s1");
  for (const a of ["--fork-session", "--no-session-persistence", "--strict-mcp-config", "--disable-slash-commands"]) assert.ok(p.args.includes(a), a);
  assert.equal(after(p, "--tools"), "");
  assert.match(after(p, "--settings")!, /"disableAllHooks":true/);
  // The session's model, from its transcript's last reply (not Claude Code's own messages).
  assert.equal(after(p, "--model"), "claude-opus-5-5");
  assert.equal(promptIn(p), promptOf("", CHARS.default));
  assert.ok(p.closed);
  assert.equal(seen?.link, path.join(claude, "projects", "-work-app", "s1.jsonl"));
  assert.deepEqual(seen?.leftovers, { claudeProject: path.join(claude, "projects", projectFolder(p.cwd)) });

  // Nothing is left: the peek's folder, and Claude Code's folder of it with the link. The parent's transcript is as it was.
  assert.deepEqual(listed(peeksOf(ctx.dataDir)), []);
  assert.deepEqual(listed(path.join(claude, "projects")), ["-work-app"]);
  assert.equal(fs.readFileSync(path.join(claude, "projects", "-work-app", "s1.jsonl"), "utf8"), `${PARENT_LINES}\n`);
});

test("Claude Code: the model and maxChars of the settings, and the question after the built-in prompt", async () => {
  const { spawn, played } = fakeSpawn((p) => {
    p.say(claudeAnswer("答え"));
    p.exit(0);
  });
  agents(spawn);
  const { ctx } = contextOf({ settings: { model: "haiku", maxChars: 250.4 } });
  await peek(ctx, { waiter: "w1", question: "  なぜ sleep？ " });
  assert.equal(after(played[0]!, "--model"), "haiku");
  assert.equal(promptIn(played[0]!), promptOf("なぜ sleep？", 250));
});

test("Claude Code: says why it could not peek, and cleans up all the same", async () => {
  let out: (p: Played) => void = () => {};
  const { spawn } = fakeSpawn((p) => out(p));
  agents(spawn);
  const { ctx } = contextOf();

  out = (p) => {
    p.say(claudeAnswer("Not logged in · Please run /login", { is_error: true }));
    p.exit(1);
  };
  await assert.rejects(peek(ctx, { waiter: "w1" }), { message: "このマシンの Claude Code にログインしてから、もう一度覗いてください（claude を開いて /login）。" });
  out = (p) => {
    p.complain("No conversation found with session ID: s1\n");
    p.exit(1);
  };
  await assert.rejects(peek(ctx, { waiter: "w2" }), { message: "覗けませんでした（No conversation found with session ID: s1）。" });
  out = (p) => p.missing();
  await assert.rejects(peek(ctx, { waiter: "w3" }), { message: "Claude Code が見つかりません（gasho-daemon の GASHO_CLAUDE_BIN）。" });
  assert.deepEqual(listed(peeksOf(ctx.dataDir)), []);
  assert.deepEqual(listed(path.join(claude, "projects")), ["-work-app"]);

  // No transcript: nothing runs.
  const { ctx: other } = contextOf({ sessionId: "s9" });
  await assert.rejects(peek(other, { waiter: "w4" }), { message: "このセッションの会話の記録が見つかりません。" });
  assert.deepEqual(listed(peeksOf(other.dataDir)), []);
});

test("stops a fork that takes longer than timeoutSeconds, with SIGTERM, and cleans up", async () => {
  const { spawn, played } = fakeSpawn();
  agents(spawn, 1);
  const { ctx } = contextOf({ settings: { timeoutSeconds: 10 } });
  // 10 "seconds" of 1 ms each.
  await assert.rejects(peek(ctx, { waiter: "w1" }), { message: "10 秒のうちに答えが返らなかったので、止めました。" });
  assert.ok(played[0]!.stopped);
  assert.deepEqual(listed(peeksOf(ctx.dataDir)), []);
  assert.deepEqual(listed(path.join(claude, "projects")), ["-work-app"]);
});

test("an agent that takes a second to answer does not run out of time, but in the test of the time limit", async () => {
  const { spawn } = fakeSpawn((p) => {
    setTimeout(() => {
      p.say(claudeAnswer("1 秒あとの答え"));
      p.exit(0);
    }, 1000);
  });
  agents(spawn);
  assert.equal((await peek(contextOf().ctx, { waiter: "w1" })).answer, "1 秒あとの答え");
});

test("Codex: forks the parent by its id, ephemeral and in a read-only sandbox, with the session's model", async () => {
  const { spawn, played } = fakeSpawn((p) => {
    p.say("いま: テストを実行中\n");
    p.exit(0);
  });
  agents(spawn);
  const { ctx } = contextOf({ agent: "codex" });
  const r = await peek(ctx, { waiter: "w1", model: "gpt-6.2" });
  assert.equal(r.answer, "いま: テストを実行中");
  const p = played[0]!;
  assert.equal(p.command, "codex");
  assert.deepEqual(p.args, [
    "exec",
    "fork",
    "s1",
    promptOf("", CHARS.default),
    "--ephemeral",
    "--skip-git-repo-check",
    "-c",
    'sandbox_mode="read-only"',
    "-c",
    'approval_policy="never"',
    "-c",
    'model="gpt-6.2"',
  ]);
  // Codex waits for more of the prompt on an open stdin.
  assert.ok(p.closed);
  assert.equal(path.dirname(p.cwd), fs.realpathSync(peeksOf(ctx.dataDir)));
  assert.deepEqual(listed(peeksOf(ctx.dataDir)), []);
});

test("Codex: says why it could not peek", async () => {
  let code = 1;
  const { spawn } = fakeSpawn((p) => {
    p.complain("Reading prompt\nERROR: unexpected status 401 Unauthorized\n");
    p.exit(code);
  });
  agents(spawn);
  const { ctx } = contextOf({ agent: "codex" });
  await assert.rejects(peek(ctx, { waiter: "w1" }), { message: "このマシンの Codex にログインしてから、もう一度覗いてください（codex login）。" });
  code = 0;
  await assert.rejects(peek(ctx, { waiter: "w2" }), { message: "Codex が何も答えませんでした。" });
});

/**
 * An `agy acp` that forks s1 into f1 and answers the prompt as `answer` says; `agy conversations clean` succeeds.
 * `then` is called once it replied to a request, before its reply is read.
 */
function fakeAgy(answer: (p: Played, id: unknown) => void = () => {}, then: (p: Played, method: string | undefined) => void = () => {}) {
  return fakeSpawn((p) => {
    if (p.args[0] !== "acp") return p.exit(0);
    p.onLine = (line) => {
      const m = JSON.parse(line) as { id?: unknown; method?: string; params?: Record<string, unknown> };
      if (m.method === "initialize") p.say({ jsonrpc: "2.0", id: m.id, result: { protocolVersion: 1 } });
      if (m.method === "session/fork") {
        fs.mkdirSync(path.join(agyBrain, "f1"), { recursive: true });
        const options = [{ value: "gemini-a" }, { value: "gemini-b" }];
        p.say({ jsonrpc: "2.0", id: m.id, result: { sessionId: "f1", configOptions: [{ id: "model", category: "model", currentValue: "gemini-a", options }] } });
      }
      if (m.method === "session/set_config_option") p.say({ jsonrpc: "2.0", id: m.id, result: {} });
      if (m.method === "session/prompt") answer(p, m.id);
      then(p, m.method);
    };
  });
}

/** An answer of the fork f1 to its prompt. */
const answered = (p: Played, id: unknown) => {
  p.say(chunk("f1", "答え"));
  p.say({ jsonrpc: "2.0", id, result: { stopReason: "end_turn" } });
};

const chunk = (sessionId: string, text: string) => ({
  jsonrpc: "2.0",
  method: "session/update",
  params: { sessionId, update: { sessionUpdate: "agent_message_chunk", content: { type: "text", text } } },
});

test("Antigravity: forks the parent over ACP, refuses every permission, and removes the fork's conversation", async () => {
  const { spawn, played } = fakeAgy((p, id) => {
    p.say({
      jsonrpc: "2.0",
      id: 99,
      method: "session/request_permission",
      params: { sessionId: "f1", options: [{ optionId: "allow", kind: "allow_once" }, { optionId: "no", kind: "reject_once" }] },
    });
    p.say(chunk("s1", "親の続き"));
    p.say(chunk("f1", "いま: "));
    p.say(chunk("f1", "sleep 25 の完了待ち"));
    p.say({ jsonrpc: "2.0", id, result: { stopReason: "end_turn" } });
  });
  agents(spawn);
  const { ctx } = contextOf({ agent: "antigravity" });
  const r = await peek(ctx, { waiter: "w1", model: "gemini-b" });
  assert.equal(r.answer, "いま: sleep 25 の完了待ち");

  const acp = played[0]!;
  assert.deepEqual([acp.command, ...acp.args], ["agy", "acp"]);
  const sent = acp.lines.map((l) => JSON.parse(l) as { id?: unknown; method?: string; params?: Record<string, unknown>; result?: unknown });
  assert.equal(sent[0]?.method, "initialize");
  assert.deepEqual(sent[0]?.params?.clientCapabilities, { fs: { readTextFile: false, writeTextFile: false }, terminal: false });
  assert.deepEqual(sent.find((m) => m.method === "session/fork")?.params, { sessionId: "s1", cwd: acp.cwd, mcpServers: [] });
  assert.deepEqual(sent.find((m) => m.method === "session/set_config_option")?.params, { sessionId: "f1", configId: "model", value: "gemini-b" });
  assert.equal(sent.find((m) => m.method === "session/prompt")?.params?.sessionId, "f1");
  assert.deepEqual(sent.find((m) => m.id === 99)?.result, { outcome: { outcome: "selected", optionId: "no" } });
  assert.ok(acp.stopped);

  // The fork's conversation and its brain/<id>/ are removed; the peek's folder too.
  assert.deepEqual([played[1]!.command, ...played[1]!.args], ["agy", "conversations", "clean", "--yes", "f1"]);
  assert.ok(!fs.existsSync(path.join(agyBrain, "f1")));
  assert.deepEqual(listed(peeksOf(ctx.dataDir)), []);
});

test("Antigravity: closing the panel stops the fork and removes its conversation", async () => {
  const { spawn, played } = fakeAgy();
  agents(spawn);
  const { ctx } = contextOf({ agent: "antigravity" });
  const asked = peek(ctx, { waiter: "w1" });
  await until(() => played[0]?.lines.some((l) => l.includes("session/prompt")) === true, "the prompt");
  await daemon.call("cancel", { waiter: "w1" }, ctx);
  await assert.rejects(asked, { message: "覗くのを止めました。" });
  await until(() => listed(peeksOf(ctx.dataDir)).length === 0, "the clean-up");
  assert.ok(played[0]!.stopped);
  assert.deepEqual(played[1]?.args, ["conversations", "clean", "--yes", "f1"]);
  assert.ok(!fs.existsSync(path.join(agyBrain, "f1")));
});

test("Antigravity: a peek whose agy ends right after it forked fails, and the next ones run", async () => {
  let ends = true;
  const { spawn, played } = fakeAgy(answered, (p, method) => {
    if (!ends || method !== "session/fork") return;
    p.complain("panic: out of memory\n");
    p.exit(1);
  });
  agents(spawn);
  const { ctx } = contextOf({ agent: "antigravity" });
  // As many as run at a time for a session: one that did not end would hold its place.
  for (let i = 1; i <= LIMITS.session; i++) {
    await assert.rejects(soon(peek(ctx, { waiter: `w${i}` }), "the peek to fail"), { message: "Antigravity が答える前に終わりました（panic: out of memory）。" });
    assert.deepEqual(played.at(-1)?.args, ["conversations", "clean", "--yes", "f1"]);
  }
  assert.deepEqual(listed(peeksOf(ctx.dataDir)), []);
  assert.ok(!played.some((p) => p.lines.some((l) => l.includes("session/prompt"))));
  ends = false;
  assert.equal((await soon(peek(ctx, { waiter: "w9" }), "the next peek")).answer, "答え");
});

for (const [when, at] of [["while its folder is made", undefined], ["once agy replied to initialize", "initialize"], ["once agy forked", "session/fork"]] as const) {
  test(`Antigravity: a peek stopped ${when} asks nothing more, leaves nothing, and gives its place back`, async () => {
    let stopping: string | undefined;
    const { ctx } = contextOf({ agent: "antigravity" });
    const cancel = () => void daemon.call("cancel", { waiter: stopping }, ctx);
    const { spawn, played } = fakeAgy(answered, (_p, method) => {
      if (stopping && method === at) cancel();
    });
    agents(spawn);
    // As many as run at a time for a session, each a fork of its own: one that did not end would hold its place.
    for (let i = 1; i <= LIMITS.session; i++) {
      stopping = `w${i}`;
      const asked = peek(ctx, { waiter: stopping, question: `q${i}` });
      if (!at) cancel();
      await assert.rejects(soon(asked, "the peek to stop"), { message: "覗くのを止めました。" });
    }
    stopping = undefined;
    assert.equal((await soon(peek(ctx, { waiter: "w9" }), "the next peek")).answer, "答え");
    await until(() => listed(peeksOf(ctx.dataDir)).length === 0, "the clean-up");

    const acps = played.filter((p) => p.args[0] === "acp");
    const stopped = acps.slice(0, -1);
    assert.equal(stopped.length, at ? LIMITS.session : 0);
    for (const p of stopped) {
      assert.ok(p.stopped);
      assert.equal((JSON.parse(p.lines.at(-1)!) as { method: string }).method, at);
    }
    // The conversations agy had made are removed, though those peeks were stopped before its reply was read.
    assert.equal(played.length - acps.length, at === "session/fork" ? acps.length : 1);
    assert.ok(!fs.existsSync(path.join(agyBrain, "f1")));
  });
}

test("Antigravity: a stopped peek ends though agy goes on after SIGTERM", async () => {
  const { spawn, played } = fakeAgy();
  agents(spawn);
  const { ctx } = contextOf({ agent: "antigravity" });
  const asked = peek(ctx, { waiter: "w1" });
  await until(() => played[0]?.lines.some((l) => l.includes("session/prompt")) === true, "the prompt");
  played[0]!.stubborn = true;
  // The 5 seconds agy is given to end.
  mock.timers.enable({ apis: ["setTimeout"] });
  try {
    await daemon.call("cancel", { waiter: "w1" }, ctx);
    await assert.rejects(asked, { message: "覗くのを止めました。" });
    await new Promise((r) => setImmediate(r));
    mock.timers.tick(5000);
  } finally {
    mock.timers.reset();
  }
  await until(() => listed(peeksOf(ctx.dataDir)).length === 0, "the clean-up");
  assert.ok(played[0]!.stopped);
  assert.deepEqual(played[1]?.args, ["conversations", "clean", "--yes", "f1"]);
});

/** A Claude Code whose forks answer when the test says, with the question they were asked. */
function heldClaude() {
  const { spawn, played } = fakeSpawn();
  agents(spawn);
  const questionOf = (p: Played) => /利用者の質問: (.*)/.exec(promptIn(p))?.[1] ?? "";
  const answer = (p: Played) => {
    p.say(claudeAnswer(`答え: ${questionOf(p)}`));
    p.exit(0);
  };
  return { played, questionOf, answer };
}

test("peeks of a session with the same question share the fork that runs; another question has a fork of its own", async () => {
  const { played, questionOf, answer } = heldClaude();
  const { ctx } = contextOf();
  const first = peek(ctx, { waiter: "w1", question: "進み具合" });
  const second = peek(ctx, { waiter: "w2", question: "進み具合" });
  const third = peek(ctx, { waiter: "w3", question: "なぜ" });
  await until(() => played.length === 2, "two forks");
  await new Promise((r) => setTimeout(r, 20));
  assert.deepEqual(played.map(questionOf).sort(), ["なぜ", "進み具合"]);
  for (const p of played) answer(p);
  const [a, b, c] = await Promise.all([first, second, third]);
  assert.equal(a.answer, "答え: 進み具合");
  assert.deepEqual(b, a);
  assert.equal(c.answer, "答え: なぜ");

  // Once it answered, the same question makes a new fork: the answer is not kept.
  const again = peek(ctx, { waiter: "w4", question: "進み具合" });
  await until(() => played.length === 3, "a new fork");
  answer(played[2]!);
  await again;
});

test("runs at most 2 forks of a session and 4 in all; the others wait for their turn, and are told so", async () => {
  assert.deepEqual(LIMITS, { session: 2, all: 4 });
  const { played, questionOf, answer } = heldClaude();
  const s1 = contextOf();
  const s2 = contextOf({ sessionId: "s2", dataDir: s1.ctx.dataDir });
  const asked = [
    peek(s1.ctx, { waiter: "w1", question: "a" }),
    peek(s1.ctx, { waiter: "w2", question: "b" }),
    peek(s1.ctx, { waiter: "w3", question: "c" }),
  ];
  await until(() => played.length === 2, "two forks of s1");
  await until(() => s1.events.length > 0, "the waiting event");
  assert.deepEqual(s1.events.at(-1), { topic: "waiting", data: { waiters: ["w3"] }, retain: true });

  asked.push(peek(s2.ctx, { waiter: "w4", question: "d" }), peek(s2.ctx, { waiter: "w5", question: "e" }), peek(s2.ctx, { waiter: "w6", question: "f" }));
  await until(() => played.length === 4, "two forks of s2");
  await until(() => JSON.stringify(s2.events.at(-1)?.data) === JSON.stringify({ waiters: ["w3", "w6"] }), "both waiting");
  await new Promise((r) => setTimeout(r, 20));
  assert.equal(played.length, 4);

  // A fork of s1 ends: c of s1 runs; f of s2 still waits, s2 having 2.
  answer(played[0]!);
  await until(() => played.length === 5, "c");
  assert.equal(questionOf(played[4]!), "c");
  await until(() => JSON.stringify(s2.events.at(-1)?.data) === JSON.stringify({ waiters: ["w6"] }), "f alone waiting");
  for (const p of played.slice(1)) answer(p);
  await until(() => played.length === 6, "f");
  answer(played[5]!);
  const answers = await Promise.all(asked);
  assert.deepEqual(
    answers.map((a) => a.answer),
    ["a", "b", "c", "d", "e", "f"].map((q) => `答え: ${q}`),
  );
});

test("a fork shared by two peeks stops only once neither waits for it", async () => {
  const { played } = heldClaude();
  const { ctx } = contextOf();
  const first = peek(ctx, { waiter: "w1" });
  const second = peek(ctx, { waiter: "w2" });
  await until(() => played.length === 1, "the fork");
  await daemon.call("cancel", { waiter: "w1" }, ctx);
  await assert.rejects(first, { message: "覗くのを止めました。" });
  await new Promise((r) => setTimeout(r, 20));
  assert.ok(!played[0]!.stopped);
  await daemon.call("cancel", { waiter: "w2" }, ctx);
  await assert.rejects(second, { message: "覗くのを止めました。" });
  await until(() => listed(peeksOf(ctx.dataDir)).length === 0, "the clean-up");
  assert.ok(played[0]!.stopped);
  assert.deepEqual(listed(path.join(claude, "projects")), ["-work-app"]);
});

test("a peek waiting for its turn leaves the queue when it is cancelled", async () => {
  const { played, answer } = heldClaude();
  const { ctx, events } = contextOf();
  const asked = [peek(ctx, { waiter: "w1", question: "a" }), peek(ctx, { waiter: "w2", question: "b" })];
  const waiting = peek(ctx, { waiter: "w3", question: "c" });
  await until(() => played.length === 2 && events.length > 0, "two forks and one waiting");
  await daemon.call("cancel", { waiter: "w3" }, ctx);
  await assert.rejects(waiting, { message: "覗くのを止めました。" });
  for (const p of played) answer(p);
  await Promise.all(asked);
  await new Promise((r) => setTimeout(r, 20));
  assert.equal(played.length, 2);
  assert.deepEqual(events.at(-1)?.data, { waiters: [] });
});

test("cleans up, when it starts, what a daemon part that ended in the middle of peeks left", async () => {
  const { spawn, played } = fakeSpawn((p) => p.exit(0));
  agents(spawn);
  const { ctx } = contextOf();
  const left = path.join(peeksOf(ctx.dataDir), "a");
  const project = path.join(claude, "projects", projectFolder(left));
  fs.mkdirSync(left, { recursive: true });
  fs.mkdirSync(path.join(project, "memory"), { recursive: true });
  fs.mkdirSync(path.join(agyBrain, "f9"), { recursive: true });
  fs.writeFileSync(path.join(left, "peek.json"), JSON.stringify({ claudeProject: project, agyConversation: "f9" }));
  fs.mkdirSync(path.join(peeksOf(ctx.dataDir), "b"));
  // Not of a peek's folder: kept.
  const notOurs = path.join(claude, "projects", "-work-app");
  fs.writeFileSync(path.join(peeksOf(ctx.dataDir), "b", "peek.json"), JSON.stringify({ claudeProject: notOurs }));

  await daemon.start(ctx);
  await until(() => listed(peeksOf(ctx.dataDir)).length === 0, "the clean-up");
  assert.deepEqual(listed(path.join(claude, "projects")), ["-work-app"]);
  assert.deepEqual(played.map((p) => p.args), [["conversations", "clean", "--yes", "f9"]]);
  assert.ok(!fs.existsSync(path.join(agyBrain, "f9")));
});

/** A daemon part that ended in the middle of a peek at Antigravity for each of `ids`, and an agy that cleans up when the test says. */
function leftByAgy(ids: string[]) {
  const fake = fakeSpawn();
  agents(fake.spawn);
  const { ctx } = contextOf({ agent: "codex" });
  for (const id of ids) {
    fs.mkdirSync(path.join(peeksOf(ctx.dataDir), id), { recursive: true });
    fs.writeFileSync(path.join(peeksOf(ctx.dataDir), id, "peek.json"), JSON.stringify({ agyConversation: id }));
  }
  return { ...fake, ctx };
}

test("starts without waiting for agy to clean up what was left, which goes on meanwhile", async () => {
  const { played, ctx } = leftByAgy(["f8", "f9"]);
  await soon(daemon.start(ctx), "start");
  assert.deepEqual(listed(peeksOf(ctx.dataDir)).sort(), ["f8", "f9"]);
  for (const n of [1, 2]) {
    await until(() => played.length === n, `clean-up ${n}`);
    played[n - 1]!.exit(0);
  }
  await until(() => listed(peeksOf(ctx.dataDir)).length === 0, "the clean-up");
  assert.deepEqual(played.map((p) => p.args.at(-1)).sort(), ["f8", "f9"]);
});

test("a peek started while what was left is cleaned up keeps its folder", async () => {
  const { played, ctx } = leftByAgy(["f8", "f9"]);
  await soon(daemon.start(ctx), "start");
  await until(() => played.length === 1, "the first clean-up");
  const asked = peek(ctx, { waiter: "w1" });
  await until(() => played.length === 2, "the fork");
  const fork = played[1]!;
  assert.equal(fork.command, "codex");
  played[0]!.exit(0);
  await until(() => played.length === 3, "the second clean-up");
  played[2]!.exit(0);
  await until(() => listed(peeksOf(ctx.dataDir)).length === 1, "the clean-up");
  assert.deepEqual(listed(peeksOf(ctx.dataDir)), [path.basename(fork.cwd)]);
  fork.say("いま: テストを実行中");
  fork.exit(0);
  assert.equal((await asked).answer, "いま: テストを実行中");
  assert.deepEqual(listed(peeksOf(ctx.dataDir)), []);
});

test("peeks only at the sessions of an agent that forks, with params from the browser that are right", async () => {
  const { spawn, played } = fakeSpawn();
  agents(spawn);
  await assert.rejects(peek(contextOf({ agent: "qwen" }).ctx, { waiter: "w1" }), { message: "このエージェントのセッションは覗けません。" });
  const { ctx } = contextOf();
  await assert.rejects(peek(ctx, { waiter: "../x" }), { message: "覗く手続きの ID が正しくありません。" });
  await assert.rejects(peek(ctx, { waiter: "w1", question: "x".repeat(1001) }), { message: "質問は 1000 字までです。" });
  await assert.rejects(peek(ctx, { waiter: "w1", model: "a b" }), { message: "セッションのモデルが正しくありません。" });
  assert.equal(played.length, 0);
});

const ACCOUNT = "0f8fad5b-d9cb-469f-a165-70867728950e";

/** ctx.session.run of plugin API 1.31, played by `spawn` as the session's agent; with what each run was given. */
function withRun(ctx: ReturnType<typeof contextOf>["ctx"], runnable: unknown, spawn: ReturnType<typeof fakeSpawn>["spawn"]) {
  const given: { args: string[]; options: { cwd?: string; stdin?: boolean; signal?: AbortSignal } }[] = [];
  Object.assign(ctx.session!, {
    runnable,
    run: (args: string[], options: { cwd?: string; stdin?: boolean; signal?: AbortSignal }) => {
      given.push({ args, options });
      return spawn("the session's agent", args, options.cwd ?? "");
    },
  });
  return given;
}

test("a session of another account forks with ctx.session.run, in the session's environment, and leaves nothing", async () => {
  const home = fakeSpawn();
  agents(home.spawn);
  const agent = fakeSpawn((p) => {
    p.say(claudeAnswer("いま: 別のアカウントで実行中"));
    p.exit(0);
  });
  const { ctx } = contextOf();
  const given = withRun(ctx, { ok: true }, agent.spawn);
  const r = await peek(ctx, { waiter: "w1", account: ACCOUNT });
  assert.equal(r.answer, "いま: 別のアカウントで実行中");
  // Not as the home account: gasho-daemon picks the program and the environment.
  assert.equal(home.played.length, 0);
  const g = given[0]!;
  assert.equal(after(agent.played[0]!, "--resume"), "s1");
  assert.equal(path.dirname(g.options.cwd!), fs.realpathSync(peeksOf(ctx.dataDir)));
  // stdin stays open for agy acp (Claude Code's is closed by the fork), and only the fork's signal stops it: the call
  // that started it may end while other peeks wait for the answer.
  assert.equal(g.options.stdin, true);
  assert.notEqual(g.options.signal, ctx.signal);
  assert.ok(agent.played[0]!.closed);
  assert.deepEqual(listed(peeksOf(ctx.dataDir)), []);
  assert.deepEqual(listed(path.join(claude, "projects")), ["-work-app"]);
});

test("a session whose agent gasho-daemon cannot run says why, and runs nothing", async () => {
  const home = fakeSpawn();
  agents(home.spawn);
  const agent = fakeSpawn();
  const { ctx } = contextOf();
  withRun(ctx, { ok: false, reason: "このセッションのアカウントは、Claude Code にログインしていません。" }, agent.spawn);
  await assert.rejects(peek(ctx, { waiter: "w1", account: ACCOUNT }), { message: "このセッションのアカウントは、Claude Code にログインしていません。" });
  assert.equal(home.played.length + agent.played.length, 0);
});

test("without ctx.session.runnable (an older gasho-daemon, or the Beta feature off), only a session of home is forked, as the home account", async () => {
  const home = fakeSpawn((p) => {
    p.say(claudeAnswer("home で実行中"));
    p.exit(0);
  });
  agents(home.spawn);
  // run is there (the SDK's), runnable is not: gasho-daemon does not run the session's agent for plugins.
  const { ctx } = contextOf();
  assert.equal(ctx.session?.runnable, undefined);
  await assert.rejects(peek(ctx, { waiter: "w1", account: ACCOUNT }), /home 以外のアカウントや API 接続のセッションは覗けません/);
  assert.equal(home.played.length, 0);
  assert.equal((await peek(ctx, { waiter: "w2", account: "home" })).answer, "home で実行中");
  assert.equal((await peek(ctx, { waiter: "w3" })).answer, "home で実行中");
  assert.equal(home.played.length, 2);

  await assert.rejects(peek(ctx, { waiter: "w6", account: "../x" }), { message: "セッションのアカウントが正しくありません。" });
});
