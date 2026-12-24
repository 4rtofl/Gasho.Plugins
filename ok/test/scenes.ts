// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The scenes of OK's daemon part. The TypeScript reads Claude Code's transcript, which `say` writes; the Rust gets the
// same conversation from gasho-daemon (sessions.messages), which reads the transcript as turnsOf does.
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execError } from "../../test/daemon.ts";
import type { Scene, SceneCall } from "../../test/samples.ts";
import { HISTORY_MAX, PENDING_MAX, type Example } from "../src/daemon/history.ts";
import { projectFolder, turnsOf } from "../src/daemon/predict.ts";

const SID = "0b5e9a52-2f4c-4a57-9d43-2a1c3b4d5e6f";
const CWD = "/work/app";
const session = { cwd: CWD, sessionId: SID };

const line = (m: unknown) => JSON.stringify(m);
const user = (content: unknown, more: object = {}) => line({ type: "user", uuid: "u", message: { role: "user", content }, ...more });
const text = (t: string) => ({ type: "text", text: t });
/** A reply of Claude's: `uuid` tells it from the others. */
const reply = (uuid: string, ...texts: string[]) => line({ type: "assistant", uuid, message: { role: "assistant", content: texts.map(text) } });

/** The folders made for the transcripts, removed at the end. */
const made: string[] = [];
process.on("exit", () => made.forEach((dir) => fs.rmSync(dir, { recursive: true, force: true })));

/** A call of predict once the session's transcript is `lines` (none: there is no transcript). */
function say(at: unknown, lines: string[] | undefined, more: Partial<SceneCall> = {}): SceneCall {
  return {
    method: "predict",
    messages: turnsOf((lines ?? []).join("\n")).map(({ uuid, role, text }) => ({ ...(uuid ? { id: uuid } : {}), role, text })),
    params: () => {
      const base = fs.mkdtempSync(path.join(os.tmpdir(), "ok-claude-"));
      made.push(base);
      process.env.CLAUDE_CONFIG_DIR = base;
      if (lines) {
        const dir = path.join(base, "projects", projectFolder(CWD));
        fs.mkdirSync(dir, { recursive: true });
        fs.writeFileSync(path.join(dir, `${SID}.jsonl`), `${lines.join("\n")}\n`);
      }
      return at === undefined ? {} : { at };
    },
    ...more,
  };
}

/** What Claude Code writes with --output-format json. */
const answer = (result: unknown) => JSON.stringify({ type: "result", subtype: "success", result });
const answers = (...prompts: string[]) => () => answer(JSON.stringify(prompts));

const FIXED = [user("直して"), reply("r1", "直しました。マージしますか？")];
const example = (over: Partial<Example> = {}): Example => ({ cwd: CWD, at: 1, reply: "直しました。", prompts: ["マージして"], sent: "マージして", picked: 1, ...over });
const HALF = "\\ud83d";
const LOW = "\\ude00";

/** A Claude Code that fails: with 1 unless `o` says otherwise. */
const fails = (o: Parameters<typeof execError>[0]) => ({ run: () => execError(o) });
/** As Claude Code 2.1.11 fails: exit 1, why in the JSON on stdout, nothing on stderr. */
const failed = (result?: unknown) => ({ code: 1, stdout: `${JSON.stringify({ type: "result", subtype: "success", is_error: true, duration_ms: 330, result })}\n` });
const api = (error: object, status = 529) => `API Error: ${status} ${JSON.stringify({ type: "error", error })}`;
const EXPIRED = api({ type: "authentication_error", message: "OAuth token has expired." }, 401);

