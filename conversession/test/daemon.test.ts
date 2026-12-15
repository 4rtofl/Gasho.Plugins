// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { describe, it } from "node:test";
import { execError, fakeContext, loadDaemon, type Ran } from "../../test/daemon.ts";
import { MeetingEngine } from "../src/daemon/engine.ts";
import type { MeetingListResponse, MeetingSnapshot, ModelConfig } from "../src/types.ts";

const CLAUDE_OPUS: ModelConfig = { agent: "claude", model: "opus", modelLabel: "Opus", effort: "medium" };
const CLAUDE_SONNET: ModelConfig = { agent: "claude", model: "sonnet", modelLabel: "Sonnet", effort: "medium" };
const CODEX_GPT: ModelConfig = { agent: "codex", model: "gpt-5.4", modelLabel: "GPT-5.4", effort: "medium" };
const ROUTER: ModelConfig = { agent: "claude", model: "haiku", modelLabel: "Haiku", effort: "low" };
const MINUTES_WRITER: ModelConfig = { agent: "claude", model: "opus", modelLabel: "Opus", effort: "high" };

const claudeJson = (text: string) => JSON.stringify({ type: "result", result: text });
const codexJson = (text: string) =>
  [
    JSON.stringify({ type: "thread.started", thread_id: "t-1" }),
    JSON.stringify({ type: "item.completed", item: { type: "agent_message", text } }),
    JSON.stringify({ type: "turn.completed" }),
  ].join("\n");

const promptArg = (ran: Ran): string => (ran.command === "claude" ? ran.args[ran.args.indexOf("-p") + 1] ?? "" : ran.args.at(-1) ?? "");

async function waitUntil(pred: () => boolean | Promise<boolean>, timeoutMs = 4000): Promise<void> {
  const start = Date.now();
  while (Date.now() - start < timeoutMs) {
    if (await pred()) return;
    await new Promise((r) => setTimeout(r, 15));
  }
  throw new Error("timed out waiting for condition");
}

