// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { beforeEach, test } from "node:test";
import { execError, fakeContext, loadDaemon } from "../../test/daemon.ts";
import { examplesFor, HISTORY_FILE, HISTORY_MAX, pickedOf, readHistory, writeHistory, type Example } from "../src/daemon/history.ts";
import {
  argsOf,
  CHARS,
  COUNT,
  EXAMPLES,
  findTranscript,
  forget,
  KEPT_REPLY_CHARS,
  LAST_REPLY_CHARS,
  limitsOf,
  MAX_TURNS,
  projectFolder,
  promptOf,
  promptsOf,
  readTail,
  replyOf,
  sentAfter,
  turnsOf,
} from "../src/daemon/predict.ts";

const SID = "0b5e9a52-2f4c-4a57-9d43-2a1c3b4d5e6f";
const line = (m: unknown) => JSON.stringify(m);
const user = (content: unknown, more: object = {}) => line({ type: "user", message: { role: "user", content }, ...more });
let replies = 0;
const assistant = (...content: unknown[]) => line({ type: "assistant", uuid: `r${++replies}`, message: { role: "assistant", content } });
const uuidOf = (l: string) => (JSON.parse(l) as { uuid: string }).uuid;
const text = (t: string) => ({ type: "text", text: t });

/** A transcript in a new CLAUDE_CONFIG_DIR, for /work/app. */
async function transcript(lines: string[], cwd = "/work/app"): Promise<string> {
  const base = await fs.mkdtemp(path.join(os.tmpdir(), "ok-claude-"));
  const dir = path.join(base, "projects", projectFolder(cwd));
  await fs.mkdir(dir, { recursive: true });
  await fs.writeFile(path.join(dir, `${SID}.jsonl`), `${lines.join("\n")}\n`);
  return base;
}

const answer = (result: string) => JSON.stringify({ type: "result", subtype: "success", result });
const DEFAULTS = { count: COUNT.default, chars: CHARS.default };

beforeEach(() => forget());

test("the folder of a session's transcript is its folder with every other character than a letter or a digit as -", () => {
  assert.equal(projectFolder("/home/rg/repos/Gasho.app_x"), "-home-rg-repos-Gasho-app-x");
});

test("finds the transcript where the folder's name says, else in any folder of projects/", async () => {
  const base = await transcript([user("hi")]);
  assert.equal(await findTranscript(SID, "/work/app", base), path.join(base, "projects", "-work-app", `${SID}.jsonl`));
  // A long path's folder is shortened by Claude Code: another name.
  await fs.rename(path.join(base, "projects", "-work-app"), path.join(base, "projects", "-work-ap-1a2b"));
  assert.equal(await findTranscript(SID, "/work/app", base), path.join(base, "projects", "-work-ap-1a2b", `${SID}.jsonl`));
  assert.equal(await findTranscript("../../etc/passwd", "/work/app", base), undefined);
  assert.equal(await findTranscript(SID, "/work/app", path.join(base, "none")), undefined);
});

test("reads the end of a long transcript from the start of a line", async () => {
  const base = await transcript(["x".repeat(100), user("last")]);
  const file = path.join(base, "projects", "-work-app", `${SID}.jsonl`);
  assert.equal(await readTail(file, user("last").length + 10), `${user("last")}\n`);
  assert.equal((await readTail(file)).split("\n").length, 3);
});

test("keeps what the person typed and Claude's texts, and leaves out tools, thinking, commands and subagents", () => {
  const asked = assistant(text("コミットしますか？"));
  const turns = turnsOf(
    [
      line({ type: "mode", mode: "normal" }),
      user("<local-command-caveat>caveat</local-command-caveat>", { isMeta: true }),
      user("<command-name>/model</command-name>"),
      user("<local-command-stdout>Set model</local-command-stdout>"),
      user("テストを足して<system-reminder>secret</system-reminder>"),
      assistant({ type: "thinking", thinking: "hmm" }),
      assistant({ type: "tool_use", id: "t1", name: "Bash", input: {} }),
      user([{ type: "tool_result", tool_use_id: "t1", content: "ok" }]),
      line({ type: "assistant", isSidechain: true, message: { content: [text("subagent")] } }),
      assistant(text("足しました。")),
      asked,
      "not json",
    ].join("\n"),
  );
  assert.deepEqual(turns, [
    { role: "user", text: "テストを足して" },
    { role: "assistant", text: "足しました。\n\nコミットしますか？", uuid: uuidOf(asked) },
  ]);
});

