// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the methods answer when no AI runs: what is refused, and the meetings that are kept (npm run samples). The
// meetings that go on are test/record.ts's: claude, codex and agy do not run with ctx.exec.
import type { Scene, SceneCall } from "../../test/samples.ts";

const OPUS = { agent: "claude", model: "opus", modelLabel: "Opus", effort: "medium" };
const GPT = { agent: "codex", model: "gpt-5.4", modelLabel: "GPT-5.4", effort: "" };
const AGY = { agent: "antigravity", model: "gemini-4-neon", modelLabel: "Gemini 4 Neon", effort: "low" };
const good = { topic: "議題", participants: [OPUS, GPT], router: OPUS, minutesWriter: AGY };

const A = "0a4f1c52-8b3d-4e6f-9a7b-1c2d3e4f5a6b";
const B = "1b5f2d63-9c4e-4f70-8b8c-2d3e4f5a6b7c";
const NONE = "ffffffff-ffff-4fff-8fff-ffffffffffff";
const file = (id: string) => `meetings/${id}.json`;
const AT = Date.UTC(2026, 11, 1);

const participant = (n: number, over: object = {}) => ({
  id: `p${n}`, ...(n === 1 ? OPUS : GPT), name: n === 1 ? "Opus" : "GPT-5.4", colorIndex: n - 1, status: "active", consecutiveFailures: 0, turnCount: 3, researching: null, ...over,
});

const finished = (id: string, over: object = {}) => ({
  id, topic: "社内ツールを書き直すべきか", createdAt: AT, updatedAt: AT + 600_000, finishedAt: AT + 600_000, durationMinutes: 15, maxTurns: 80,
  participants: [participant(1), participant(2, { status: "departed", departedReason: "使用量の上限" })],
  router: OPUS, minutesWriter: GPT, status: "finished", elapsedMs: 540_000, runningSince: null, aiTurnCount: 6, researchCount: 1, manualPaused: false, handRaised: null, paused: false,
  wrapUpRequested: true, speakingParticipantIds: [], generatingMinutes: false, lastSpeakerId: "p1", consecutiveSpeakCount: 1, mentionChainCount: 0, openingDoneIds: ["p1", "p2"], closingDoneIds: ["p1"],
  openingPrompts: { p1: "問い" }, pendingResearch: {},
  entries: [
    { seq: 1, kind: "ai", participantId: "p1", at: AT, stage: "opening", phase: "early", speech: "調べます", monologue: null, researchQuery: "事例" },
    { seq: 2, kind: "system", at: AT + 1, text: "GPT-5.4 が退席しました（使用量の上限）。", participantId: "p2" },
    { seq: 3, kind: "human", at: AT + 2, text: "予算は？" },
    { seq: 4, kind: "ai", participantId: "p1", at: AT + 3, stage: "discussing", phase: "mid", speech: null, monologue: "うーん", sources: ["https://a.example/"] },
    { seq: 5, kind: "ai", participantId: "p1", at: AT + 4, stage: "closing", speech: "以上です", monologue: null },
  ],
  minutes: "## 合意点\n- 小さく試す", ...over,
});

const without = (o: object, ...keys: string[]) => Object.fromEntries(Object.entries(o).filter(([k]) => !keys.includes(k)));
const start = (params: SceneCall["params"]): SceneCall => ({ method: "start", params });