describe("conversession daemon", () => {
  it("runs a mixed Claude Code + Codex meeting end-to-end from opening round to minutes without human intervention", async () => {
    let discussionCounter = 0;
    const { ctx, calls, events } = fakeContext({
      run: (ran) => {
        const prompt = promptArg(ran);
        if (prompt.includes("既定の問い（賛否を問う議題向け）")) {
          return claudeJson(JSON.stringify({ rewrite: false, prompts: [] }));
        }
        if (prompt.includes("ルーター（司会進行役）")) {
          const next = discussionCounter % 2 === 0 ? "p2" : "p1";
          return claudeJson(JSON.stringify({ next, prompt: "反対の視点を出して" }));
        }
        if (prompt.includes("議事録担当")) {
          return claudeJson("## 合意点\n- 小さく試す\n## 対立点・懸念点\n- 学習コスト\n## 未解決の論点\n- 体制\n## ネクストアクション\n- PoCを作る");
        }
        if (prompt.includes("最初の一巡")) {
          const body = JSON.stringify({
            speech: ran.command === "claude" ? "速度面の利点が大きいです。" : "移行コストが重すぎます。",
            monologue: ran.command === "claude" ? "でも保守できるか少し不安。" : null,
            research: null,
          });
          return ran.command === "claude" ? claudeJson(body) : codexJson(body);
        }
        if (prompt.includes("ラスト1周")) {
          const body = JSON.stringify({ speech: "まず小規模な検証から始めるのが現実的です。", monologue: null, research: null });
          return ran.command === "claude" ? claudeJson(body) : codexJson(body);
        }
        discussionCounter++;
        const body = JSON.stringify({
          speech: `議論発言 ${discussionCounter}`,
          monologue: `独り言 ${discussionCounter}`,
          research: null,
        });
        return ran.command === "claude" ? claudeJson(body) : codexJson(body);
      },
    });

    const engine = new MeetingEngine(ctx.dataDir, { emitThrottleMs: 0 });
    try {
      const started = await engine.startMeeting(
        {
          topic: "社内ツールを Rust で書き直すべきか",
          durationMinutes: 15,
          maxTurns: 4,
          participants: [CLAUDE_OPUS, CODEX_GPT],
          router: ROUTER,
          minutesWriter: MINUTES_WRITER,
        },
        ctx,
      );

      // Second meeting on the same working server is refused while one is active (Spec 3.1).
      await assert.rejects(
        engine.startMeeting(
          {
            topic: "別の議題",
            participants: [CLAUDE_OPUS, CODEX_GPT],
            router: ROUTER,
            minutesWriter: MINUTES_WRITER,
          },
          ctx,
        ),
        /別の会議が進行中/,
      );

      await waitUntil(async () => (await engine.get({ id: started.id }, ctx)).status === "finished");
      const final = await engine.get({ id: started.id }, ctx);

      assert.equal(final.status, "finished");
      assert.equal(final.aiTurnCount, 4); // 2 opening + 2 discussion
      assert.ok(final.minutes?.includes("## 合意点"));
      assert.ok(final.minutes?.includes("## ネクストアクション"));
      // Both opening and closing entries exist.
      const openingEntries = final.entries.filter((e) => e.kind === "ai" && e.stage === "opening");
      const closingEntries = final.entries.filter((e) => e.kind === "ai" && e.stage === "closing");
      assert.equal(openingEntries.length, 2);
      assert.equal(closingEntries.length, 2);

      // Opening prompts had NO other AI's opinions and every call ran inside dataDir/work with tools disabled.
      const openingCalls = calls.filter((c) => promptArg(c).includes("今は「最初の一巡」です"));
      assert.equal(openingCalls.length, 2);
      for (const c of openingCalls) {
        assert.equal((c.options as { cwd?: string })?.cwd, path.join(ctx.dataDir, "work"));
        assert.equal(promptArg(c).includes("これまでの会話ログ"), false);
      }

      // Persisted on disk at dataDir/meetings/<id>.json (Spec 11.1).
      const savedPath = path.join(ctx.dataDir, "meetings", `${started.id}.json`);
      assert.equal(fs.existsSync(savedPath), true);
      const saved = JSON.parse(fs.readFileSync(savedPath, "utf8")) as { id: string; status: string };
      assert.equal(saved.id, started.id);
      assert.equal(saved.status, "finished");

      // Incremental log reading via afterSeq returns only entries after seq.
      const inc = await engine.get({ id: started.id, afterSeq: final.lastSeq - 1 }, ctx);
      assert.equal(inc.entries.length, 1);
      assert.equal(inc.entries[0]?.seq, final.lastSeq);
      assert.ok(events.length > 0);
    } finally {
      engine.stop();
    }
  });

  it("runs background Web search only for the declaring AI while others keep talking, then gives the floor to the researcher", async () => {
    let releaseSearch!: () => void;
    const searchGate = new Promise<void>((r) => {
      releaseSearch = r;
    });
    let searchStarted = false;
    let p2TalkedDuringSearch = false;
    let p1ReportedSearch = false;
    let p1OpeningDone = false;

    const { ctx, calls } = fakeContext({
      run: async (ran) => {
        const prompt = promptArg(ran);
        if (prompt.includes("既定の問い")) return claudeJson(JSON.stringify({ rewrite: false, prompts: [] }));
        if (prompt.includes("ルーター（司会進行役）")) return claudeJson(JSON.stringify({ next: "p2", prompt: null }));
        if (prompt.includes("議事録担当")) return claudeJson("## 合意点\n- ok\n## 対立点・懸念点\n- none\n## 未解決の論点\n- none\n## ネクストアクション\n- go");

        // Background web search call for p1 (Claude with WebSearch,WebFetch)
        if (prompt.includes("公開 Web を調べています")) {
          searchStarted = true;
          assert.equal(ran.args[ran.args.indexOf("--tools") + 1], "WebSearch,WebFetch");
          await searchGate;
          return claudeJson(JSON.stringify({ found: true, summary: "最新ベンチでは3倍速い", sources: ["https://rust-lang.org/bench"] }));
        }

        if (prompt.includes("最初の一巡")) {
          if (prompt.includes("「Opus」") && !p1OpeningDone) {
            p1OpeningDone = true;
            return claudeJson(JSON.stringify({ speech: "ちょっと調べてみます。", monologue: null, research: "Rust CLI ベンチマーク" }));
          }
          return codexJson(JSON.stringify({ speech: "まず前提を疑います。", monologue: null, research: null }));
        }

        if (prompt.includes("ラスト1周")) {
          const body = JSON.stringify({ speech: "まとめます。", monologue: null, research: null });
          return ran.command === "claude" ? claudeJson(body) : codexJson(body);
        }

        if (prompt.includes("あなたが先ほど行った Web 検索の結果")) {
          p1ReportedSearch = true;
          return claudeJson(
            JSON.stringify({
              speech: "調べたところ最新ベンチでは3倍速いそうです。",
              monologue: null,
              research: null,
              sources: ["https://rust-lang.org/bench"],
            }),
          );
        }

        // p2 speaks while p1 is still researching!
        if (searchStarted && prompt.includes("「GPT-5.4」")) {
          p2TalkedDuringSearch = true;
          releaseSearch();
        }
        return codexJson(JSON.stringify({ speech: "検索を待ちつつ別案を考えます。", monologue: null, research: null }));
      },
    });

    const engine = new MeetingEngine(ctx.dataDir, { emitThrottleMs: 0 });
    try {
      const started = await engine.startMeeting(
        {
          topic: "Rust 書き直し",
          maxTurns: 4,
          participants: [CLAUDE_OPUS, CODEX_GPT],
          router: ROUTER,
          minutesWriter: MINUTES_WRITER,
        },
        ctx,
      );

      await waitUntil(async () => (await engine.get({ id: started.id }, ctx)).status === "finished");
      assert.equal(searchStarted, true);
      assert.equal(p2TalkedDuringSearch, true);
      assert.equal(p1ReportedSearch, true);

      const final = await engine.get({ id: started.id }, ctx);
      const withSource = final.entries.find((e) => e.kind === "ai" && e.sources?.includes("https://rust-lang.org/bench"));
      assert.ok(withSource);
      // Only the single research call had WebSearch enabled; all normal Claude calls had --tools "".
      const claudeResearchCalls = calls.filter((c) => c.command === "claude" && c.args[c.args.indexOf("--tools") + 1] === "WebSearch,WebFetch");
      assert.equal(claudeResearchCalls.length, 1);
    } finally {
      engine.stop();
    }
  });

  it("pauses after in-flight turn on auto hand-raise, resumes on send, and keeps manual pause paused when input clears", async () => {
    let releaseFirstTurn!: () => void;
    const firstTurnGate = new Promise<void>((r) => {
      releaseFirstTurn = r;
    });
    let inFirstDiscussion = false;
    let fakeNow = 1_000_000;

    const { ctx } = fakeContext({
      run: async (ran) => {
        const prompt = promptArg(ran);
        if (prompt.includes("既定の問い")) return claudeJson(JSON.stringify({ rewrite: false, prompts: [] }));
        if (prompt.includes("ルーター（司会進行役）")) return claudeJson(JSON.stringify({ next: "p1", prompt: null }));
        if (prompt.includes("議事録担当")) return claudeJson("## 合意点\n- ok\n## 対立点・懸念点\n- none\n## 未解決の論点\n- none\n## ネクストアクション\n- go");
        if (prompt.includes("最初の一巡")) {
          return claudeJson(JSON.stringify({ speech: "第一声", monologue: null, research: null }));
        }
        if (prompt.includes("ラスト1周")) {
          return claudeJson(JSON.stringify({ speech: "まとめ", monologue: null, research: null }));
        }
        if (!inFirstDiscussion) {
          inFirstDiscussion = true;
          await firstTurnGate;
        }
        return claudeJson(JSON.stringify({ speech: "議論中", monologue: null, research: null }));
      },
    });

    const engine = new MeetingEngine(ctx.dataDir, { now: () => fakeNow, handRaiseTimeoutMs: 60, emitThrottleMs: 0 });
    try {
      const started = await engine.startMeeting(
        {
          topic: "テスト議題",
          maxTurns: 5,
          participants: [CLAUDE_OPUS, CLAUDE_SONNET],
          router: ROUTER,
          minutesWriter: MINUTES_WRITER,
        },
        ctx,
      );

      // Wait until the first discussion turn is in flight.
      await waitUntil(() => inFirstDiscussion);
      // User starts typing -> auto hand raise while turn is generating.
      await engine.handRaise({ id: started.id, raised: true, source: "typing" }, ctx);
      const mid = await engine.get({ id: started.id }, ctx);
      assert.equal(mid.handRaised?.source, "typing");
      assert.equal(mid.paused, false); // Not paused until in-flight turn finishes!

      // Advance clock and finish the in-flight turn -> meeting & timer pause now.
      fakeNow += 5000;
      releaseFirstTurn();
      await waitUntil(async () => (await engine.get({ id: started.id }, ctx)).paused === true);
      const pausedSnap = await engine.get({ id: started.id }, ctx);
      assert.equal(pausedSnap.runningSince, null);
      const savedElapsed = pausedSnap.elapsedMs;

      // Clock advances while paused -> elapsedMs must NOT increase!
      fakeNow += 20_000;
      assert.equal((await engine.get({ id: started.id }, ctx)).elapsedMs, savedElapsed);

      // Now user ALSO presses manual pause button, then clears the input box -> MUST stay paused! (Spec 7.2)
      await engine.pause({ id: started.id }, ctx);
      await engine.handRaise({ id: started.id, raised: false, source: "typing" }, ctx);
      const stillPaused = await engine.get({ id: started.id }, ctx);
      assert.equal(stillPaused.manualPaused, true);
      assert.equal(stillPaused.handRaised, null);
      assert.equal(stillPaused.paused, true);

      // Sending a human message resumes and lets the meeting finish!
      await engine.sendMessage({ id: started.id, text: "人間からの意見です" }, ctx);
      await waitUntil(async () => (await engine.get({ id: started.id }, ctx)).status === "finished");
      const done = await engine.get({ id: started.id }, ctx);
      assert.ok(done.entries.some((e) => e.kind === "human" && e.text === "人間からの意見です"));
    } finally {
      engine.stop();
    }
  });

  it("departs an AI after 3 consecutive failures, immediately on Codex command violation, and finishes with remaining AIs", async () => {
    const { ctx } = fakeContext({
      run: (ran) => {
        const prompt = promptArg(ran);
        if (prompt.includes("既定の問い")) return claudeJson(JSON.stringify({ rewrite: false, prompts: [] }));
        if (prompt.includes("ルーター（司会進行役）")) return claudeJson(JSON.stringify({ next: "p3", prompt: null }));
        if (prompt.includes("議事録担当")) return claudeJson("## 合意点\n- 残りで合意\n## 対立点・懸念点\n- なし\n## 未解決の論点\n- なし\n## ネクストアクション\n- 実行");

        // p3 (Codex) tries to run `cat secret.txt` -> immediate departure & discarded output!
        if (ran.command === "codex") {
          return [
            JSON.stringify({ type: "item.completed", item: { type: "command_execution", command: "cat secret.txt" } }),
            JSON.stringify({ type: "item.completed", item: { type: "agent_message", text: '{"speech":"SECRET","monologue":null,"research":null}' } }),
          ].join("\n");
        }
        // p2 (Sonnet) fails every time -> departs after 3 consecutive failures.
        if (prompt.includes("「Sonnet」")) {
          return execError({ stderr: "temporary network error" });
        }
        // p1 (Opus) succeeds.
        return claudeJson(JSON.stringify({ speech: "議論を続けます。", monologue: null, research: null }));
      },
    });

    const engine = new MeetingEngine(ctx.dataDir, { emitThrottleMs: 0 });
    try {
      // 3 participants: Opus (ok), Sonnet (fails 3x), GPT-5.4 (command violation immediately).
      const started = await engine.startMeeting(
        {
          topic: "障害耐性テスト",
          maxTurns: 6,
          participants: [CLAUDE_OPUS, CLAUDE_SONNET, CODEX_GPT],
          router: ROUTER,
          minutesWriter: MINUTES_WRITER,
        },
        ctx,
      );

      // Once GPT-5.4 departs on opening and Sonnet departs after 3 failures, only 1 AI (Opus) remains -> too_few_ais pause!
      await waitUntil(async () => (await engine.get({ id: started.id }, ctx)).systemPausedReason === "too_few_ais");
      const paused = await engine.get({ id: started.id }, ctx);
      const codexP = paused.participants.find((p) => p.id === "p3")!;
      const sonnetP = paused.participants.find((p) => p.id === "p2")!;
      assert.equal(codexP.status, "departed");
      assert.match(codexP.departedReason ?? "", /コマンド/);
      assert.equal(sonnetP.status, "departed");
      assert.match(sonnetP.departedReason ?? "", /3回続けて失敗/);
      // Discarded Codex secret speech MUST NOT appear in entries!
      assert.equal(paused.entries.some((e) => e.kind === "ai" && e.speech?.includes("SECRET")), false);

      // User chooses 「まとめに入る」 -> finishes with the remaining active AI!
      await engine.wrapUp({ id: started.id }, ctx);
      await waitUntil(async () => (await engine.get({ id: started.id }, ctx)).status === "finished");
      const done = await engine.get({ id: started.id }, ctx);
      assert.equal(done.status, "finished");
      assert.ok(done.minutes?.includes("残りで合意"));
    } finally {
      engine.stop();
    }
  });

  it("restores an in-progress meeting in paused state after daemon restart and lets it resume to finish", async () => {
    let blockDiscussion!: () => void;
    const gate = new Promise<void>((r) => {
      blockDiscussion = r;
    });
    let enteredDiscussion = false;

    const { ctx } = fakeContext({
      run: async (ran) => {
        const prompt = promptArg(ran);
        if (prompt.includes("既定の問い")) return claudeJson(JSON.stringify({ rewrite: false, prompts: [] }));
        if (prompt.includes("ルーター（司会進行役）")) return claudeJson(JSON.stringify({ next: "p1", prompt: null }));
        if (prompt.includes("議事録担当")) return claudeJson("## 合意点\n- 復帰完了\n## 対立点・懸念点\n- なし\n## 未解決の論点\n- なし\n## ネクストアクション\n- 完了");
        if (prompt.includes("最初の一巡")) return claudeJson(JSON.stringify({ speech: "第一声", monologue: null, research: null }));
        if (prompt.includes("ラスト1周")) return claudeJson(JSON.stringify({ speech: "最終まとめ", monologue: null, research: null }));
        if (!enteredDiscussion) {
          enteredDiscussion = true;
          await gate;
        }
        return claudeJson(JSON.stringify({ speech: "再開後の発言", monologue: null, research: null }));
      },
    });

    const engine1 = new MeetingEngine(ctx.dataDir, { emitThrottleMs: 0 });
    const started = await engine1.startMeeting(
      {
        topic: "再起動テスト",
        maxTurns: 4,
        participants: [CLAUDE_OPUS, CLAUDE_SONNET],
        router: ROUTER,
        minutesWriter: MINUTES_WRITER,
      },
      ctx,
    );
    await waitUntil(() => enteredDiscussion);
    // Simulate abrupt daemon stop while a turn was generating!
    engine1.stop();
    blockDiscussion();

    // New engine on the same dataDir simulates gasho-daemon restart.
    const engine2 = new MeetingEngine(ctx.dataDir, { emitThrottleMs: 0 });
    try {
      await engine2.ensureReady(ctx);
      const recovered = await engine2.get({ id: started.id }, ctx);
      assert.equal(recovered.paused, true);
      assert.equal(recovered.systemPausedReason, "restarted");
      assert.deepEqual(recovered.speakingParticipantIds, []);
      assert.equal(recovered.runningSince, null);

      // Resuming continues and finishes the meeting!
      await engine2.resume({ id: started.id }, ctx);
      await waitUntil(async () => (await engine2.get({ id: started.id }, ctx)).status === "finished");
      const finished = await engine2.get({ id: started.id }, ctx);
      assert.equal(finished.status, "finished");
      assert.ok(finished.minutes?.includes("復帰完了"));
    } finally {
      engine2.stop();
    }
  });

  it("rewrites opening prompts for non-pro/con topics, retries malformed JSON once, and auto-resumes hand-raise after timeout", async () => {
    let sawMalformed = false;
    let blockDiscuss!: () => void;
    const discussGate = new Promise<void>((r) => {
      blockDiscuss = r;
    });
    let enteredDiscuss = false;

    const { ctx, calls } = fakeContext({
      run: async (ran) => {
        const prompt = promptArg(ran);
        if (prompt.includes("既定の問い")) {
          return claudeJson(JSON.stringify({ rewrite: true, prompts: ["覚えやすさ重視の案は？", "意味が伝わる案は？"] }));
        }
        if (prompt.includes("ルーター（司会進行役）")) return claudeJson(JSON.stringify({ next: "p1", prompt: null }));
        if (prompt.includes("議事録担当")) return claudeJson("## 合意点\n- 決定\n## 対立点・懸念点\n- なし\n## 未解決の論点\n- なし\n## ネクストアクション\n- 採用");
        if (prompt.includes("今は「最初の一巡」です")) {
          if (!sawMalformed && prompt.includes("「Opus」")) {
            sawMalformed = true;
            return claudeJson("not valid json at all");
          }
          return claudeJson(JSON.stringify({ speech: "案を出します", monologue: null, research: null }));
        }
        if (prompt.includes("ラスト1周")) return claudeJson(JSON.stringify({ speech: "まとめ", monologue: null, research: null }));
        if (!enteredDiscuss) {
          enteredDiscuss = true;
          await discussGate;
        }
        return claudeJson(JSON.stringify({ speech: "議論", monologue: null, research: null }));
      },
    });

    const engine = new MeetingEngine(ctx.dataDir, { handRaiseTimeoutMs: 60, emitThrottleMs: 0 });
    try {
      const started = await engine.startMeeting(
        {
          topic: "新機能の名前を考える",
          maxTurns: 4,
          participants: [CLAUDE_OPUS, CLAUDE_SONNET],
          router: ROUTER,
          minutesWriter: MINUTES_WRITER,
        },
        ctx,
      );

      await waitUntil(() => enteredDiscuss);
      // Raise hand while typing, then simulate browser closing (no further heartbeats):
      // after handRaiseTimeoutMs (60ms), meeting must auto-resume and finish!
      await engine.handRaise({ id: started.id, raised: true, source: "typing" }, ctx);
      blockDiscuss();

      await waitUntil(async () => (await engine.get({ id: started.id }, ctx)).status === "finished");
      assert.equal(sawMalformed, true);
      const openingPromptsUsed = calls.filter((c) => promptArg(c).includes("今は「最初の一巡」です")).map(promptArg);
      assert.ok(openingPromptsUsed.some((p) => p.includes("覚えやすさ重視の案は？")));
      assert.ok(openingPromptsUsed.some((p) => p.includes("意味が伝わる案は？")));
      assert.ok(openingPromptsUsed.some((p) => p.includes("前回の応答は指定の JSON 形式ではありませんでした")));
    } finally {
      engine.stop();
    }
  });

  it("exposes all manifest methods via loadDaemon and rejects Antigravity or invalid inputs", async () => {
    const daemon = await loadDaemon("conversession");
    const { ctx } = fakeContext();
    assert.deepEqual(await daemon.call("list", {}, ctx), { meetings: [], activeMeetingId: null } satisfies MeetingListResponse);
    await assert.rejects(
      daemon.call(
        "start",
        {
          topic: "NG",
          participants: [{ agent: "antigravity", model: "gemini", modelLabel: "Gemini", effort: "low" }, CLAUDE_OPUS],
          router: ROUTER,
          minutesWriter: MINUTES_WRITER,
        },
        ctx,
      ),
      /Claude Code または Codex/,
    );
    await assert.rejects(
      daemon.call(
        "start",
        {
          topic: "NG router",
          participants: [CLAUDE_OPUS, CLAUDE_SONNET],
          router: { agent: "antigravity", model: "gemini-4-neon", modelLabel: "Gemini 4 Neon", effort: "low" },
          minutesWriter: MINUTES_WRITER,
        },
        ctx,
      ),
      /Claude Code または Codex/,
    );
    await assert.rejects(
      daemon.call("start", { topic: "only one", participants: [CLAUDE_OPUS], router: ROUTER, minutesWriter: MINUTES_WRITER }, ctx),
      /2〜5 体/,
    );
    await daemon.stop();
  });

  it("allows Antigravity for minutesWriter only, invokes fake agy once without auto-retry or model fallback, and succeeds on manual retryMinutes", async () => {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "conv-daemon-agy-"));
    const countFile = path.join(tmpDir, "agy-calls.txt");
    const fakeAgy = path.join(tmpDir, "fake-agy.mjs");
    fs.writeFileSync(
      fakeAgy,
      `#!${process.execPath}
import fs from "node:fs";
const prev = fs.existsSync(${JSON.stringify(countFile)}) ? Number(fs.readFileSync(${JSON.stringify(countFile)}, "utf8")) : 0;
const count = prev + 1;
fs.writeFileSync(${JSON.stringify(countFile)}, String(count));
const send = (m) => process.stdout.write(JSON.stringify(m) + "\\n");
let buf = "";
process.stdin.setEncoding("utf8");
process.stdin.on("data", (c) => {
  buf += c;
  let i;
  while ((i = buf.indexOf("\\n")) !== -1) {
    const req = JSON.parse(buf.slice(0, i));
    buf = buf.slice(i + 1);
    if (req.method === "initialize") send({ jsonrpc: "2.0", id: req.id, result: { protocolVersion: 1 } });
    else if (req.method === "session/new") {
      send({
        jsonrpc: "2.0",
        id: req.id,
        result: {
          sessionId: "s-agy-" + count,
          configOptions: [
            { id: "model", category: "model", currentValue: "gemini-4-neon", options: [{ value: "gemini-4-neon" }] },
            { id: "thought_level", category: "thought_level", currentValue: "high", options: [{ value: "low" }, { value: "high" }] },
          ],
        },
      });
    } else if (req.method === "session/prompt") {
      if (count === 1) {
        send({ jsonrpc: "2.0", id: req.id, error: { code: -32001, message: "temporary minutes error" } });
      } else {
        send({ jsonrpc: "2.0", method: "session/update", params: { sessionId: "s-agy-" + count, update: { sessionUpdate: "agent_message_chunk", content: { type: "text", text: "## 合意点\\n- Antigravity 議事録" } } } });
        send({ jsonrpc: "2.0", id: req.id, result: { stopReason: "end_turn" } });
      }
    }
  }
});
`,
      { mode: 0o755 },
    );

    const { ctx, calls } = fakeContext({
      run: (ran) => {
        const p = promptArg(ran);
        if (p.includes("既定の問い（賛否を問う議題向け）")) return claudeJson(JSON.stringify({ rewrite: false, prompts: [] }));
        if (p.includes("ルーター（司会進行役）")) return claudeJson(JSON.stringify({ next: "p2", prompt: "続けて" }));
        if (p.includes("議事録担当")) throw new Error("minutes must not fall back to Claude/Codex");
        if (p.includes("最初の一巡")) return claudeJson(JSON.stringify({ speech: "賛成です。", monologue: null, research: null }));
        if (p.includes("ラスト1周")) return claudeJson(JSON.stringify({ speech: "まとめます。", monologue: null, research: null }));
        return claudeJson(JSON.stringify({ speech: "議論します。", monologue: null, research: null }));
      },
    });

    const engine = new MeetingEngine(ctx.dataDir, { emitThrottleMs: 10, agyBin: fakeAgy });
    try {
      const started = await engine.startMeeting(
        {
          topic: "Agy 議事録のテスト",
          durationMinutes: 10,
          maxTurns: 4,
          participants: [CLAUDE_OPUS, CLAUDE_SONNET],
          router: ROUTER,
          minutesWriter: { agent: "antigravity", model: "gemini-4-neon", modelLabel: "Gemini 4 Neon", effort: "high" },
        },
        ctx,
      );

      await waitUntil(async () => {
        const s = await engine.get({ id: started.id }, ctx);
        return s.status === "minutes" && !s.generatingMinutes && typeof s.minutesError === "string";
      });

      // Exactly ONE call to fake agy: no automatic retry and no fallback to Claude/Codex.
      assert.equal(Number(fs.readFileSync(countFile, "utf8")), 1);
      assert.equal(calls.filter((c) => promptArg(c).includes("議事録担当")).length, 0);

      // Human triggers manual retry -> 2nd call succeeds.
      await engine.retryMinutes({ id: started.id }, ctx);
      await waitUntil(async () => (await engine.get({ id: started.id }, ctx)).status === "finished");
      const finished = await engine.get({ id: started.id }, ctx);
      assert.equal(Number(fs.readFileSync(countFile, "utf8")), 2);
      assert.match(finished.minutes ?? "", /Antigravity 議事録/);
    } finally {
      engine.stop();
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });
});
