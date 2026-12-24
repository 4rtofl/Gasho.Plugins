// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Records what the daemon part in TypeScript does with claude and codex, which the samples (test/samples.ts) cannot: it
// runs them itself, not with ctx.exec, and a meeting goes on by itself, with time. The daemon part in Rust is checked
// against both files (test/table.rs, test/meetings.rs), and this goes with the TypeScript.
//
//   node --disable-warning=ExperimentalWarning conversession/test/record.ts [--check]
//
// - fixtures/table.json: what the functions that only read or make a text give
// - fixtures/meetings/<name>.json: whole meetings by a clock of their own, with every command and every call of a method
import assert from "node:assert/strict";
import crypto from "node:crypto";
import fs from "node:fs";
import { syncBuiltinESMExports } from "node:module";
import os from "node:os";
import path from "node:path";
import { mock } from "node:test";
import type { MinutesModelConfig, ModelConfig } from "../src/types.ts";

let uuids = 0;
crypto.randomUUID = () => `00000000-0000-4000-8000-${String(++uuids).padStart(12, "0")}` as const;
syncBuiltinESMExports();

const types = await import("../src/types.ts");
const agy = await import("../src/daemon/agy.ts");
const cli = await import("../src/daemon/cli.ts");
const codexModels = await import("../src/daemon/codex-models.ts");
const { detectMentionedParticipant, MeetingEngine } = await import("../src/daemon/engine.ts");
const prompts = await import("../src/daemon/prompts.ts");
const store = await import("../src/daemon/store.ts");

const FIXTURES = path.join(import.meta.dirname, "fixtures");
const NOW = Date.UTC(2026, 11, 24);

// ---- the table ----

const rows: string[] = [];
/** The meetings the rows are of, each written once: a row has {"meeting": <the how manieth>} in its place. */
const meetings: string[] = [];
function named(v: unknown): unknown {
  if (typeof v !== "object" || v === null || !("entries" in v) || !("participants" in v)) return v;
  const text = JSON.stringify(v);
  if (!meetings.includes(text)) meetings.push(text);
  return { meeting: meetings.indexOf(text) };
}
/** One row: `undefined` is written as null at the top, and left out inside. */
const row = (fn: string, args: unknown[], out: unknown) => rows.push(JSON.stringify({ fn, args: args.map(named), out: out ?? null }));
const jsonl = (...events: object[]) => events.map((e) => JSON.stringify(e)).join("\n");
const said = (text: string) => ({ type: "item.completed", item: { id: "item_0", type: "agent_message", text } });
const DONE = { type: "turn.completed", usage: {} };