export default [
  {
    name: "refused",
    about: "What start says of settings it does not take",
    calls: [
      { method: "list", params: {} },
      ...[
        [], null, "x", {}, { topic: 3 }, { topic: " \n　" }, { ...good, topic: "あ".repeat(4001) }, { ...good, topic: `${"😀".repeat(4000)}  a` },
        { ...good, durationMinutes: "15" }, { ...good, durationMinutes: 0.4 }, { ...good, durationMinutes: 181 }, { ...good, durationMinutes: 180.5 }, { ...good, maxTurns: 3 }, { ...good, maxTurns: 501 }, { ...good, maxTurns: true },
        { ...good, participants: undefined }, { ...good, participants: [OPUS] }, { ...good, participants: Array(6).fill(OPUS) }, { ...good, participants: [OPUS, null] }, { ...good, participants: [AGY, OPUS] }, { ...good, participants: [OPUS, { model: "x" }] },
        { ...good, router: undefined }, { ...good, router: AGY }, { ...good, router: [] }, { ...good, minutesWriter: null }, { ...good, minutesWriter: { agent: "gemini" } },
      ].map(start),
      { method: "list" },
    ],
  },
  {
    name: "no-such-meeting",
    calls: ["get", "send", "handRaise", "pause", "resume", "wrapUp", "rejoin", "retryMinutes", "remove"].flatMap((method): SceneCall[] =>
      [undefined, null, {}, { id: 3 }, { id: "../x" }, { id: NONE.toUpperCase() }, { id: NONE }].map((params) => ({ method, params: params as SceneCall["params"] })),
    ),
  },
  {
    name: "finished",
    about: "What can be done with a finished meeting, and one is removed",
    files: { [file(A)]: finished(A), [file(B)]: finished(B, { updatedAt: AT + 700_000, topic: "別の議題" }) },
    now: AT + 900_000,
    calls: [
      { method: "list" },
      { method: "get", params: { id: A } },
      ...[-1, 0, 2.9, 5, "3", null].map((afterSeq): SceneCall => ({ method: "get", params: { id: A, afterSeq } })),
      { method: "send", params: { id: A, text: "まだある" } },
      { method: "retryMinutes", params: { id: A } },
      ...["pause", "resume", "wrapUp"].map((method): SceneCall => ({ method, params: { id: A } })),
      { method: "handRaise", params: { id: A, raised: true, source: "button" } },
      { method: "rejoin", params: { id: A } },
      { method: "rejoin", params: { id: A, participantId: "p1" } },
      { method: "rejoin", params: { id: A, participantId: "p2" }, now: AT + 1_000_000 },
      { method: "list" },
      { method: "remove", params: { id: B } },
      { method: "remove", params: { id: B } },
      { method: "get", params: { id: B } },
      { method: "list" },
    ],
  },
  {
    name: "files-on-disk",
    about: "Files that are no meeting are left as they are; halves of a surrogate pair and fields that are not there are read",
    files: {
      [file(A)]: JSON.stringify(finished(A, { topic: "絵文字の途中 \ud83d", minutes: "\ude00 末尾" })),
      [file(B)]: without(finished(B), "finishedAt", "openingDoneIds", "closingDoneIds", "openingPrompts", "pendingResearch", "mentionChainCount", "consecutiveSpeakCount", "lastSpeakerId"),
      [file("2b5f2d63-9c4e-4f70-8b8c-2d3e4f5a6b7c")]: "{ not json",
      [file("3b5f2d63-9c4e-4f70-8b8c-2d3e4f5a6b7c")]: "null",
      [file("4b5f2d63-9c4e-4f70-8b8c-2d3e4f5a6b7c")]: finished(A),
      [file("5b5f2d63-9c4e-4f70-8b8c-2d3e4f5a6b7c")]: { id: "5b5f2d63-9c4e-4f70-8b8c-2d3e4f5a6b7c", topic: "項目が無い" },
      [file("NOT-AN-ID")]: finished(A),
      "meetings/notes.txt": "メモ",
    },
    calls: [
      { method: "list" },
      { method: "get", params: { id: A } },
      { method: "get", params: { id: B, afterSeq: 4 } },
      { method: "get", params: { id: "2b5f2d63-9c4e-4f70-8b8c-2d3e4f5a6b7c" } },
      { method: "remove", params: { id: "2b5f2d63-9c4e-4f70-8b8c-2d3e4f5a6b7c" } },
    ],
  },
] satisfies Scene[];