test("asks only after a reply of Claude's, with the newest messages and the end of a long reply", () => {
  assert.equal(promptOf([], DEFAULTS), undefined);
  assert.equal(promptOf([{ role: "user", text: "hi" }], DEFAULTS), undefined);
  const turns = Array.from({ length: MAX_TURNS + 2 }, (_, i) => ({ role: i % 2 ? ("assistant" as const) : ("user" as const), text: `m${i}` }));
  turns.at(-1)!.text = `${"a".repeat(LAST_REPLY_CHARS)}END`;
  const prompt = promptOf(turns, DEFAULTS)!;
  assert.ok(!prompt.includes("<human>\nm0\n"));
  assert.ok(prompt.includes("<human>\nm2\n"));
  assert.ok(prompt.includes("END\n</agent>"));
  assert.ok(prompt.includes("JSON array"));
});

test("asks for as many prompts and as many characters as the settings say", () => {
  const prompt = promptOf([{ role: "assistant", text: "直しました。" }], { count: 5, chars: 40 })!;
  assert.ok(prompt.includes("Predict the 5 messages"));
  assert.ok(prompt.includes("at most 40 characters"));
  assert.ok(prompt.includes('["...", "...", "...", "...", "..."]'));
});

test("the settings count and maxChars are whole numbers in their ranges, their defaults when not numbers", () => {
  assert.deepEqual(limitsOf({}), { count: 3, chars: 200 });
  assert.deepEqual(limitsOf({ count: "5", maxChars: Number.NaN }), { count: 3, chars: 200 });
  assert.deepEqual(limitsOf({ count: 2.6, maxChars: 0 }), { count: 3, chars: 1 });
  assert.deepEqual(limitsOf({ count: 20, maxChars: 5000 }), { count: 9, chars: 1000 });
});

test("reads the prompts out of Claude Code's answer, as many as the settings say and cut to their length", () => {
  assert.deepEqual(promptsOf(answer('["はい、進めて", "テストも足して", "はい、進めて", 3]'), DEFAULTS), ["はい、進めて", "テストも足して"]);
  assert.deepEqual(promptsOf(answer('```json\n["a", "b", "c", "d"]\n```'), DEFAULTS), ["a", "b", "c"]);
  assert.equal(promptsOf(answer(`["${"x".repeat(CHARS.default + 10)}"]`), DEFAULTS)[0]!.length, CHARS.default + 1);
  assert.deepEqual(promptsOf(answer('["a", "b", "c", "d", "e"]'), { count: 4, chars: 200 }), ["a", "b", "c", "d"]);
  assert.deepEqual(promptsOf(answer('["コミットして", "はい"]'), { count: 3, chars: 3 }), ["コミッ…", "はい"]);
  assert.deepEqual(promptsOf(answer("no idea"), DEFAULTS), []);
  assert.deepEqual(promptsOf(answer("[not json]"), DEFAULTS), []);
  assert.deepEqual(promptsOf("garbage", DEFAULTS), []);
});

test("runs Claude Code without tools, hooks or a saved session", () => {
  const args = argsOf("PROMPT", "haiku");
  assert.deepEqual(args.slice(0, 4), ["-p", "PROMPT", "--model", "haiku"]);
  assert.equal(args[args.indexOf("--tools") + 1], "");
  assert.ok(args.includes("--no-session-persistence"));
  assert.deepEqual(JSON.parse(args.at(-1)!), { disableAllHooks: true });
});

test("predict runs Claude Code in the plugin's folder, with the model of the settings", async () => {
  const reply = assistant(text("直しました。マージしますか？"));
  process.env.CLAUDE_CONFIG_DIR = await transcript([user("直して"), reply]);
  const daemon = await loadDaemon("ok");
  const { ctx, calls } = fakeContext({ session: { cwd: "/work/app", sessionId: SID }, settings: { model: "sonnet" }, run: () => answer('["マージして"]') });
  assert.deepEqual(await daemon.call("predict", { at: 1 }, ctx), { prompts: ["マージして"], reply: uuidOf(reply) });
  assert.equal(calls.length, 1);
  assert.equal(calls[0]!.args[calls[0]!.args.indexOf("--model") + 1], "sonnet");
  assert.equal((calls[0]!.options as { cwd?: string }).cwd, ctx.dataDir);
  assert.ok(calls[0]!.args[1]!.includes("マージしますか？"));
});