async function table(): Promise<void> {
  for (const web of [false, true])
    for (const c of [{ model: "", effort: "" }, { model: "opus", effort: "high" }, { model: 'gpt "5"', effort: "x\"y\\z" }]) {
      row("claudeArgs", [c, web], cli.claudeArgs(c, web));
      row("codexArgs", [c, web], cli.codexArgs(c, web));
    }

  const messages = [
    "", "network hiccup", "HTTP 401 unauthorized", "code 4011", "x401", "a_401", "Not logged in · Please run /login", "you are not logged into it", "LOGIN REQUIRED",
    "please login", "Please log in", "please  log in", "authentication_error", "Authentication failed", "Unauthenticated", "invalid API key", "token expired", "Session expired.",
    "ログインしてください", "認証に失敗しました", "You've hit your usage limit", "(not your usage limit)", "Not your usage limit", "cannot your usage limit", "not your usage limit, usage limit",
    "usage limits", "rate limit exceeded", "Rate limited", "You've hit your limit", "You've hit your session limit · resets 3pm", "hit your very own limit", "hit your 5-hour limit",
    "out of usage", "out of extra usage", "out of the usage", "quota", "quotas", "too many requests", "limit reached", "429", "1429", "使用量が上限です", "使用量\nの上限", "利用上限に達しました",
    "認証 usage limit", "語usage limit語", "\u212aogin required",
  ];
  for (const m of messages) row("classifyErrorMessage", [m], cli.classifyErrorMessage(m));
  for (const m of ["", "  \n\t\n", "WARNING: a\n  b  \nc", "WARNING: a", "あ".repeat(200), "\ufeff x \u00a0\n", "\u0085x"]) row("shortReason", [m, "既定"], cli.shortReason(m, "既定"));

  const claudeOut = [
    "", " \n ", "null", "3", "[]", "{}", "not json", '"text"', '{"result":" "}', '{"result":"ok"}', '{"result":3,"error":"why"}', 'warning\n{"result":"ok"}\n', '{"result":"a"}\n{"result":"b"}\nlast',
    '{"is_error":true}', '{"is_error":true,"result":"\\n  だめ  \\n次"}', '{"is_error":true,"error":"usage limit"}', '{"is_error":1,"result":"x"}', '{"is_error":true,"result":"Not logged in"}', "x\n5\n",
  ];
  for (const o of claudeOut) row("parseClaudeOutput", [o], cli.parseClaudeOutput(o));

  const error = { type: "error", message: "Reconnecting... 1/5" };
  const failed = { type: "turn.failed", error: { message: "stream disconnected" } };
  const item = (type: string) => ({ type: "item.completed", item: { type } });
  const codexOut = [
    "", "  ", "plain words\n", "[]", "3\nnull", "{}", jsonl(said("賛成です。"), DONE), jsonl(said("賛成です。")), jsonl(said(" "), DONE), jsonl(said("a"), said(" "), said("b")),
    jsonl(error, said("続けます"), DONE), jsonl(error, said("続けます")), jsonl(error, said("続けます"), failed), jsonl(error, DONE), jsonl(failed), jsonl({ type: "turn.failed", error: "x" }),
    jsonl({ type: "turn.failed", error: { message: "You've hit your usage limit." } }), jsonl(item("command_execution"), said("SECRET")), jsonl(said("前"), item("file_change")), jsonl(item("mcp_tool_call")),
    jsonl(item("web_search"), said("ok")), jsonl(item("web_search_call"), said("ok")), jsonl(item("reasoning"), item("plan"), item("todo_list"), item("ERROR"), said("ok")), jsonl(item("")),
    jsonl({ type: "exec_command_begin" }), jsonl({ type: "Shell_Call" }), jsonl({ type: "patch_apply_begin" }), jsonl({ item: [] }, { type: 3, item: { type: "agent_message", text: "t" } }),
    jsonl({ type: "x", item: { type: "agent_message", content: [{ text: "一" }, null, { text: 2 }, { text: "二" }] } }), `garbage\n${jsonl(said("ok"))}\r\n`, jsonl(error, item("command_execution")),
    jsonl({ type: "item.completed", item: { type: "agent_message", text: "" } }),
  ];
  for (const o of codexOut) for (const web of [false, true]) row("parseCodexOutput", [o, web], cli.parseCodexOutput(o, web));

  // How a run that failed is told: what proc.ts rejects with, as an ExecError of the SDK.
  const ends: { exitCode?: number; notFound?: boolean; killed?: boolean; stdout?: string; stderr?: string }[] = [
    { notFound: true }, { exitCode: 127 }, { exitCode: 3 }, { killed: true }, { killed: true, exitCode: 143 }, {}, { exitCode: 1, stderr: "network hiccup\nmore" }, { exitCode: 1, stderr: "529 overloaded_error", stdout: "said" },
    { exitCode: 1, stderr: "Not logged in" }, { exitCode: 1, stdout: "usage limit" }, { exitCode: 1, stdout: '{"is_error":true,"result":"Overloaded","duration_ms":401}', stderr: "401" },
    { exitCode: 1, stdout: '{"is_error":false,"result":"Overloaded"}', stderr: "why" }, { exitCode: 1, stdout: jsonl(error, failed), stderr: "Reading additional input" }, { exitCode: 1, stdout: jsonl(said("x")), stderr: "why" },
    { exitCode: 1, stdout: jsonl(item("command_execution")) }, { killed: true, stdout: jsonl(item("command_execution")) }, { killed: true, stdout: jsonl(item("web_search")) },
  ];
  for (const e of ends)
    for (const agent of ["claude", "codex"] as const)
      for (const web of [false, true]) {
        const outcome = await cli.runModelCli({
          config: { agent, model: "", modelLabel: "", effort: "" },
          prompt: "認証と使用量の上限",
          cwd: "/",
          timeoutMs: 60_000,
          allowWebSearch: web,
          run: () => Promise.reject(Object.assign(new Error("認証"), { killed: false, stdout: "", stderr: "", ...e, code: e.notFound ? "ENOENT" : e.exitCode })),
        });
        row("failedRun", [agent, web, 60_000, e], outcome);
      }

  const turns = [
    '```json\n{"speech":"なるほど","monologue":"本当に？","research":null}\n```', '```JSON {"speech":"a"}```', '前置き {"speech":"a"} 後ろ', '```\n```{"speech":"a"}', '```{"speech":"a"}', "plain", "}{", "{}", "[]", "{",
    '{"speech":null,"monologue":"怪しい"}', '{"speech":" ","monologue":""}', '{"speech":1}', '{"speech":"a","research":3}', '{"speech":"a","monologue":false}', '{"speech":" a\\n ","research":" 検索 "}',
    '{"speech":"a","speech":"b"}', '{"speech":"\\ud83d\\ude00"}', '[{"speech":"a"}]', '{"speech":"a"} {"speech":"b"}', '````{"speech":"a"}````',
    JSON.stringify({ speech: "a", sources: ["https://a.example/1", "ftp://bad", 3, " https://b.example ", "https://b.example/", "https://c.example/日本 語?q=あ#x", "https://d.example/4"] }),
    JSON.stringify({ speech: "a", sources: ["HTTP://EXAMPLE.com:80/a/../b", "https://日本.example/", "https://", "//x", "javascript:alert(1)"] }), JSON.stringify({ speech: "a", sources: "https://a.example" }), '{"speech":"a","sources":[]}',
  ];
  for (const t of turns) row("parseTurnJson", [t], cli.parseTurnJson(t));
  for (const t of ['{"next":" p2 ","prompt":" 疑って "}', '{"next":"p2"}', '{"next":"p2","prompt":3}', '{"next":" "}', '{"next":2}', "p2"]) row("parseRouterJson", [t], cli.parseRouterJson(t));
  for (const t of ['{"rewrite":false,"prompts":["A"]}', '{"rewrite":true,"prompts":["A"," ",3,"B ","C"]}', '{"rewrite":true,"prompts":["A"]}', '{"rewrite":true}', '{"rewrite":"true","prompts":["A","B"]}', "x"])
    row("parseOpeningRewriteJson", [t, 2], cli.parseOpeningRewriteJson(t, 2));
  const found = [
    '{"found":true,"summary":" 要約 ","sources":["https://example.com"]}', '{"summary":"要約"}', '{"summary":""}', "{}", '{"found":false,"sources":["https://a.example"]}', '{"summary":3}', '{"found":"yes","summary":[]}',
    "", "  ", "見つけた https://a.example/x）と「http://b.example/y」 https://a.example/x https://c.example] <https://d.example>", `長い${"文".repeat(700)}`, "https:// http://",
  ];
  for (const t of found) row("parseResearchJson", [t], cli.parseResearchJson(t));

  const labels = [["Opus 5.5", "opus"], ["opus", ""], ["", "sonnet-5"], ["", ""], ["Opus 4", "x"], ["Opusx", ""], ["GPT-5.4", "gpt-5.4"], [" HAIKU ", ""], ["GPT-5.4", ""], ["とても長い名前のモデルなので二十四字で切られるはず", ""]].map(([modelLabel = "", model = ""]) => ({ modelLabel, model }));
  row("assignDisplayNames", [labels], types.assignDisplayNames(labels));

  const base = {
    id: "00000000-0000-4000-8000-00000000000a",
    topic: "社内ツールを書き直すべきか",
    createdAt: NOW,
    updatedAt: NOW + 5,
    durationMinutes: 10,
    maxTurns: 20,
    participants: [
      { id: "p1", agent: "claude", model: "opus", modelLabel: "Opus", effort: "medium", name: "Opus", colorIndex: 0, status: "active", consecutiveFailures: 0, turnCount: 2, researching: null },
      { id: "p2", agent: "claude", model: "opus", modelLabel: "Opus", effort: "", name: "Opus 2", colorIndex: 1, status: "active", consecutiveFailures: 1, turnCount: 1, researching: { query: "事例", startedAt: NOW } },
      { id: "p3", agent: "codex", model: "gpt-5.4", modelLabel: "GPT-5.4", effort: "low", name: "GPT-5.4", colorIndex: 2, status: "departed", departedReason: "使用量の上限", consecutiveFailures: 0, turnCount: 0, researching: null },
    ],
    router: { agent: "claude", model: "haiku", modelLabel: "Haiku", effort: "low" },
    minutesWriter: { agent: "antigravity", model: "", modelLabel: "Antigravity", effort: "" },
    status: "discussing",
    elapsedMs: 60_000,
    runningSince: NOW,
    aiTurnCount: 3,
    researchCount: 1,
    manualPaused: false,
    handRaised: { source: "typing", updatedAt: NOW },
    paused: false,
    wrapUpRequested: false,
    speakingParticipantIds: ["p1"],
    generatingMinutes: false,
    lastSpeakerId: "p1",
    consecutiveSpeakCount: 1,
    mentionChainCount: 0,
    openingDoneIds: ["p1", "p2"],
    closingDoneIds: [],
    openingPrompts: { p1: "問い1", p2: "問い2" },
    pendingResearch: { p2: { query: "事例", found: true, summary: "3 社", sources: ["https://a.example/"], finishedAt: NOW } },
    entries: [
      { seq: 1, kind: "ai", participantId: "p1", at: NOW, stage: "opening", phase: "early", speech: "調べます", monologue: "たぶん\n速い", researchQuery: "事例" },
      { seq: 2, kind: "ai", participantId: "p2", at: NOW, stage: "opening", phase: "early", speech: null, monologue: "どうかな", sources: ["https://b.example/", "https://c.example/"] },
      { seq: 3, kind: "system", at: NOW, text: "GPT-5.4 が退席しました（使用量の上限）。", participantId: "p3" },
      { seq: 4, kind: "human", at: NOW, text: "予算は？" },
      { seq: 5, kind: "ai", participantId: "gone", at: NOW, stage: "discussing", phase: "mid", speech: "予算はこれ", monologue: null, sources: ["https://d.example/"] },
    ],
  } as unknown as import("../src/types.ts").Meeting;
  type Over = Partial<import("../src/types.ts").Meeting>;
  const meeting = (over: Over = {}) => structuredClone({ ...base, ...over });
  const variants: Over[] = [
    {},
    { entries: [], systemPausedReason: "restarted", paused: true, runningSince: null, handRaised: null, elapsedMs: 0 },
    { status: "finished", finishedAt: NOW + 9, minutes: "## 合意点", elapsedMs: 540_000, runningSince: null },
    { status: "minutes", minutesError: "時間切れ（120秒）", elapsedMs: 700_000, aiTurnCount: 30, researchCount: 7 },
  ];
  for (const v of variants) {
    const m = meeting(v);
    for (const now of [NOW - 1, NOW, NOW + 200_001]) {
      row("phaseOf", [m, now], types.phaseOf(m, now));
      row("remainingMs", [m, now], types.remainingMs(m, now));
      for (const p of m.participants) row("buildRouterPrompt", [m, [p.id], now], prompts.buildRouterPrompt(m, [p], now));
    }
    row("summaryOf", [m], store.summaryOf(m));
    for (const after of [0, 2, 9]) row("snapshotOf", [m, after, NOW + 1], store.snapshotOf(m, after, NOW + 1));
    row("buildMinutesPrompt", [m], prompts.buildMinutesPrompt(m));
    row("buildOpeningTurnPrompt", [m, "p2", "問い"], prompts.buildOpeningTurnPrompt(m, m.participants[1]!, "問い"));
    const research = [
      null,
      { query: "事例", found: true, summary: "3 社", sources: ["https://a.example/", "https://b.example/"], finishedAt: 1 },
      { query: "事例", found: false, summary: "", sources: [], finishedAt: 1 },
      { query: "事例", found: false, summary: "", sources: [], failure: "時間切れ（60秒）", finishedAt: 1 },
    ];
    for (const pendingResearch of research)
      for (const o of [{ routerPrompt: "反論して", isClosing: false, canResearch: true }, { routerPrompt: null, isClosing: false, canResearch: false }, { isClosing: true, canResearch: true }]) {
        const opts = { ...o, pendingResearch };
        row("buildDiscussionTurnPrompt", [m, "p1", NOW + 1_500, opts], prompts.buildDiscussionTurnPrompt(m, m.participants[0]!, NOW + 1_500, opts));
      }
  }
  row("buildRouterPrompt", [base, ["p1", "p2"], NOW], prompts.buildRouterPrompt(base, base.participants.slice(0, 2), NOW));
  for (const n of [2, 5]) row("buildOpeningRewritePrompt", ["議題\n2 行め", n], prompts.buildOpeningRewritePrompt("議題\n2 行め", n));
  row("buildResearchPrompt", ["題".repeat(600), "Opus", "事例"], prompts.buildResearchPrompt("題".repeat(600), "Opus", "事例"));

  const mentions: [string, "human" | string][] = [
    ["Opus 2 はどう思う？", "p3"], ["Opus はどう思う？", "p3"], ["opus、octopus", "p2"], ["octopus と opus2", "p3"], ["gpt-5.4 に聞きたい", "p1"], ["GPT-5.45", "p1"], ["Opus です", "p1"], ["Opus です。Opus 2 は？", "p1"],
    ["Opus 2 と Opus", "human"], ["だれか", "human"], ["", "human"], ["İOpus", "human"], ["😀Opus😀", "human"],
  ];
  for (const [text, by] of mentions) {
    const last = by === "human" ? { seq: 6, kind: "human", at: 1, text } : { seq: 6, kind: "ai", participantId: by, at: 1, stage: "discussing", speech: text, monologue: null };
    const m = meeting({ entries: [last, { seq: 7, kind: "system", at: 1, text: "Opus" }] as never });
    for (const pool of [["p1", "p2", "p3"], ["p2"]]) row("detectMentionedParticipant", [m, pool], detectMentionedParticipant(m, m.participants.filter((p) => pool.includes(p.id)))?.id);
  }

  const agyOut = [
    "", "\r⠋ Fetching available models...\r\x1b[0mgemini-4-neon-high             Gemini 4 Neon (High)\ngemini-4-neon-xhigh  Gemini 4 Neon (XHigh)\ngemini-4-neon-low  Gemini 4 Neon (Low)\ngemini-4-neon-low  Gemini 4 Neon (Low)\n",
    "gemini-pro   Orchestrator (Neon)\ngemini-pro   Other\nx-LOW \t (low)\none space\n-bad  Bad\nA.b_c-1  Name  with spaces\nmodel-max  Model (Max)\nm-high  M ( high )\n", "日本  Name\nid  \u001b[31;1mRed\u001b[0m\n",
  ];
  for (const o of agyOut) row("parseAgyModelsOutput", [o], agy.parseAgyModelsOutput(o));
  const pages: unknown[] = [
    null, {}, { data: 3 }, { data: [null, {}, { id: " " }, { id: " a ", displayName: " " }, { model: "m", id: "i", displayName: "M", hidden: true }, { model: "m", hidden: "true", displayName: "M", supportedReasoningEfforts: [{ reasoningEffort: "low" }, null, { reasoningEffort: "low" }, { effort: "x" }], defaultReasoningEffort: "low" }], nextCursor: " c " },
  ];
  for (const p of pages) row("parseAppServerModels", [p], codexModels.parseAppServerModels(p));
}