export default [
  {
    name: "predict",
    about: "The prompts for the last reply, with the model of the settings.",
    session,
    run: answers("マージして"),
    calls: [say(1, FIXED), say(1, FIXED, { settings: { model: "sonnet" } }), say(1, FIXED, { settings: { model: "opus" } })],
  },
  {
    name: "refused",
    about: "Without the time of the reply, a session, a transcript or a reply; and a reply that is there a moment later.",
    session,
    run: answers("マージして"),
    calls: [
      say(undefined, FIXED),
      say("1", FIXED),
      say(null, FIXED),
      say(1, FIXED, { session: null }),
      say(1, undefined),
      say(1, []),
      say(1, [user("直して")]),
      say(1, FIXED),
    ],
  },
  {
    name: "conversation",
    about: "What is the person's and Claude's in a transcript, texts in a row joined, the end of a long reply and the start of a long message.",
    session,
    run: answers("はい"),
    calls: [
      say(1, [
        line({ type: "mode", mode: "normal" }),
        user("<local-command-caveat>caveat</local-command-caveat>", { isMeta: true }),
        user("<command-name>/model</command-name>"),
        user("テストを足して<system-reminder>secret</system-reminder>"),
        line({ type: "assistant", message: { content: [{ type: "tool_use", id: "t1", name: "Bash", input: {} }] } }),
        user([{ type: "tool_result", tool_use_id: "t1", content: "ok" }]),
        line({ type: "assistant", isSidechain: true, message: { content: [text("subagent")] } }),
        reply("a", "足しました。"),
        reply("b", "コミットしますか？", "\n1. はい\n2. いいえ"),
        "not json",
      ]),
      say(2, [...Array.from({ length: 5 }, (_, i) => [user(`${i}：${"長".repeat(1500)}`), reply(`l${i}`, `返答 ${i}`)]).flat(), user("続けて"), reply("long", `${"a".repeat(8000)}終わり`)]),
      // Cut in the middle of an emoji, at each place that cuts.
      say(3, [user(`${"a".repeat(1499)}😀😀`), reply("e1", "はい"), user("続けて"), reply("e2", `😀${"b".repeat(7999)}`)]),
      say(4, [reply("only", "こんにちは。\r\n\u2028何をしますか？")]),
    ],
  },
  {
    name: "one-run-per-reply",
    about: "The answer of a reply is given again, however far the time goes on; a new reply, of the same words too, is predicted for.",
    session,
    run: answers("マージして"),
    calls: [say(1, FIXED), say(2, FIXED), say(3, [...FIXED, user("<command-name>/context</command-name>")]), say(10, [...FIXED, user("もう一度"), reply("r2", "直しました。マージしますか？")])],
  },
  {
    name: "no-uuid",
    about: "A reply without an id is told by the time.",
    session,
    run: answers("マージして"),
    calls: [1798070400000, 1798070400000, 1798070400001, 2.5].map((at) => say(at, [user("直して"), line({ type: "assistant", message: { content: "直しました。" } })])),
  },
  {
    name: "settings",
    about: "How many prompts of how many characters; each change of the settings is another run.",
    session,
    run: answers("マージして", "テストを足して", "差分を見せて", "a", "b", "c", "d", "e", "f", "g"),
    calls: [
      {},
      { count: 2 },
      { count: 1 },
      { count: 2.5 },
      { count: 0.4 },
      { count: 20, maxChars: 5000 },
      { count: "5", maxChars: null },
      { maxChars: 5 },
      { maxChars: 0 },
      { maxChars: 5, learn: false },
      { learn: "no" },
      { count: 2, maxChars: 5, learn: false, model: "sonnet" },
      { count: 2 },
    ].map((settings) => say(1, FIXED, { settings })),
  },
  {
    name: "answers",
    about: "The prompts read out of what Claude Code answered.",
    session,
    settings: { learn: false },
    calls: [
      answer('["はい、進めて", "テストも足して", "はい、進めて", 3]'),
      answer('```json\n["a", "b", "c", "d"]\n```'),
      answer('候補です：["a\\n\\t b ", "　全角　", "", " ", "a b", null, {"x": 1}]。'),
      answer(`["${"x".repeat(210)}"]`),
      answer(JSON.stringify([`${"x".repeat(199)}😀😀`])),
      answer(`["${HALF}", "a${LOW}"]`),
      answer("no idea"),
      answer("[not json]"),
      answer("] ["),
      answer('{"a": [1]}'),
      answer(3),
      answer([]),
      JSON.stringify({ type: "result" }),
      "null",
      "garbage",
      "",
    ].map((stdout, i) => say(i, [reply(`a${i}`, "直しました。")], { run: () => stdout })),
  },
  {
    name: "failures",
    about: "Why Claude Code failed, in its own words. A failure is not kept.",
    session,
    calls: [
      { killed: true },
      { tooLarge: true, stdout: "[" },
      { code: "ENOENT" },
      { code: 127, stderr: "sh: claude: not found" },
      { stderr: "Invalid API key\nmore" },
      failed("Invalid API key · Please run /login"),
      failed("You've hit your limit\nmore"),
      failed(api({ type: "overloaded_error", message: "Overloaded" })),
      failed(`Failed to authenticate. ${EXPIRED}`),
      failed(`${EXPIRED} · Please run /login`),
      failed("API Error: 529 {oops}\nmore"),
      failed(api({ type: "x" })),
      failed(api({ message: " " })),
      failed("API Error: x {} API Error: 5 {\"error\":{\"message\":\" $& 二つめ \"}}"),
      failed(undefined),
      failed(""),
      failed(3),
      { stdout: "null" },
      { stdout: "[1]" },
      { ...failed("in the JSON"), stderr: "on stderr\nmore" },
      { ...failed("in the JSON"), stderr: "\n" },
      { stdout: "not json\nmore" },
      { stderr: `${"長".repeat(199)}😀` },
      { code: 3 },
    ].map((o) => say(1, FIXED, fails(o))),
  },
  {
    name: "history",
    about: "What the person sent after a reply is recorded with the next prediction, which has it as an example.",
    session,
    run: answers("マージして", "テストを足して"),
    calls: [
      { method: "history" },
      say(1, FIXED),
      say(2, [...FIXED, user("テストを足して"), reply("r2", "足しました。")]),
      say(3, [...FIXED, user("テストを足して"), reply("r2", "足しました。"), user("ありがとう。\npush して"), reply("r3", "push しました。")]),
      { method: "history" },
      { method: "clearHistory" },
      { method: "history" },
      { method: "clearHistory" },
      say(4, [...FIXED, user(" マージ\nして "), reply("r4", "しました。")]),
    ],
  },
  {
    name: "history-not-recorded",
    about: "Nothing is recorded while the reply is not answered, or when the conversation has it no longer.",
    session,
    run: answers("マージして"),
    calls: [
      say(5, FIXED),
      // Other settings: the same reply, at the same time and at a later one.
      say(5, FIXED, { settings: { count: 2 } }),
      say(6, FIXED, { settings: { count: 4 } }),
      say(4, FIXED, { settings: { count: 5 } }),
      say(7, [user("別の話"), reply("n", "はい。")]),
      // The last reply ends as the one kept.
      say(8, [user("別の話"), reply("n", "はい。"), user("ok"), reply("n2", "はい。")]),
    ],
  },
  {
    name: "learn-off",
    about: "With learn off, the history is neither used nor written.",
    session,
    settings: { learn: false },
    files: { "history.json": { examples: [example()], pending: { [SID]: { cwd: CWD, at: 1, reply: "直しました。", prompts: ["マージして"] } } } },
    run: answers("push して"),
    calls: [say(2, [user("直して"), reply("r1", "直しました。"), user("マージして"), reply("r2", "マージしました。")]), { method: "history" }],
  },
  {
    name: "examples",
    about: "Eight examples: the newest of the session's folder, then those of other folders, each cut.",
    session,
    files: {
      "history.json": {
        examples: [
          ...Array.from({ length: 9 }, (_, i) => example({ cwd: "/work/other", at: i, sent: `ほか ${i}`, picked: null })),
          example({ at: 20, reply: `😀${"r".repeat(299)}`, prompts: ["a", `${"p".repeat(118)}😀p`, 'c"\n\u0001'], sent: `${"s".repeat(299)}😀`, picked: 1 }),
          example({ at: 21, prompts: [], picked: null }),
          example({ at: 22, picked: 1 }),
        ],
        pending: {},
      },
    },
    run: answers("はい"),
    calls: [say(30, FIXED), say(30, FIXED, { session: { cwd: "/work/new", sessionId: SID }, settings: { count: 1 } })],
  },
  {
    name: "history-full",
    about: "The newest examples and sessions are kept, the oldest go.",
    session,
    files: {
      "history.json": {
        examples: Array.from({ length: HISTORY_MAX }, (_, i) => example({ at: i, sent: `m${i}` })),
        pending: {
          ...Object.fromEntries(Array.from({ length: PENDING_MAX }, (_, i) => [`s${i}`, { cwd: CWD, at: i, reply: "r", prompts: [] }])),
          [SID]: { cwd: CWD, at: HISTORY_MAX, reply: "直しました。", prompts: ["マージして"] },
        },
      },
    },
    run: answers("push して"),
    calls: [say(HISTORY_MAX + 1, [user("直して"), reply("r1", "直しました。"), user("マージして"), reply("r2", "マージしました。")]), { method: "history" }],
  },
  {
    name: "history-odd",
    about: "What is not of the history's shape is left out, and goes with the next writing.",
    session,
    files: {
      "history.json": {
        examples: [example(), null, 3, { cwd: 1 }, example({ picked: 1.5 }), { ...example(), sent: undefined }, { ...example(), prompts: ["a", 1] }, { ...example({ at: 2.5, picked: null }), more: 1 }],
        pending: { a: { cwd: "/w" }, b: null, c: { cwd: "/w", at: 3, reply: "r", prompts: [], more: true } },
        more: 1,
      },
    },
    run: answers("はい"),
    calls: [{ method: "history" }, say(1, FIXED)],
  },
  ...Object.entries({ list: "[]", null: "null", number: "3", "examples-not-a-list": '{"examples":{},"pending":[]}', "no-pending": '{"examples":[]}' }).map(([name, file]) => ({
    name: `history-${name}`,
    session,
    files: { "history.json": file },
    run: answers("はい"),
    calls: [{ method: "history" }, say(1, FIXED)],
  })),
  {
    name: "history-kept-before",
    about: "A history that 1.3 wrote, with halves of emojis it cut: the reply is found again, and what was sent after it recorded.",
    session,
    files: {
      // The reply below, as 1.3 keeps it: its last 600 characters begin with the second half of an emoji.
      "history.json": `{"examples":[{"cwd":"/work/app","at":1,"reply":"…${LOW}です","prompts":["a${HALF}…"],"sent":"${HALF}…","picked":1}],"pending":{"${SID}":{"cwd":"/work/app","at":1798070400000,"reply":"…${LOW}${"z".repeat(599)}","prompts":["はい"]}}}`,
    },
    run: answers("はい"),
    calls: [
      { method: "history" },
      say(1798070500000, [user("直して"), reply("k1", `長い返答${"y".repeat(50)}😀${"z".repeat(599)}`), user(`${"s".repeat(1999)}😀`), reply("k2", `${"y".repeat(50)}😀${"w".repeat(599)}`)]),
    ],
  },
] satisfies Scene[];