test("predict runs Claude Code once per reply, however far the time of the session's last activity goes on", async () => {
  const lines = [user("直して"), assistant(text("直しました。マージしますか？"))];
  process.env.CLAUDE_CONFIG_DIR = await transcript(lines);
  const daemon = await loadDaemon("ok");
  const { ctx, calls } = fakeContext({ session: { cwd: "/work/app", sessionId: SID }, run: () => answer('["マージして"]') });
  // Two browsers at once, one of which has the time of the line after the reply already.
  const answers = await Promise.all([daemon.call("predict", { at: 1 }, ctx), daemon.call("predict", { at: 2 }, ctx)]);
  // What Claude Code records with no new reply: how long the turn took, a command, and its own words on resuming.
  const more = [
    line({ type: "system", subtype: "turn_duration", durationMs: 1200 }),
    user("<command-name>/context</command-name>"),
    user("<local-command-stdout>Context Usage</local-command-stdout>"),
    line({ type: "assistant", uuid: "resumed", isApiErrorMessage: false, message: { model: "<synthetic>", role: "assistant", content: [text("No response requested.")] } }),
  ];
  for (const [i, l] of more.entries()) {
    lines.push(l);
    process.env.CLAUDE_CONFIG_DIR = await transcript(lines);
    answers.push(await daemon.call("predict", { at: 3 + i }, ctx));
  }
  assert.equal(calls.length, 1);
  for (const a of answers) assert.deepEqual(a, { prompts: ["マージして"], reply: uuidOf(lines[1]!) });
  // The next reply, even of the same words, is predicted for.
  lines.push(user("もう一度"), assistant(text("直しました。マージしますか？")));
  process.env.CLAUDE_CONFIG_DIR = await transcript(lines);
  assert.deepEqual(await daemon.call("predict", { at: 10 }, ctx), { prompts: ["マージして"], reply: uuidOf(lines.at(-1)!) });
  assert.equal(calls.length, 2);
});

test("predict looks again for a reply that was not in the transcript yet", async () => {
  process.env.CLAUDE_CONFIG_DIR = await transcript([user("直して")]);
  const daemon = await loadDaemon("ok");
  const { ctx, calls } = fakeContext({ session: { cwd: "/work/app", sessionId: SID }, run: () => answer('["マージして"]') });
  assert.deepEqual(await daemon.call("predict", { at: 1 }, ctx), { prompts: [] });
  const reply = assistant(text("直しました。"));
  process.env.CLAUDE_CONFIG_DIR = await transcript([user("直して"), reply]);
  assert.deepEqual(await daemon.call("predict", { at: 1 }, ctx), { prompts: ["マージして"], reply: uuidOf(reply) });
  assert.equal(calls.length, 1);
});

test("predict runs Claude Code again for the same reply once the settings changed, and keeps to them", async () => {
  process.env.CLAUDE_CONFIG_DIR = await transcript([user("直して"), assistant(text("直しました。マージしますか？"))]);
  const daemon = await loadDaemon("ok");
  const { ctx, calls } = fakeContext({ session: { cwd: "/work/app", sessionId: SID }, run: () => answer('["マージして", "テストを足して", "差分を見せて"]') });
  const prompts = async (at: number) => ((await daemon.call("predict", { at }, ctx)) as { prompts: string[] }).prompts;
  assert.deepEqual(await prompts(1), ["マージして", "テストを足して", "差分を見せて"]);
  for (const [i, [key, value]] of Object.entries({ model: "sonnet", count: 2, maxChars: 5, learn: false }).entries()) {
    ctx.settings[key] = value;
    await prompts(1);
    assert.equal(calls.length, i + 2, key);
    // The time going on is no change of the settings.
    await prompts(2 + i);
    assert.equal(calls.length, i + 2, key);
  }
  assert.deepEqual(await prompts(1), ["マージして", "テストを足…"]);
  assert.ok(calls.at(-1)!.args[1]!.includes("Predict the 2 messages"));
});