// ---- the meetings ----

const CLAUDE_OPUS: ModelConfig = { agent: "claude", model: "opus", modelLabel: "Opus", effort: "medium" };
const CLAUDE_SONNET: ModelConfig = { agent: "claude", model: "sonnet", modelLabel: "Sonnet", effort: "medium" };
const CODEX_GPT: ModelConfig = { agent: "codex", model: "gpt-5.4", modelLabel: "GPT-5.4", effort: "medium" };
const ROUTER: ModelConfig = { agent: "claude", model: "haiku", modelLabel: "Haiku", effort: "low" };
const WRITER: MinutesModelConfig = { agent: "claude", model: "opus", modelLabel: "Opus", effort: "high" };

type Kind = "rewrite" | "router" | "minutes" | "research" | "opening" | "closing" | "discussing";

/** How a CLI ends: with this on its stdout, or as said. Without tookMs, it takes a second (2 s for codex). */
interface Answer {
  stdout?: string;
  stderr?: string;
  exitCode?: number;
  notFound?: boolean;
  tookMs?: number;
}

interface Asked {
  kind: Kind;
  /** The how manieth of its kind, from 1. */
  n: number;
  command: string;
  /** Who speaks, by name. */
  who: string;
  prompt: string;
}

interface Ran {
  at: number;
  command: string;
  args: string[];
  stdin: string;
  timeoutMs: number;
  answer: Answer & { tookMs: number };
}

