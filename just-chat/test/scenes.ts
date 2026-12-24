// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The calls whose answers are kept as samples (test/samples/), which the daemon part in Rust is checked against.
import type { Scene, SceneCall } from "../../test/samples.ts";

const NOW = Date.UTC(2026, 11, 24);
const A = "0b8e7c1a-1111-4222-8333-944445555666";
const B = "1c9f8d2b-2222-4333-9444-a55556666777";
const C = "2da09e3c-3333-4444-a555-b66667777888";
/** Of no chat. */
const D = "3eb1af4d-4444-4555-b666-c77778888999";

/** The id of the chat that the call at `n` made. */
const made = (answers: unknown[], n = 0) => (answers[n] as { id: string }).id;
const list: SceneCall = { method: "list" };
const chat = (id: string, more: Record<string, unknown> = {}) => ({ id, agent: "claude", createdAt: NOW - 1000, ...more });

/** Every method, on the chat `id`. */
const every = (id: unknown): SceneCall[] => [
  { method: "open", params: { id } },
  { method: "attach", params: { id, sessionId: "s1" } },
  { method: "rename", params: { id, title: "題" } },
  { method: "startRemove", params: { id } },
  { method: "cancelRemove", params: { id } },
  { method: "remove", params: { id } },
];

export default [
  {
    name: "create-and-list",
    about: "A chat is made with an empty folder; the list has the newest first, and those of one time as they were made.",
    now: NOW,
    calls: [
      list,
      { method: "create", params: { agent: "claude", model: "sonnet", effort: "low" } },
      { method: "create", params: { agent: "codex", title: "  買い物の\n相談 " }, now: NOW + 2 },
      { method: "create", params: { agent: "antigravity", title: "", unknown: 1 } },
      { method: "create", params: { agent: "claude", model: "default", effort: "max", title: 5 }, now: NOW + 1 },
      { method: "create", params: { agent: "claude", model: "fable", effort: "xhigh", title: null } },
      { method: "list", params: {} },
      { method: "open", params: (a) => ({ id: made(a, 2) }) },
    ],
  },
  {
    name: "create-refused",
    about: "What create does not know is refused, and nothing is written.",
    now: NOW,
    calls: [
      { method: "create" },
      { method: "create", params: "claude" },
      { method: "create", params: ["claude"] },
      { method: "create", params: {} },
      { method: "create", params: { agent: "gemini" } },
      { method: "create", params: { agent: ["claude"] } },
      { method: "create", params: { agent: "claude", model: "gpt" } },
      { method: "create", params: { agent: "claude", model: null } },
      { method: "create", params: { agent: "claude", model: "" } },
      { method: "create", params: { agent: "claude", effort: "huge" } },
      { method: "create", params: { agent: "claude", effort: null } },
      { method: "create", params: { agent: "gemini", model: "gpt", effort: "huge" } },
      list,
    ],
  },
  {
    name: "attach",
    about: "The session of a chat is kept, and another in its place; an id that is no word is refused before the chat is looked for.",
    now: NOW,
    files: { "chats.json": { chats: [chat(A), chat(B)] } },
    calls: [
      { method: "attach", params: { id: A, sessionId: D } },
      { method: "open", params: { id: A } },
      { method: "attach", params: { id: A, sessionId: "thread_2-x" } },
      { method: "attach", params: { id: A, sessionId: "a".repeat(128) } },
      { method: "attach", params: { id: A, sessionId: "a".repeat(129) } },
      ...["../x", "", "a b", "セッション", "s1\n", 3, null].map((sessionId): SceneCall => ({ method: "attach", params: { id: A, sessionId } })),
      { method: "attach", params: { id: A } },
      { method: "attach", params: { id: "..", sessionId: "../x" } },
      { method: "attach" },
      list,
    ],
  },
  {
    name: "rename",
    about: "A title is kept on one line, of 200 characters at most (not UTF-16 units); an empty one takes the name away.",
    now: NOW,
    files: { "chats.json": { chats: [chat(A), chat(B, { title: "そのまま" })] } },
    calls: [
      ...[
        "  旅行の\n計画  ",
        "\u3000全角\u3000\u00a0の\t\r\n空白\ufeff",
        "\u0085消えない\u200b空白\u0085",
        "あ".repeat(300),
        "👩‍💻".repeat(100),
        `${"a".repeat(199)} b`,
      ].map((title): SceneCall => ({ method: "rename", params: { id: A, title } })),
      // Cut after a space: read again, it has none.
      { method: "open", params: { id: A } },
      { method: "rename", params: { id: A, title: ' "\\ </script> \u2028' } },
      { method: "rename", params: { id: A, title: " " } },
      { method: "rename", params: { id: B, title: "" } },
      { method: "rename", params: { id: B, title: "" } },
      ...[5, null, ["題"]].map((title): SceneCall => ({ method: "rename", params: { id: A, title } })),
      { method: "rename", params: { id: A } },
      { method: "rename", params: { id: "..", title: 5 } },
      list,
    ],
  },
  {
    name: "remove",
    about: "A chat goes with its folder and all in it; the folders of the others are left, also those of no chat.",
    now: NOW,
    files: {
      "chats.json": { chats: [chat(A, { sessionId: "s1" }), chat(B), chat(C)] },
      [`chats/${A}/left.txt`]: "x",
      [`chats/${A}/notes/deep/a.md`]: "# a\n",
      [`chats/${B}/left.txt`]: "y",
      [`chats/${D}/left.txt`]: "z",
      "other.json": { kept: true },
    },
    calls: [
      { method: "remove", params: { id: A } },
      { method: "remove", params: { id: A } },
      // Its folder is gone already.
      { method: "remove", params: { id: C } },
      // A folder of no chat of the list.
      { method: "remove", params: { id: D } },
      list,
      { method: "remove", params: { id: B } },
      list,
    ],
  },
  {
    name: "removing",
    about: "A removal that began is told for a minute, and keeps the chat from being used or removed by another; given up, or forgotten after it, the chat is as before.",
    now: NOW,
    calls: [
      { method: "create", params: { agent: "claude" } },
      { method: "attach", params: (a) => ({ id: made(a), sessionId: "s1" }) },
      { method: "startRemove", params: (a) => ({ id: made(a) }) },
      list,
      { method: "open", params: (a) => ({ id: made(a) }) },
      { method: "attach", params: (a) => ({ id: made(a), sessionId: "s2" }) },
      { method: "startRemove", params: (a) => ({ id: made(a) }) },
      { method: "rename", params: (a) => ({ id: made(a), title: "途中" }) },
      { method: "cancelRemove", params: (a) => ({ id: made(a) }) },
      { method: "cancelRemove", params: (a) => ({ id: made(a) }) },
      { method: "attach", params: (a) => ({ id: made(a), sessionId: "s2" }) },
      { method: "startRemove", params: (a) => ({ id: made(a) }) },
      { ...list, now: NOW + 59_999 },
      { method: "attach", params: (a) => ({ id: made(a), sessionId: "s3" }) },
      { ...list, now: NOW + 60_000 },
      { method: "attach", params: (a) => ({ id: made(a), sessionId: "s3" }) },
      { method: "startRemove", params: (a) => ({ id: made(a) }) },
      { method: "remove", params: (a) => ({ id: made(a) }) },
      { method: "startRemove", params: (a) => ({ id: made(a) }) },
      { method: "cancelRemove", params: (a) => ({ id: made(a) }) },
    ],
  },
  {
    name: "ids",
    about: "An id that is not one of a chat is refused by every method, and changes nothing.",
    now: NOW,
    files: { "chats.json": { chats: [chat(A)] }, [`chats/${A}/`]: null },
    calls: [
      ...["..", "../chats.json", "", A.toUpperCase(), `${A}\n`, 3, null].flatMap(every),
      ...every(D),
      { method: "open" },
      { method: "open", params: [A] },
      { method: "remove", params: A },
      list,
    ],
  },
  {
    name: "kept-before",
    about: "The file as 1.2 leaves it, with and without what is optional; what is no chat is dropped, and is gone at the next change.",
    now: NOW,
    files: {
      "chats.json": {
        chats: [
          chat(A, { title: "計画", model: "opus", effort: "high", sessionId: "s1", removingAt: NOW - 30_000 }),
          chat(B, { agent: "codex", createdAt: NOW - 10, sessionId: "t-1", removingAt: NOW - 60_000 }),
          chat(C, { agent: "antigravity", createdAt: NOW - 10.5, removingAt: NOW + 1 }),
          // Dropped whole.
          { id: "x", agent: "claude", createdAt: 1 },
          { agent: "claude", createdAt: 1 },
          chat(D, { agent: "gemini" }),
          chat(D, { createdAt: "2026-12-24" }),
          chat(D, { createdAt: null }),
          null,
          [A],
          "chat",
          // Kept without what is not right in it.
          chat(D, { createdAt: 5, title: 3, model: "nope", effort: "nope", sessionId: "../x", removingAt: "now", cwd: "/", more: 1 }),
          // One id twice: the first is the one that is found.
          chat(A, { createdAt: NOW, title: "  2 つめ \n の題 " }),
        ],
        version: 9,
      },
      [`chats/${A}/a.txt`]: "a",
    },
    calls: [
      list,
      ...[A, B, C, D].map((id): SceneCall => ({ method: "open", params: { id } })),
      { method: "attach", params: { id: A, sessionId: "s2" } },
      { method: "attach", params: { id: B, sessionId: "t-2" } },
      { method: "attach", params: { id: C, sessionId: "u-1" } },
      { method: "cancelRemove", params: { id: A } },
      { method: "rename", params: { id: D, title: "名前" } },
      { method: "remove", params: { id: A } },
      list,
      { method: "create", params: { agent: "claude" } },
      list,
    ],
  },
  ...Object.entries({ cut: `{"chats":[{"id":"${A}"`, empty: "", "with-bom": '\ufeff{"chats":[]}' }).map(
    ([name, text]): Scene => ({
      name: `broken-${name}`,
      about: "A file that is no JSON: every method says so, and leaves the file and the folders as they are.",
      now: NOW,
      files: { "chats.json": text, [`chats/${A}/a.txt`]: "a" },
      calls: [list, { method: "create", params: { agent: "gemini" } }, { method: "create", params: { agent: "claude" } }, ...every(A), ...every(".."), list],
    }),
  ),
  ...Object.entries({ array: "[]", object: '{"chats":{}}', nothing: "null", text: '"chats"' }).map(
    ([name, text]): Scene => ({
      name: `other-json-${name}`,
      about: "JSON that is no list of chats is taken for an empty one: only a change that is made writes over it.",
      now: NOW,
      files: { "chats.json": text },
      calls: [list, { method: "open", params: { id: A } }, { method: "rename", params: { id: A, title: "題" } }, { method: "create", params: { agent: "claude" } }, list],
    }),
  ),
  {
    name: "unreadable",
    about: "A file that cannot be read (here a folder) is an error for the log, and is left.",
    now: NOW,
    files: { "chats.json/": null },
    calls: [list, { method: "open", params: { id: A } }, { method: "create", params: { agent: "claude" } }, { method: "remove", params: { id: A } }],
  },
] satisfies Scene[];