test("predict gives nothing without a transcript or a reply, and says why Claude Code failed", async () => {
  process.env.CLAUDE_CONFIG_DIR = await transcript([user("直して")]);
  const daemon = await loadDaemon("ok");
  const none = fakeContext({ session: { cwd: "/work/app", sessionId: SID } });
  assert.deepEqual(await daemon.call("predict", { at: 1 }, none.ctx), { prompts: [] });
  const other = fakeContext({ session: { cwd: "/work/app", sessionId: "other" } });
  assert.deepEqual(await daemon.call("predict", { at: 1 }, other.ctx), { prompts: [] });
  await assert.rejects(daemon.call("predict", {}, none.ctx), { message: "返答の時刻が正しくありません。" });

  process.env.CLAUDE_CONFIG_DIR = await transcript([user("直して"), assistant(text("直しました。"))]);
  let fail: Error = execError({ killed: true });
  const failing = fakeContext({ session: { cwd: "/work/app", sessionId: SID }, run: () => fail });
  await assert.rejects(daemon.call("predict", { at: 5 }, failing.ctx), { message: "次の指示を、時間内に予測できませんでした。" });
  // A failure is not kept.
  fail = execError({ code: "ENOENT" });
  await assert.rejects(daemon.call("predict", { at: 5 }, failing.ctx), { message: "Claude Code が見つかりません（gasho-daemon の GASHO_CLAUDE_BIN）。" });
  fail = execError({ stderr: "Invalid API key\nmore" });
  await assert.rejects(daemon.call("predict", { at: 5 }, failing.ctx), { message: "次の指示を予測できませんでした（Invalid API key）。" });
  assert.equal(failing.calls.length, 3);
});

test("says why Claude Code failed in its own words, not with its JSON", async () => {
  process.env.CLAUDE_CONFIG_DIR = await transcript([user("直して"), assistant(text("直しました。"))]);
  const daemon = await loadDaemon("ok");
  let fail: Error;
  const { ctx } = fakeContext({ session: { cwd: "/work/app", sessionId: SID }, run: () => fail });
  const says = async (o: Parameters<typeof execError>[0], message: string) => {
    fail = execError(o);
    await assert.rejects(daemon.call("predict", { at: 1 }, ctx), { message });
  };
  // As Claude Code 2.1.11 fails: exit 1, why in the JSON on stdout, nothing on stderr.
  const failed = (result?: unknown) => ({ code: 1, stdout: `${JSON.stringify({ type: "result", subtype: "success", is_error: true, duration_ms: 330, result })}\n` });
  await says(failed("Invalid API key · Please run /login"), "次の指示を予測できませんでした（Invalid API key · Please run /login）。");
  await says(failed("You've hit your limit\nmore"), "次の指示を予測できませんでした（You've hit your limit）。");
  // An error of the API is JSON inside the result.
  const api = (error: object, status = 529) => `API Error: ${status} ${JSON.stringify({ type: "error", error })}`;
  await says(failed(api({ type: "overloaded_error", message: "Overloaded" })), "次の指示を予測できませんでした（API Error: 529 Overloaded）。");
  // With a login that expired, there are words before it (2.1.30) or after it (2.1.11).
  const expired = api({ type: "authentication_error", message: "OAuth token has expired." }, 401);
  await says(failed(`Failed to authenticate. ${expired}`), "次の指示を予測できませんでした（Failed to authenticate. API Error: 401 OAuth token has expired.）。");
  await says(failed(`${expired} · Please run /login`), "次の指示を予測できませんでした（API Error: 401 OAuth token has expired. · Please run /login）。");
  await says(failed("API Error: 529 {oops}\nmore"), "次の指示を予測できませんでした（API Error: 529 {oops}）。");
  await says(failed(api({ type: "x" })), `次の指示を予測できませんでした（${api({ type: "x" })}）。`);
  // No why to read.
  for (const result of [undefined, "", 3]) await says(failed(result), "次の指示を予測できませんでした。");
  await says({ stdout: "null" }, "次の指示を予測できませんでした。");
  // What is on stderr comes first, and a stdout that is not JSON is read as it is.
  await says({ ...failed("in the JSON"), stderr: "on stderr\nmore" }, "次の指示を予測できませんでした（on stderr）。");
  await says({ stdout: "not json\nmore" }, "次の指示を予測できませんでした（not json）。");
});

const example = (over: Partial<Example> = {}): Example => ({ cwd: "/work/app", at: 1, reply: "直しました。", prompts: ["マージして"], sent: "マージして", picked: 1, ...over });

