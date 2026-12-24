// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the methods answer when no agent runs: what is refused, and the answers that are kept (npm run samples). The peeks
// that ask an agent are test/record.ts's: the agents do not run with ctx.exec.
import type { Scene, SceneCall } from "../../test/samples.ts";

const NOW = Date.UTC(2026, 11, 24, 3);
const ACCOUNT = "0f8fad5b-d9cb-469f-a165-70867728950e";

const session = (sessionId: string) => ({ cwd: "/work/app", sessionId });
const saved = (question: string, at: number) => ({ question, answer: `${question || "いま"}の答え`, at });
const answers = (sessionId: string) => `answers/${sessionId}.json`;
const peek = (params: SceneCall["params"], over: Partial<SceneCall> = {}): SceneCall => ({ method: "peek", params, ...over });
const history = (params?: SceneCall["params"], over: Partial<SceneCall> = {}): SceneCall => ({ method: "history", ...(params === undefined ? {} : { params }), ...over });
const cancel = (params?: SceneCall["params"]): SceneCall => ({ method: "cancel", ...(params === undefined ? {} : { params }) });

export default [
  {
    name: "refused",
    about: "peeks that ask no agent, for what the browser sent is not right",
    now: NOW,
    session: session("s1"),
    calls: [
      peek({ waiter: "w1" }, { session: null }),
      peek({ waiter: "w1" }, { session: session("../s1") }),
      peek({ waiter: "w1" }, { session: session("") }),
      ...[undefined, null, "w1", [], {}, { waiter: 1 }, { waiter: "" }, { waiter: "../x" }, { waiter: "x".repeat(129) }].map((p) => peek(p as SceneCall["params"])),
      ...[1, null, "x".repeat(1001), `${"x".repeat(999)}😀`, " ".repeat(1001)].map((question) => peek({ waiter: "w1", question })),
      ...[1, null, "", "a b", "あ", "x".repeat(101), "m\n"].map((model) => peek({ waiter: "w1", model })),
      ...[1, null, "", "../x", "Home", "home\n", ACCOUNT.toUpperCase(), ACCOUNT.slice(1)].map((account) => peek({ waiter: "w1", account })),
      // The first that is not right is told.
      peek({ waiter: "w1", question: 1, model: 1, account: 1 }),
      peek({ waiter: "w1", model: 1, account: 1 }),
      ...[undefined, null, {}, { waiter: 1 }, "w1"].map((p) => cancel(p as SceneCall["params"])),
      cancel({ waiter: "w1" }),
      cancel({ waiter: "../x" }),
    ],
  },
  {
    name: "history",
    about: "the answers that are kept, by the ids of the session",
    now: NOW,
    session: session("s2"),
    files: {
      "x.json": { peeks: [saved("外", 5)] },
      [answers("s1")]: { peeks: Array.from({ length: 50 }, (_, i) => saved(`前${i}`, 2 * i)) },
      [answers("s2")]: { peeks: [saved("今", 1), saved("", 98)] },
      [answers("s3")]: { peeks: [saved("", 98.5), saved("同じ時刻 1", 98), saved("同じ時刻 2", 98)] },
    },
    calls: [
      history(),
      history(null),
      history({}),
      history({ previousSessionIds: [] }),
      history({ previousSessionIds: ["s1"] }),
      history({ previousSessionIds: ["../x", "s1", 7, null, "s1", "s2", "s9"] }),
      history({ previousSessionIds: ["s3"] }),
      ...["s1", null, 1, {}].map((previousSessionIds) => history({ previousSessionIds })),
      history({}, { session: session("s3") }),
      history({}, { session: session("s9") }),
      history({}, { session: null }),
      history({}, { session: session("../s1") }),
    ],
  },
  {
    name: "history-odd-files",
    about: "files that are not of the shape the plugin writes: nothing of them is given, and they stay as they are",
    now: NOW,
    session: session("s1"),
    files: {
      [answers("cut")]: '{"peeks":[{"question":"","answer":"途中で切れた',
      [answers("empty")]: "",
      [answers("null")]: "null",
      [answers("list")]: [saved("", 1)],
      [answers("no-list")]: { peeks: { a: saved("", 1) } },
      [answers("some")]: {
        peeks: [null, 1, "a", [], {}, saved("残る", 3), { question: "", answer: "at が無い" }, { question: "", at: 2, answer: 1 }, { answer: "", at: 1 }, { question: "", answer: "", at: "1" }, { ...saved("余り", 2), more: true }],
        more: 1,
      },
    },
    calls: ["cut", "empty", "null", "list", "no-list", "some"].map((id) => history({}, { session: session(id) })),
  },
] satisfies Scene[];
