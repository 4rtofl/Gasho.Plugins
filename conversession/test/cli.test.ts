// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { assignDisplayNames, phaseOf } from "../src/types.ts";
import {
  claudeArgs,
  classifyErrorMessage,
  CODEX_DISABLED_FEATURES,
  codexArgs,
  parseClaudeOutput,
  parseCodexOutput,
  parseOpeningRewriteJson,
  parseResearchJson,
  parseRouterJson,
  parseTurnJson,
  runModelCli,
} from "../src/daemon/cli.ts";
import { detectMentionedParticipant } from "../src/daemon/engine.ts";
import type { Meeting, MeetingAgent, Participant } from "../src/types.ts";

/** Runs a CLI that fails, rejected as gasho-daemon's ctx.exec does: the message holds the whole command, prompt included. */
function failedRun(agent: MeetingAgent, prompt: string, out: { stdout?: string; stderr?: string }) {
  const { stdout = "", stderr = "" } = out;
  return runModelCli(
    {
      exec: async (command, args) => {
        throw Object.assign(new Error(`Command failed: ${command} ${args.join(" ")} (exit code 1)\n${stderr}`), { code: 1, killed: false, stdout, stderr });
      },
    },
    { config: { agent, model: "", modelLabel: "", effort: "" }, prompt, cwd: "/", timeoutMs: 60_000, allowWebSearch: false },
  );
}

/** What Claude Code 2.1.11 prints with --output-format json when a call fails (it exits with 1). */
const claudeFailure = (result: string, durationMs = 141) =>
  JSON.stringify({ type: "result", subtype: "success", is_error: true, duration_ms: durationMs, duration_api_ms: 0, num_turns: 1, result });

/** What Codex 0.162.0 prints with --json when a call fails, after a warning that does not stop it. */
const codexFailure = (message: string) =>
  [
    { type: "thread.started", thread_id: "t1" },
    { type: "item.completed", item: { id: "item_0", type: "error", message: "Model metadata for `gpt-5.4` not found. Defaulting to fallback metadata." } },
    { type: "turn.started" },
    { type: "error", message },
    { type: "turn.failed", error: { message } },
  ]
    .map((e) => JSON.stringify(e))
    .join("\n");

const codexEvents = (...events: object[]) => [{ type: "thread.started", thread_id: "t1" }, { type: "turn.started" }, ...events].map((e) => JSON.stringify(e)).join("\n");
const codexSaid = (text: string) => ({ type: "item.completed", item: { id: "item_0", type: "agent_message", text } });
/** What Codex prints each time it connects again in the middle of a turn. */
const RECONNECTING = { type: "error", message: "Reconnecting... 1/5 (stream disconnected before completion: error sending request)" };