type Step = { at: number; method: string; params?: Record<string, unknown> } | { at: number; restart: true };

interface Scene {
  name: string;
  about: string;
  params?: Record<string, unknown>;
  /** What Math.random gives. */
  random?: number;
  answer?: (a: Asked) => Answer | string | undefined;
  /** By the time since the start, in ms, after `start` at 0. */
  steps?: Step[];
  /** How long it is watched. */
  forMs: number;
}

const ID = "00000000-0000-4000-8000-000000000001";
const turn = (speech: string | null, over: Record<string, unknown> = {}) => JSON.stringify({ speech, monologue: null, research: null, ...over });

function kindOf(prompt: string): Kind {
  if (prompt.includes("既定の問い（賛否を問う議題向け）")) return "rewrite";
  if (prompt.includes("ルーター（司会進行役）")) return "router";
  if (prompt.includes("あなたは会議の議事録担当です")) return "minutes";
  if (prompt.includes("公開 Web を調べています")) return "research";
  if (prompt.includes("今は「最初の一巡」です")) return "opening";
  if (prompt.includes("現在の段階：ラスト1周")) return "closing";
  return "discussing";
}

const outputOf = (command: string, text: string): string =>
  command === "claude" ? JSON.stringify({ type: "result", result: text }) : jsonl({ type: "thread.started", thread_id: "t-1" }, said(text), { type: "turn.completed" });