test("records what the person sent after a reply, and the number of the suggestion, with the next prediction", async () => {
  const fixed = [user("直して"), assistant(text("直しました。マージしますか？"))];
  process.env.CLAUDE_CONFIG_DIR = await transcript(fixed);
  const daemon = await loadDaemon("ok");
  const { ctx, calls } = fakeContext({ session: { cwd: "/work/app", sessionId: SID }, run: () => answer('["マージして", "テストを足して"]') });
  await daemon.call("predict", { at: 1 }, ctx);
  assert.deepEqual((await readHistory(ctx.dataDir)).examples, []);
  // The second suggestion was pressed, and Claude replied.
  const added = [...fixed, user("テストを足して"), assistant(text("足しました。"))];
  process.env.CLAUDE_CONFIG_DIR = await transcript(added);
  await daemon.call("predict", { at: 2 }, ctx);
  const first = { cwd: "/work/app", at: 1, reply: "直しました。マージしますか？", prompts: ["マージして", "テストを足して"], sent: "テストを足して", picked: 2 };
  assert.deepEqual((await readHistory(ctx.dataDir)).examples, [first]);
  // The prediction that recorded it has it as an example, with the suggestion not chosen, before the conversation.
  const prompt = calls[1]!.args[1]!;
  assert.ok(prompt.includes('<example folder="this">\n<agent>\n直しました。マージしますか？\n</agent>\n<human>\nテストを足して\n</human>\n<not_chosen>["マージして"]</not_chosen>\n</example>'));
  assert.ok(prompt.indexOf("</examples>") < prompt.indexOf("<conversation>"));
  // What was typed instead of a suggestion has no number.
  process.env.CLAUDE_CONFIG_DIR = await transcript([...added, user("ありがとう。\npush して"), assistant(text("push しました。"))]);
  await daemon.call("predict", { at: 3 }, ctx);
  const h = await readHistory(ctx.dataDir);
  assert.equal(h.examples.length, 2);
  assert.deepEqual(h.examples[1], { cwd: "/work/app", at: 2, reply: "足しました。", prompts: ["マージして", "テストを足して"], sent: "ありがとう。\npush して", picked: null });
});

test("records a reply once, and not when the transcript has no longer the reply", async () => {
  process.env.CLAUDE_CONFIG_DIR = await transcript([user("直して"), assistant(text("直しました。"))]);
  const daemon = await loadDaemon("ok");
  const { ctx } = fakeContext({ session: { cwd: "/work/app", sessionId: SID }, run: () => answer('["マージして"]') });
  await daemon.call("predict", { at: 1 }, ctx);
  // The same reply again, with other settings: the person has not answered it yet.
  ctx.settings.count = 2;
  await daemon.call("predict", { at: 1 }, ctx);
  assert.deepEqual((await readHistory(ctx.dataDir)).examples, []);
  assert.equal((await readHistory(ctx.dataDir)).pending[SID]?.at, 1);
  // A later reply whose transcript does not have the one predicted for (a new conversation): nothing is recorded.
  process.env.CLAUDE_CONFIG_DIR = await transcript([user("別の話"), assistant(text("はい。"))]);
  await daemon.call("predict", { at: 2 }, ctx);
  const h = await readHistory(ctx.dataDir);
  assert.deepEqual(h.examples, []);
  assert.equal(h.pending[SID]?.reply, "はい。");
});

test("finds what was sent after a reply by the end of the reply, before the last one", () => {
  const turns = [
    { role: "assistant" as const, text: `${"a".repeat(KEPT_REPLY_CHARS)}END` },
    { role: "user" as const, text: "続けて" },
    { role: "assistant" as const, text: "はい。" },
  ];
  assert.equal(sentAfter(turns, replyOf(turns[0]!.text)), "続けて");
  assert.ok(replyOf(turns[0]!.text).endsWith("END"));
  assert.equal(sentAfter(turns, "はい。"), undefined);
  assert.equal(sentAfter(turns, "none"), undefined);
  // The last reply ends as the one asked for: it is not answered yet, though an earlier reply of the same text is.
  assert.equal(sentAfter([...turns, { role: "user", text: "ok" }, { role: "assistant", text: "はい。" }], "はい。"), undefined);
  assert.equal(pickedOf(["はい、進めて", "テストも足して"], " テストも足して\n"), 2);
  assert.equal(pickedOf(["はい、進めて"], "はい"), null);
});