describe("CLI sandbox flags and output parsers", () => {
  it("disables all tools, MCP, hooks, and settings for Claude Code by default, and allows only WebSearch/WebFetch when researching", () => {
    const normal = claudeArgs("hello", { model: "opus", effort: "high" }, false);
    assert.ok(normal.includes("--tools"));
    assert.equal(normal[normal.indexOf("--tools") + 1], "");
    assert.ok(normal.includes("--strict-mcp-config"));
    assert.ok(normal.includes("--setting-sources"));
    assert.equal(normal[normal.indexOf("--setting-sources") + 1], "");
    assert.ok(normal.includes("--no-session-persistence"));
    assert.equal(normal[normal.indexOf("--settings") + 1], JSON.stringify({ disableAllHooks: true }));
    assert.equal(normal[normal.indexOf("--model") + 1], "opus");
    assert.equal(normal[normal.indexOf("--effort") + 1], "high");
    assert.equal(normal.includes("--allowedTools"), false);

    const search = claudeArgs("search this", { model: "sonnet", effort: "medium" }, true);
    assert.equal(search[search.indexOf("--tools") + 1], "WebSearch,WebFetch");
    assert.equal(search[search.indexOf("--allowedTools") + 1], "WebSearch,WebFetch");
  });

  it("disables shell/file/app/plugin features and web search for Codex by default, and enables live web search only when researching", () => {
    const normal = codexArgs("hello", { model: "gpt-5.4", effort: "medium" }, false);
    assert.equal(normal[0], "exec");
    assert.ok(normal.includes("--ephemeral"));
    assert.ok(normal.includes("--ignore-user-config"));
    assert.ok(normal.includes("--ignore-rules"));
    assert.ok(normal.includes("-s"));
    assert.equal(normal[normal.indexOf("-s") + 1], "read-only");
    assert.ok(normal.includes("--json"));
    for (const feat of CODEX_DISABLED_FEATURES) {
      const idx = normal.findIndex((a, i) => a === "--disable" && normal[i + 1] === feat);
      assert.notEqual(idx, -1, `expected --disable ${feat}`);
    }
    assert.ok(normal.includes('web_search="disabled"'));
    assert.equal(normal[normal.indexOf("-m") + 1], "gpt-5.4");
    assert.ok(normal.includes('model_reasoning_effort="medium"'));
    assert.equal(normal.at(-2), "--");
    assert.equal(normal.at(-1), "hello");

    const search = codexArgs("find info", { model: "gpt-5.4", effort: "low" }, true);
    assert.ok(search.includes('web_search="live"'));
    // Shell and file tools stay disabled even during search!
    assert.notEqual(search.findIndex((a, i) => a === "--disable" && search[i + 1] === "shell_tool"), -1);
    assert.notEqual(search.findIndex((a, i) => a === "--disable" && search[i + 1] === "unified_exec"), -1);
  });

  it("detects and rejects Codex command execution in JSONL output (Spec 11.2)", () => {
    const withCmd = [
      JSON.stringify({ type: "thread.started", thread_id: "t1" }),
      JSON.stringify({ type: "item.completed", item: { type: "command_execution", command: "cat secret.txt" } }),
      JSON.stringify({ type: "item.completed", item: { type: "agent_message", text: '{"speech":"合言葉はxyz","monologue":null,"research":null}' } }),
    ].join("\n");
    const res = parseCodexOutput(withCmd, false);
    assert.equal(res.ok, false);
    if (!res.ok) assert.equal(res.kind, "command_violation");

    // web_search item is rejected on normal turns, allowed on search turns.
    const withSearch = [
      JSON.stringify({ type: "item.completed", item: { type: "web_search", query: "rust" } }),
      JSON.stringify({ type: "item.completed", item: { type: "agent_message", text: '{"found":true,"summary":"ok","sources":[]}' } }),
    ].join("\n");
    const blocked = parseCodexOutput(withSearch, false);
    assert.equal(blocked.ok, false);
    if (!blocked.ok) assert.equal(blocked.kind, "command_violation");
    const allowed = parseCodexOutput(withSearch, true);
    assert.equal(allowed.ok, true);
  });

  it("parses Claude Code JSON output and classifies auth/quota errors", () => {
    const ok = parseClaudeOutput(JSON.stringify({ type: "result", result: '{"speech":"賛成しにくい","monologue":null,"research":null}' }));
    assert.deepEqual(ok, { ok: true, text: '{"speech":"賛成しにくい","monologue":null,"research":null}' });

    const auth = parseClaudeOutput(JSON.stringify({ is_error: true, result: "Not logged in. Please login first." }));
    assert.equal(auth.ok, false);
    if (!auth.ok) assert.equal(auth.kind, "auth");

    const quota = parseClaudeOutput(JSON.stringify({ is_error: true, result: "You have hit your usage limit (429)." }));
    assert.equal(quota.ok, false);
    if (!quota.ok) assert.equal(quota.kind, "quota");

    assert.equal(classifyErrorMessage("HTTP 401 unauthorized"), "auth");
    assert.equal(classifyErrorMessage("rate limit exceeded"), "quota");
    assert.equal(classifyErrorMessage("network hiccup"), "error");
  });

  it("classifies a failed run by what the CLI said, whatever the prompt and the rest of its output hold", async () => {
    const prompt = "議題：認証とログインを見直し、使用量の上限を決める";
    const overloaded = 'API Error: 529 {"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}';

    // The reason is the sentence of `result`, not the JSON around it.
    assert.deepEqual(await failedRun("claude", prompt, { stdout: claudeFailure(overloaded) }), { ok: false, kind: "error", reason: overloaded });
    for (const durationMs of [401, 429]) {
      assert.deepEqual(await failedRun("claude", "ふつうの議題", { stdout: claudeFailure(overloaded, durationMs) }), { ok: false, kind: "error", reason: overloaded });
    }
    for (const agent of ["claude", "codex"] as const) {
      assert.deepEqual(await failedRun(agent, prompt, { stderr: "529 overloaded_error" }), { ok: false, kind: "error", reason: "529 overloaded_error" });
      const silent = await failedRun(agent, prompt, {});
      assert.deepEqual(silent, { ok: false, kind: "error", reason: "発言の生成に失敗しました（終了コード 1）" });
    }

    const kindOf = async (result: string) => {
      const r = await failedRun("claude", "ふつうの議題", { stdout: claudeFailure(result) });
      return r.ok ? "ok" : r.kind;
    };
    assert.equal(await kindOf("Not logged in · Please run /login"), "auth");
    assert.equal(await kindOf("You've hit your session limit · resets 3pm"), "quota");
    assert.equal(await kindOf("You've hit your usage limit"), "quota");
    assert.equal(await kindOf("API Error: Server is temporarily limiting requests (not your usage limit) · Rate limited"), "error");
  });

  it("reads why a Codex run failed from its events, and keeps an AI whose Codex only warned", async () => {
    const overloaded = "unexpected status 529 <unknown status code>: Overloaded";
    const stderr = "Reading additional input from stdin...\n";
    assert.deepEqual(await failedRun("codex", "認証の議題", { stdout: codexFailure(overloaded), stderr }), { ok: false, kind: "error", reason: overloaded });
    const quota = await failedRun("codex", "ふつうの議題", { stdout: codexFailure("You've hit your usage limit."), stderr });
    assert.equal(quota.ok ? "ok" : quota.kind, "quota");

    const warning = JSON.stringify({ type: "item.completed", item: { type: "error", message: "Model metadata not found." } });
    const message = JSON.stringify({ type: "item.completed", item: { type: "agent_message", text: "続けます" } });
    assert.deepEqual(parseCodexOutput(`${warning}\n${message}`, false), { ok: true, text: "続けます" });
    const command = JSON.stringify({ type: "item.completed", item: { type: "command_execution", command: "ls" } });
    const violated = await failedRun("codex", "ふつうの議題", { stdout: `${warning}\n${command}\n${message}`, stderr });
    assert.equal(violated.ok ? "ok" : violated.kind, "command_violation");
  });

  it("uses what Codex said when it finished the turn after reconnecting", () => {
    assert.deepEqual(parseCodexOutput(codexEvents(RECONNECTING, codexSaid("賛成です。"), { type: "turn.completed", usage: {} }), false), {
      ok: true,
      text: "賛成です。",
    });
  });

  it("does not use what Codex said when the turn failed, never ended, or ran a command, reconnecting or not", () => {
    const last = "stream disconnected before completion: Overloaded";
    for (const end of [[{ type: "error", message: last }, { type: "turn.failed", error: { message: last } }], [{ type: "error", message: last }]]) {
      assert.deepEqual(parseCodexOutput(codexEvents(RECONNECTING, codexSaid("途中まで"), ...end), false), { ok: false, kind: "error", reason: last });
    }
    const command = { type: "item.completed", item: { type: "command_execution", command: "ls" } };
    const violated = parseCodexOutput(codexEvents(RECONNECTING, command, codexSaid("見ました"), { type: "turn.completed", usage: {} }), false);
    assert.equal(violated.ok ? "ok" : violated.kind, "command_violation");
    assert.deepEqual(parseCodexOutput(codexEvents(RECONNECTING, { type: "turn.completed", usage: {} }), false), {
      ok: false,
      kind: "error",
      reason: RECONNECTING.message,
    });
  });

  it("validates turn JSON, router JSON, opening rewrite JSON, and research JSON", () => {
    assert.deepEqual(parseTurnJson('```json\n{"speech":"なるほど","monologue":"本当にそうか？","research":null}\n```'), {
      speech: "なるほど",
      monologue: "本当にそうか？",
      research: null,
    });
    assert.deepEqual(parseTurnJson('{"speech":null,"monologue":"ちょっと怪しいな","research":null}'), {
      speech: null,
      monologue: "ちょっと怪しいな",
      research: null,
    });
    assert.equal(parseTurnJson('{"speech":null,"monologue":null,"research":null}'), undefined);
    assert.equal(parseTurnJson("plain text without json"), undefined);

    const withUrls = parseTurnJson(
      JSON.stringify({
        speech: "調べました",
        monologue: null,
        research: null,
        sources: ["https://a.example/1", "ftp://bad", "https://b.example/2", "https://c.example/3", "https://d.example/4"],
      }),
    );
    assert.deepEqual(withUrls?.sources, ["https://a.example/1", "https://b.example/2", "https://c.example/3"]);

    assert.deepEqual(parseRouterJson('{"next":"p2","prompt":"前提を疑って"}'), { next: "p2", prompt: "前提を疑って" });
    assert.deepEqual(parseOpeningRewriteJson('{"rewrite":true,"prompts":["A","B"]}', 2), { rewrite: true, prompts: ["A", "B"] });
    assert.equal(parseOpeningRewriteJson('{"rewrite":true,"prompts":["only one"]}', 2), undefined);
    assert.deepEqual(parseResearchJson('{"found":true,"summary":"要約","sources":["https://example.com"]}'), {
      found: true,
      summary: "要約",
      sources: ["https://example.com/"],
    });
  });

  it("assigns display names with numbering for duplicates, computes phases, and detects mentions accurately", () => {
    assert.deepEqual(
      assignDisplayNames([
        { model: "opus", modelLabel: "Opus 5.5" },
        { model: "opus", modelLabel: "Opus 5.5" },
        { model: "gpt-5.4", modelLabel: "GPT-5.4" },
        { model: "opus", modelLabel: "Opus" },
      ]),
      ["Opus", "Opus 2", "GPT-5.4", "Opus 3"],
    );

    assert.equal(phaseOf({ durationMinutes: 10, elapsedMs: 3 * 60_000, runningSince: null }, 0), "early");
    assert.equal(phaseOf({ durationMinutes: 10, elapsedMs: 4 * 60_000, runningSince: null }, 0), "mid");
    assert.equal(phaseOf({ durationMinutes: 10, elapsedMs: 8.5 * 60_000, runningSince: null }, 0), "late");

    const participants: Participant[] = [
      { id: "p1", agent: "claude", model: "opus", modelLabel: "Opus", effort: "medium", name: "Opus", colorIndex: 0, status: "active", consecutiveFailures: 0, turnCount: 1, researching: null },
      { id: "p2", agent: "claude", model: "opus", modelLabel: "Opus", effort: "high", name: "Opus 2", colorIndex: 1, status: "active", consecutiveFailures: 0, turnCount: 1, researching: null },
      { id: "p3", agent: "codex", model: "gpt-5.4", modelLabel: "GPT-5.4", effort: "medium", name: "GPT-5.4", colorIndex: 2, status: "active", consecutiveFailures: 0, turnCount: 1, researching: null },
    ];
    const meeting = {
      participants,
      entries: [{ seq: 1, kind: "ai", participantId: "p3", at: 1, stage: "discussing", speech: "Opus 2 はどう思う？", monologue: null }],
    } as unknown as Meeting;
    // Must match "Opus 2" rather than "Opus"!
    assert.equal(detectMentionedParticipant(meeting, participants)?.id, "p2");
  });
});