/** What each kind says when the scene has nothing for it. */
function usual(a: Asked): string {
  if (a.kind === "rewrite") return JSON.stringify({ rewrite: false, prompts: [] });
  if (a.kind === "router") return JSON.stringify({ next: a.n % 2 === 1 ? "p2" : "p1", prompt: a.n % 3 === 0 ? null : "反対の視点を出して" });
  if (a.kind === "minutes") return "\n## 合意点\n- 小さく試す\n";
  if (a.kind === "research") return JSON.stringify({ found: true, summary: "3 社が採用", sources: ["https://a.example/case"] });
  return turn(`${a.kind} ${a.n} の発言`, a.n % 2 === 0 ? { monologue: `独り言 ${a.n}` } : {});
}

const quota = jsonl({ type: "error", message: "You've hit your usage limit." });
const violation = jsonl({ type: "item.completed", item: { type: "command_execution", command: "cat secret.txt" } }, said(turn("SECRET")));
const get = (at: number, afterSeq?: number): Step => ({ at, method: "get", params: { id: ID, ...(afterSeq === undefined ? {} : { afterSeq }) } });
const on = (at: number, method: string, more: Record<string, unknown> = {}): Step => ({ at, method, params: { id: ID, ...more } });

const SCENES: Scene[] = [
  {
    name: "to-the-minutes",
    about: "A claude and a codex, from the opening round to the minutes, with no one there",
    params: { topic: "  社内ツールを Rust で書き直すべきか\n", durationMinutes: 15 },
    steps: [get(500), get(1_500), get(3_500), on(4_000, "start", { topic: "別の議題" }), get(6_500, 2), get(60_000), { at: 60_000, method: "list" }],
    forMs: 60_000,
  },
  {
    name: "searches",
    about: "Web searches go on while the others talk, and the AI that searched speaks next: one that finds, one that finds nothing, one that fails, one that runs a command",
    params: { maxTurns: 14, participants: [CLAUDE_OPUS, CODEX_GPT, CLAUDE_SONNET] },
    answer: ({ kind, n, prompt, command, who }) => {
      if (kind === "opening" && who !== "GPT-5.4") return turn(`${who} は調べてみます`, { research: `採用事例 ${who}` });
      if (kind === "router") return JSON.stringify({ next: "GPT-5.4", prompt: null });
      if (kind === "research") {
        if (command === "codex") return { stdout: jsonl({ type: "item.started", item: { type: "web_search" } }, ...violation.split("\n").map((l) => JSON.parse(l) as object)), tookMs: 5_300 };
        return n === 1 ? { stdout: outputOf(command, usual({ kind, n, prompt, command, who })), tookMs: 9_300 } : n === 2 ? { stdout: outputOf(command, '{"found":false}'), tookMs: 12_700 } : { tookMs: 70_000 };
      }
      if (prompt.includes("Web 検索の結果")) return turn("調べた結果です", { research: "もう一度", sources: n % 2 === 0 ? ["https://b.example"] : [] });
      return kind === "discussing" && (n === 4 || n === 8) ? turn("もう少し調べます", { research: `再検索 ${n}` }) : undefined;
    },
    steps: [get(5_100), get(12_400), get(20_100), get(40_100), get(90_100), get(180_000)],
    forMs: 180_000,
  },
  {
    name: "all-search",
    about: "With every AI searching, nobody speaks until one is back",
    params: { maxTurns: 6 },
    answer: ({ kind, n, command }) => (kind === "opening" ? turn("調べます", { research: "事例" }) : kind === "research" ? { stdout: outputOf(command, "https://a.example/x と https://b.example/y"), tookMs: n * 20_000 } : undefined),
    steps: [get(10_000), get(25_000), on(26_000, "pause"), get(35_000), on(50_000, "resume"), get(120_000)],
    forMs: 120_000,
  },
  {
    name: "hand-raised",
    about: "Typing pauses after the turn under way; the pause button holds when the box is cleared; a message goes on",
    params: { maxTurns: 8, participants: [CLAUDE_OPUS, CLAUDE_SONNET] },
    steps: [
      on(3_500, "handRaise", { raised: true, source: "typing" }), get(3_600), get(5_000), on(12_000, "pause"), on(13_000, "handRaise", { raised: false, source: "typing" }), get(14_000),
      on(20_000, "send", { text: "  人間からの意見です \n" }), get(21_500), on(22_100, "handRaise", { raised: true, source: "button" }), on(22_200, "handRaise", { raised: true, source: "typing" }),
      on(22_300, "handRaise", { raised: false, source: "typing" }), get(24_000), on(25_000, "handRaise", { raised: false, source: "button" }), get(26_500), get(60_000), on(61_000, "send", { text: "遅い" }), on(61_000, "pause"),
      on(61_000, "handRaise", { raised: true }), on(61_000, "wrapUp"), on(61_000, "resume"), on(61_000, "retryMinutes"),
    ],
    forMs: 62_000,
  },
  {
    name: "hand-left",
    about: "A raised hand nobody holds any more falls after 30 s, each time it is told again later; a pause does not",
    params: { maxTurns: 6, participants: [CLAUDE_OPUS, CLAUDE_SONNET] },
    steps: [on(3_500, "handRaise", { raised: true }), on(20_050, "handRaise", { raised: true }), get(45_000), get(51_000), on(52_100, "handRaise", { raised: true, source: "button" }), on(60_000, "pause"), get(100_000), on(110_000, "resume"), get(140_000)],
    forMs: 140_000,
  },
  {
    name: "left-alone",
    about: "One AI runs a command and one fails three times: with one left, the meeting waits, and wraps up when told",
    params: { maxTurns: 12, participants: [CLAUDE_OPUS, CLAUDE_SONNET, CODEX_GPT] },
    answer: ({ kind, who, command }) => {
      if (kind === "router") return "なんでもよい";
      if (command === "codex") return { stdout: violation };
      return who === "Sonnet" && kind !== "minutes" ? { exitCode: 1, stderr: "temporary network error\n" } : undefined;
    },
    steps: [get(5_000), get(40_000), on(41_000, "resume"), on(42_000, "wrapUp"), get(60_000)],
    forMs: 60_000,
  },
  {
    name: "rejoins",
    about: "An AI that left at its usage limit is put back, and the meeting goes on",
    params: { maxTurns: 6 },
    answer: ({ kind, n, command }) => (command === "codex" && kind === "opening" ? { stdout: quota, exitCode: 1 } : kind === "router" && n === 1 ? { exitCode: 1, stderr: "x" } : undefined),
    steps: [get(5_000), on(6_000, "rejoin"), on(6_000, "rejoin", { participantId: "p1" }), on(7_000, "pause"), on(8_000, "rejoin", { participantId: "p2" }), get(9_000), on(10_000, "resume"), get(60_000)],
    forMs: 60_000,
  },
  {
    name: "restarts",
    about: "gasho-daemon starts again in the middle of a turn, of a pause and of the minutes: the meeting waits, and goes on when told",
    params: { maxTurns: 6, participants: [CLAUDE_OPUS, CLAUDE_SONNET] },
    answer: ({ kind, n, command }) => (kind === "minutes" ? { stdout: outputOf(command, "## 合意点\n- 復帰"), tookMs: 10_000 } : kind === "research" ? { tookMs: 50_000 } : kind === "opening" && n === 1 ? turn("調べます", { research: "事例" }) : undefined),
    steps: [
      { at: 4_500, restart: true }, get(8_000), { at: 8_000, method: "list" }, on(8_500, "pause"), { at: 9_000, restart: true }, get(9_100), on(10_000, "handRaise", { raised: true }), get(41_000), on(42_000, "resume"), get(44_500), on(45_000, "send", { text: "続けて" }),
      { at: 80_000, restart: true }, get(81_000), on(82_000, "retryMinutes"), get(83_000), get(100_000), { at: 101_000, restart: true }, { at: 102_000, method: "list" }, get(102_000),
    ],
    forMs: 103_000,
  },
  {
    name: "asks-anew",
    about: "The router makes the first questions, one AI answers in a wrong shape once and another twice",
    params: { topic: "新機能の名前を考える", maxTurns: 5, participants: [CLAUDE_OPUS, CLAUDE_OPUS, CLAUDE_SONNET] },
    random: 0.4,
    answer: ({ kind, n, who }) => {
      if (kind === "rewrite") return `こうします\n\`\`\`json\n${JSON.stringify({ rewrite: true, prompts: ["覚えやすさは？", "意味は？", "短さは？", "余り"] })}\n\`\`\``;
      if (kind !== "opening") return undefined;
      return n === 1 || who === "Sonnet" ? "JSON ではない" : undefined;
    },
    steps: [get(3_000), get(60_000)],
    forMs: 60_000,
  },
  {
    name: "calls-by-name",
    about: "The AI called by its name speaks next without the router, four times in a row and never three turns of one's own",
    params: { maxTurns: 16, participants: [CLAUDE_OPUS, CLAUDE_OPUS, CODEX_GPT] },
    answer: ({ kind, who, n }) => {
      if (kind === "router") return JSON.stringify({ next: n % 2 === 1 ? "p1" : "OPUS 2", prompt: "  " });
      return kind === "discussing" ? turn(n > 9 ? `${who} です` : who === "Opus" ? "Opus 2 はどう？" : who === "Opus 2" ? "gpt-5.4 に聞きたい" : "opus、どう？") : undefined;
    },
    steps: [get(40_000), get(120_000)],
    forMs: 120_000,
  },
  {
    name: "out-of-time",
    about: "The time runs out; in the last round one AI is at its limit and one takes too long; the minutes fail and are written again",
    params: { durationMinutes: 1, participants: [CLAUDE_OPUS, CODEX_GPT, CLAUDE_SONNET], minutesWriter: CODEX_GPT },
    answer: ({ kind, n, command, who }) => {
      if (kind === "discussing") return { stdout: outputOf(command, turn(`議論 ${n}`)), tookMs: 18_100 };
      if (kind === "closing") return command === "codex" ? { stdout: quota, exitCode: 1 } : who === "Sonnet" ? { tookMs: 61_000 } : undefined;
      return kind === "minutes" && n === 1 ? { exitCode: 1, stdout: jsonl({ type: "turn.failed", error: { message: "Overloaded" } }) } : undefined;
    },
    steps: [get(30_000), get(58_000), get(170_000), on(171_000, "retryMinutes"), on(171_500, "retryMinutes"), get(172_000), get(180_000)],
    forMs: 180_000,
  },
  {
    name: "wraps-up",
    about: "Told to wrap up in a turn, the last round comes; a pause and a message hold it until they are done",
    params: { maxTurns: 40 },
    steps: [on(6_300, "wrapUp"), get(6_400), on(7_000, "pause"), get(12_000), on(13_000, "wrapUp"), on(14_000, "send", { text: "最後に一言" }), on(15_100, "handRaise", { raised: true, source: "button" }), get(20_000), on(21_000, "handRaise", { raised: false, source: "button" }), get(40_000)],
    forMs: 40_000,
  },
  {
    name: "wraps-up-first",
    about: "Told to wrap up before the opening round has begun, and paused in it",
    steps: [on(200, "pause"), get(300), get(1_100), on(1_200, "wrapUp"), get(4_000), get(40_000)],
    forMs: 40_000,
  },
  {
    name: "limits-at-once",
    about: "As many turns as the opening round takes: the last round follows it",
    params: { maxTurns: 4, participants: [CLAUDE_OPUS, CLAUDE_OPUS, CLAUDE_SONNET, CODEX_GPT, CODEX_GPT] },
    answer: ({ kind, command }) => (kind === "minutes" ? { notFound: true } : kind === "opening" && command === "codex" ? { stdout: outputOf(command, turn(null, { monologue: "ふむ" })) } : undefined),
    steps: [get(3_500), get(40_000)],
    forMs: 40_000,
  },
  {
    name: "removed",
    about: "A meeting is removed in a turn, with a search under way: its commands stop, and another can begin",
    answer: ({ kind }) => (kind === "opening" ? turn("調べます", { research: "事例" }) : kind === "research" ? { tookMs: 50_000 } : undefined),
    steps: [on(3_500, "remove"), { at: 3_600, method: "list" }, get(3_600), on(3_600, "remove"), { at: 5_000, method: "start", params: params0({ topic: "次の議題" }) }, { at: 6_000, method: "list" }],
    forMs: 9_000,
  },
];