test("gives the newest examples of the session's folder first, and fills up with those of other folders", () => {
  const list = [
    example({ cwd: "/work/other", at: 1 }),
    example({ cwd: "/work/app", at: 2 }),
    example({ cwd: "/work/other", at: 3 }),
    example({ cwd: "/work/app", at: 4 }),
  ];
  const at = (shown: { at: number; here: boolean }[]) => shown.map((e) => `${e.at}${e.here ? "" : "*"}`);
  assert.deepEqual(at(examplesFor(list, "/work/app", 3)), ["4", "2", "3*"]);
  assert.deepEqual(at(examplesFor(list, "/work/app", 1)), ["4"]);
  assert.deepEqual(at(examplesFor(list, "/work/new", 2)), ["4*", "3*"]);
  assert.ok(EXAMPLES > 0);
  // In the prompt, the examples of another folder say so.
  const prompt = promptOf([{ role: "assistant", text: "直しました。" }], DEFAULTS, examplesFor(list, "/work/app", 3))!;
  assert.equal(prompt.split('<example folder="this">').length - 1, 2);
  assert.equal(prompt.split('<example folder="other">').length - 1, 1);
});

test("keeps the newest examples up to the most, removing the oldest", async () => {
  process.env.CLAUDE_CONFIG_DIR = await transcript([user("直して"), assistant(text("直しました。")), user("マージして"), assistant(text("マージしました。"))]);
  const daemon = await loadDaemon("ok");
  const { ctx } = fakeContext({ session: { cwd: "/work/app", sessionId: SID }, run: () => answer('["push して"]') });
  const full = Array.from({ length: HISTORY_MAX }, (_, i) => example({ at: i, sent: `m${i}` }));
  await writeHistory(ctx.dataDir, { examples: full, pending: { [SID]: { cwd: "/work/app", at: HISTORY_MAX, reply: "直しました。", prompts: ["マージして"] } } });
  await daemon.call("predict", { at: HISTORY_MAX + 1 }, ctx);
  const h = await readHistory(ctx.dataDir);
  assert.equal(h.examples.length, HISTORY_MAX);
  assert.equal(h.examples[0]!.sent, "m1");
  assert.deepEqual(h.examples.at(-1), example({ at: HISTORY_MAX, sent: "マージして", picked: 1 }));
  assert.deepEqual(await daemon.call("history", undefined, ctx), { count: HISTORY_MAX, max: HISTORY_MAX });
});

test("with learn off, predicts as without a history and records nothing; clearHistory removes the history", async () => {
  const turns = [user("直して"), assistant(text("直しました。")), user("マージして"), assistant(text("マージしました。"))];
  process.env.CLAUDE_CONFIG_DIR = await transcript(turns);
  const daemon = await loadDaemon("ok");
  const { ctx, calls } = fakeContext({ session: { cwd: "/work/app", sessionId: SID }, settings: { learn: false }, run: () => answer('["push して"]') });
  const before = { examples: [example()], pending: { [SID]: { cwd: "/work/app", at: 1, reply: "直しました。", prompts: ["マージして"] } } };
  await writeHistory(ctx.dataDir, before);
  await daemon.call("predict", { at: 2 }, ctx);
  assert.equal(calls[0]!.args[1], promptOf(turnsOf(turns.join("\n")), DEFAULTS));
  assert.deepEqual(await readHistory(ctx.dataDir), before);

  assert.deepEqual(await daemon.call("clearHistory", undefined, ctx), { count: 0, max: HISTORY_MAX });
  assert.deepEqual(await readHistory(ctx.dataDir), { examples: [], pending: {} });
  assert.deepEqual(await daemon.call("history", undefined, ctx), { count: 0, max: HISTORY_MAX });
});

test("a history that is not JSON reads as empty, and what is not of its shape is left out", async () => {
  const dir = await fs.mkdtemp(path.join(os.tmpdir(), "ok-history-"));
  await fs.writeFile(path.join(dir, HISTORY_FILE), "{");
  assert.deepEqual(await readHistory(dir), { examples: [], pending: {} });
  await fs.writeFile(path.join(dir, HISTORY_FILE), JSON.stringify({ examples: [example(), { cwd: 1 }, example({ picked: 1.5 })], pending: { a: { cwd: "/w" } } }));
  assert.deepEqual(await readHistory(dir), { examples: [example()], pending: {} });
});