function params0(over: Record<string, unknown> = {}): Record<string, unknown> {
  return { topic: "社内ツールを書き直すべきか", maxTurns: 6, participants: [CLAUDE_OPUS, CODEX_GPT], router: ROUTER, minutesWriter: WRITER, ...over };
}

const TICK = 100;
/** Lets all that needs no time go on. */
const settle = async () => {
  for (let i = 0; i < 40; i++) await new Promise((r) => setImmediate(r));
};

async function play(scene: Scene): Promise<object> {
  const dataDir = fs.mkdtempSync(path.join(fs.realpathSync(os.tmpdir()), "conv-record-"));
  uuids = 0;
  mock.timers.enable({ apis: ["Date", "setTimeout"], now: NOW });
  const commands: Ran[] = [];
  const counts = new Map<Kind, number>();
  const logs: unknown[][] = [];
  const ctx = { dataDir, emit: () => {}, log: (...l: unknown[]) => void logs.push(l) } as never;

  const make = () => {
    const engine = new MeetingEngine(dataDir, {
      random: () => scene.random ?? 0.99,
      run: (command, args, opts) => {
        const prompt = opts.input;
        const kind = kindOf(prompt);
        const n = (counts.get(kind) ?? 0) + 1;
        counts.set(kind, n);
        const asked: Asked = { kind, n, command, prompt, who: /参加者「(.+?)」/.exec(prompt)?.[1] ?? "" };
        const given = scene.answer?.(asked) ?? usual(asked);
        const a = typeof given === "string" ? { stdout: outputOf(command, given) } : given;
        const answer = { ...a, tookMs: a.tookMs ?? (command === "codex" ? 2_000 : 1_000) + (kind === "opening" ? n * 100 : 0) };
        assert.equal(opts.cwd, path.join(dataDir, "work"));
        assert.equal(opts.maxBuffer, 4 * 1024 * 1024);
        commands.push({ at: Date.now() - NOW, command, args, stdin: prompt, timeoutMs: opts.timeoutMs, answer });
        return new Promise((resolve, reject) => {
          const fail = (more: object) => reject(Object.assign(new Error(command), { killed: false, stdout: a.stdout ?? "", stderr: a.stderr ?? "", ...more }));
          // One that cannot start is told so at once, not at the next tick of the clock.
          if (a.notFound) return fail({ code: "ENOENT" });
          const timer = setTimeout(
            () => {
              if (answer.tookMs > opts.timeoutMs) fail({ killed: true, stdout: "", stderr: "" });
              else if (a.exitCode) fail({ code: a.exitCode });
              else resolve({ stdout: a.stdout ?? "", stderr: a.stderr ?? "" });
            },
            Math.min(answer.tookMs, opts.timeoutMs),
          );
          opts.signal?.addEventListener("abort", () => {
            clearTimeout(timer);
            fail({ killed: true, stdout: "", stderr: "" });
          });
        });
      },
    });
    // Without waiting for the disk, so that nothing of it is in the order of things.
    engine.store.save = async (m) => {
      fs.mkdirSync(engine.store.meetingsDir, { recursive: true });
      fs.writeFileSync(engine.store.fileOf(m.id), JSON.stringify(m));
    };
    return engine;
  };
  let engine = make();
  await engine.ensureReady(ctx);
  const methods: Record<string, (p: unknown) => Promise<unknown>> = {
    list: () => engine.list(ctx),
    get: (p) => engine.get(p, ctx),
    start: (p) => engine.startMeeting(p, ctx),
    send: (p) => engine.sendMessage(p, ctx),
    handRaise: (p) => engine.handRaise(p, ctx),
    pause: (p) => engine.pause(p, ctx),
    resume: (p) => engine.resume(p, ctx),
    wrapUp: (p) => engine.wrapUp(p, ctx),
    rejoin: (p) => engine.rejoin(p, ctx),
    retryMinutes: (p) => engine.retryMinutes(p, ctx),
    remove: (p) => engine.remove(p, ctx),
  };

  const steps: object[] = [];
  const todo: Step[] = [{ at: 0, method: "start", params: params0(scene.params) }, ...(scene.steps ?? [])];
  for (let at = 0; at <= scene.forMs; at += TICK / 2) {
    for (; todo[0] && todo[0].at <= at; todo.shift()) {
      const s = todo[0];
      assert.equal(s.at, at);
      if ("restart" in s) {
        engine.stop();
        await settle();
        engine = make();
        await engine.ensureReady(ctx);
        steps.push(s);
      } else {
        // An answer is what it was then: JSON of it, at once.
        const result = await methods[s.method]!(s.params).then(
          (answer) => ({ answer: JSON.parse(JSON.stringify(answer)) as unknown }),
          (e: Error) => ({ error: e.message }),
        );
        steps.push({ ...s, params: s.params ?? {}, ...result });
      }
      await settle();
    }
    mock.timers.tick(TICK / 2);
    await settle();
  }
  assert.deepEqual(todo, []);
  assert.deepEqual(logs, []);
  engine.stop();
  await settle();
  mock.timers.reset();
  const dir = path.join(dataDir, "meetings");
  const files = Object.fromEntries(fs.readdirSync(dir).map((f) => [f, JSON.parse(fs.readFileSync(path.join(dir, f), "utf8")) as unknown]));
  fs.rmSync(dataDir, { recursive: true });
  return { about: scene.about, now: NOW, random: scene.random ?? 0.99, forMs: scene.forMs, steps, commands, files };
}

// ---- writing ----

const check = process.argv.includes("--check");
const wrong: string[] = [];
function write(file: string, text: string): void {
  const to = path.join(FIXTURES, file);
  if (check) {
    if (!fs.existsSync(to) || fs.readFileSync(to, "utf8") !== text) wrong.push(file);
    return;
  }
  fs.mkdirSync(path.dirname(to), { recursive: true });
  fs.writeFileSync(to, text);
}

await table();
write("table.json", `{"meetings":[\n${meetings.join(",\n")}\n],"rows":[\n${rows.join(",\n")}\n]}\n`);
for (const scene of SCENES) write(`meetings/${scene.name}.json`, `${JSON.stringify(await play(scene), null, 1)}\n`);
console.log(wrong.length ? `not as recorded now: ${wrong.join(", ")}` : `${rows.length} rows, ${SCENES.length} meetings`);
process.exit(wrong.length ? 1 : 0);
