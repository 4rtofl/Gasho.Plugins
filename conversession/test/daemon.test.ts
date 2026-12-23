// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { describe, it } from "node:test";
import { exec } from "../../node_modules/@gasho/plugin-sdk/lib/exec.js";
import { execError, fakeContext, loadDaemon, type Ran } from "../../test/daemon.ts";
import { MeetingEngine } from "../src/daemon/engine.ts";
import type { Meeting, MeetingEvent, MeetingListResponse, MeetingSnapshot, MinutesModelConfig, ModelConfig } from "../src/types.ts";
import { alive, hangingClis, type HangingClis, type Hung } from "./fake-cli.ts";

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

/** A failed CLI run, rejected as gasho-daemon's ctx.exec does: the message holds the whole command, prompt included. */
const cliFailed = (ran: Ran, out: { stdout?: string; stderr?: string }): Error =>
  Object.assign(new Error(`Command failed: ${ran.command} ${ran.args.join(" ")} (exit code 1)\n${out.stderr ?? ""}`), {
    code: 1,
    killed: false,
    stdout: out.stdout ?? "",
    stderr: out.stderr ?? "",
  });

const codexQuota = JSON.stringify({ type: "error", message: "You've hit your usage limit." });

type Call = "rewrite" | "router" | "minutes" | "research" | "opening" | "closing" | "discussing";

function callOf(prompt: string): Call {
  if (prompt.includes("既定の問い（賛否を問う議題向け）")) return "rewrite";
  if (prompt.includes("ルーター（司会進行役）")) return "router";
  if (prompt.includes("あなたは会議の議事録担当です")) return "minutes";
  if (prompt.includes("公開 Web を調べています")) return "research";
  if (prompt.includes("今は「最初の一巡」です")) return "opening";
  if (prompt.includes("現在の段階：ラスト1周")) return "closing";
  return "discussing";
}

/** A meeting where every call succeeds, except those `over` answers. The router always picks p1. */
function meetingRun(over: (call: Call, ran: Ran) => string | Error | undefined | Promise<string | Error | undefined>) {
  return async (ran: Ran): Promise<string | Error> => {
    const call = callOf(promptArg(ran));
    const given = await over(call, ran);
    if (given !== undefined) return given;
    if (call === "rewrite") return claudeJson(JSON.stringify({ rewrite: false, prompts: [] }));
    if (call === "router") return claudeJson(JSON.stringify({ next: "p1", prompt: null }));
    if (call === "minutes") return claudeJson("## 合意点\n- 議事録まで進んだ");
    const body = JSON.stringify({ speech: `${call} の発言`, monologue: null, research: null });
    return ran.command === "claude" ? claudeJson(body) : codexJson(body);
  };
}

const params = (over: Record<string, unknown> = {}) => ({
  topic: "社内ツールを書き直すべきか",
  maxTurns: 4,
  participants: [CLAUDE_OPUS, CODEX_GPT],
  router: ROUTER,
  minutesWriter: MINUTES_WRITER,
  ...over,
});

/** Makes the saves that `fails` picks fail, as on a full disk. */
function failSaves(engine: MeetingEngine, fails: (m: Meeting) => boolean): void {
  const save = engine.store.save.bind(engine.store);
  engine.store.save = (m) =>
    fails(m) ? Promise.reject(Object.assign(new Error("ENOSPC: no space left on device, write"), { code: "ENOSPC" })) : save(m);
}

const savedMeeting = (dataDir: string, id: string): Meeting =>
  JSON.parse(fs.readFileSync(path.join(dataDir, "meetings", `${id}.json`), "utf8")) as Meeting;

const systemTexts = (m: Pick<Meeting, "entries">, re: RegExp): string[] =>
  m.entries.flatMap((e) => (e.kind === "system" && re.test(e.text) ? [e.text] : []));

/** A fake `agy` that answers every prompt with minutes. */
function writeFakeAgy(dir: string): string {
  const file = path.join(dir, "fake-agy.mjs");
  fs.writeFileSync(
    file,
    `#!${process.execPath}
import readline from "node:readline";
const send = (m) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...m }) + "\\n");
readline.createInterface({ input: process.stdin }).on("line", (line) => {
  const req = JSON.parse(line);
  if (req.method === "session/prompt") {
    send({ method: "session/update", params: { update: { sessionUpdate: "agent_message_chunk", content: { type: "text", text: "## 合意点\\n- Antigravity 議事録" } } } });
  }
  send({ id: req.id, result: { protocolVersion: 1, sessionId: "s1", stopReason: "end_turn" } });
});
`,
    { mode: 0o755 },
  );
  return file;
}

const AGY_WRITER: MinutesModelConfig = { agent: "antigravity", model: "", modelLabel: "Antigravity", effort: "" };

const running = (h: Hung): boolean => alive(h.pid) && alive(h.child);
const gone = (h: Hung): boolean => !alive(h.pid) && !alive(h.child);

async function hungOnes(clis: HangingClis, count: number): Promise<Hung[]> {
  await waitUntil(() => clis.hung().length >= count, 20_000);
  return clis.hung();
}

/**
 * A meeting whose calls of the kind `hangs` run a claude, codex or agy that never answers, as a process, and whose other
 * calls succeed at once. With `searches`, both AIs ask for a Web search in the opening round.
 */
async function withHangingClis(
  { hangs, searches }: { hangs: Call; searches?: boolean },
  run: (o: ReturnType<typeof fakeContext> & { engine: MeetingEngine; clis: HangingClis }) => Promise<void>,
): Promise<void> {
  const utterance = JSON.stringify({ speech: "調べます", monologue: null, research: "採用事例" });
  const fake = fakeContext({
    run: meetingRun((call, { command }) => (searches && call === "opening" ? (command === "claude" ? claudeJson : codexJson)(utterance) : undefined)),
  });
  const { ctx } = fake;
  const clis = hangingClis(ctx.dataDir);
  const answer = ctx.exec;
  ctx.exec = (command, args, opts) =>
    callOf(promptArg({ command, args, via: "exec" })) === hangs ? exec(command === "claude" ? clis.claudeBin : clis.codexBin, args, opts) : answer(command, args, opts);
  const engine = new MeetingEngine(ctx.dataDir, { emitThrottleMs: 0, agyBin: clis.agyBin });
  try {
    await run({ ...fake, engine, clis });
  } finally {
    engine.stop();
    clis.clean();
    fs.rmSync(ctx.dataDir, { recursive: true, force: true });
  }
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

  it("goes on to the minutes when an AI hits its usage limit in the last round and only one is left", async () => {
    let fakeNow = 1_000_000;
    const { ctx } = fakeContext({
      run: meetingRun((call, ran) => {
        if (call === "discussing") fakeNow += 2 * 60_000; // past the time limit: the last round is next
        return call === "closing" && ran.command === "codex" ? cliFailed(ran, { stdout: codexQuota }) : undefined;
      }),
    });
    const engine = new MeetingEngine(ctx.dataDir, { now: () => fakeNow, emitThrottleMs: 0 });
    try {
      const { id } = await engine.startMeeting(params({ durationMinutes: 1, maxTurns: 80 }), ctx);
      await waitUntil(async () => (await engine.get({ id }, ctx)).status === "finished");
      const done = await engine.get({ id }, ctx);
      assert.equal(done.participants[1]?.departedReason, "使用量の上限");
      assert.ok(done.entries.some((e) => e.kind === "ai" && e.stage === "closing" && e.participantId === "p1"));
      assert.match(done.minutes ?? "", /議事録まで進んだ/);
      assert.deepEqual(systemTexts(done, /一時停止/), []);
    } finally {
      engine.stop();
    }
  });

  it("goes on to the minutes when the time runs out in the opening round with only one AI left", async () => {
    let fakeNow = 1_000_000;
    const { ctx } = fakeContext({
      run: meetingRun((call, ran) => {
        if (call !== "opening" || ran.command !== "codex") return undefined;
        fakeNow += 61_000;
        return cliFailed(ran, { stdout: codexQuota });
      }),
    });
    const engine = new MeetingEngine(ctx.dataDir, { now: () => fakeNow, emitThrottleMs: 0 });
    try {
      const { id } = await engine.startMeeting(params({ durationMinutes: 1 }), ctx);
      await waitUntil(async () => (await engine.get({ id }, ctx)).status === "finished");
    } finally {
      engine.stop();
    }
  });

  it("keeps the meeting going when one save fails, says so once in the log, and saves everything the next time", async () => {
    let failNext = false;
    let turns = 0;
    const { ctx } = fakeContext({
      run: meetingRun((call) => {
        if (call === "discussing" && ++turns === 1) failNext = true; // the save of this very utterance
        return undefined;
      }),
    });
    const engine = new MeetingEngine(ctx.dataDir, { emitThrottleMs: 0 });
    failSaves(engine, () => {
      const fails = failNext;
      failNext = false;
      return fails;
    });
    try {
      const { id } = await engine.startMeeting(params(), ctx);
      await waitUntil(async () => (await engine.get({ id }, ctx)).status === "finished");
      const done = await engine.get({ id }, ctx);
      assert.equal(turns, 2);
      assert.equal(systemTexts(done, /保存できませんでした/).length, 1);
      assert.deepEqual(savedMeeting(ctx.dataDir, id).entries, done.entries);
    } finally {
      engine.stop();
    }
  });

  it("saves the finished meeting by itself once writing works again, with one line in the log for the whole failure", async () => {
    let failures = 3;
    const { ctx } = fakeContext({ run: meetingRun(() => undefined) });
    const engine = new MeetingEngine(ctx.dataDir, { emitThrottleMs: 0, saveRetryMs: 10 });
    failSaves(engine, (m) => m.status === "finished" && failures-- > 0);
    try {
      const { id } = await engine.startMeeting(params(), ctx);
      await waitUntil(() => fs.existsSync(engine.store.fileOf(id)) && savedMeeting(ctx.dataDir, id).status === "finished");
      const saved = savedMeeting(ctx.dataDir, id);
      assert.match(saved.minutes ?? "", /議事録まで進んだ/);
      assert.equal(systemTexts(saved, /保存できませんでした/).length, 1);
      assert.equal((await engine.get({ id }, ctx)).status, "finished");
    } finally {
      engine.stop();
    }
  });

  it("keeps the finished meeting on disk when the retry of an earlier save comes due while it is being saved", async () => {
    let failed = false;
    const { ctx } = fakeContext({ run: meetingRun(() => undefined) });
    const engine = new MeetingEngine(ctx.dataDir, { emitThrottleMs: 0, saveRetryMs: 20 });
    failSaves(engine, (m) => {
      const fails = m.generatingMinutes && !failed;
      failed ||= fails;
      return fails;
    });
    const save = engine.store.save.bind(engine.store);
    engine.store.save = async (m) => {
      await save(m);
      if (m.status === "finished") await new Promise((r) => setTimeout(r, 100)); // a slow disk
    };
    try {
      const { id } = await engine.startMeeting(params(), ctx);
      await waitUntil(async () => (await engine.get({ id }, ctx)).status === "finished");
      assert.equal(failed, true);
      const saved = savedMeeting(ctx.dataDir, id);
      assert.equal(saved.status, "finished");
      assert.match(saved.minutes ?? "", /議事録まで進んだ/);
    } finally {
      engine.stop();
    }
  });

  it("resumes on a message even when saving that message fails", async () => {
    let releaseTurn!: () => void;
    const gate = new Promise<void>((r) => {
      releaseTurn = r;
    });
    let inTurn = false;
    let failNext = false;
    const { ctx } = fakeContext({
      run: meetingRun(async (call) => {
        if (call === "discussing" && !inTurn) {
          inTurn = true;
          await gate;
        }
        return undefined;
      }),
    });
    const engine = new MeetingEngine(ctx.dataDir, { emitThrottleMs: 0 });
    failSaves(engine, () => {
      const fails = failNext;
      failNext = false;
      return fails;
    });
    try {
      const { id } = await engine.startMeeting(params(), ctx);
      await waitUntil(() => inTurn);
      await engine.pause({ id }, ctx);
      releaseTurn();
      await waitUntil(async () => (await engine.get({ id }, ctx)).paused);
      failNext = true;
      await engine.sendMessage({ id, text: "続けてください" }, ctx);
      await waitUntil(async () => (await engine.get({ id }, ctx)).status === "finished");
      assert.ok(savedMeeting(ctx.dataDir, id).entries.some((e) => e.kind === "human" && e.text === "続けてください"));
    } finally {
      engine.stop();
    }
  });

  it("skips one turn on a passing failure, with Claude Code's own words in the log, even when the topic is about logins and limits", async () => {
    const overloaded = 'API Error: 529 {"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}';
    const { ctx } = fakeContext({
      run: meetingRun((call, ran) =>
        call === "opening" && ran.command === "claude"
          ? cliFailed(ran, { stdout: JSON.stringify({ type: "result", is_error: true, duration_ms: 401, result: overloaded }) })
          : undefined,
      ),
    });
    const engine = new MeetingEngine(ctx.dataDir, { emitThrottleMs: 0 });
    try {
      const { id } = await engine.startMeeting(params({ topic: "認証の方式と、使用量の上限をどう決めるか" }), ctx);
      await waitUntil(async () => (await engine.get({ id }, ctx)).status === "finished");
      const done = await engine.get({ id }, ctx);
      assert.deepEqual(systemTexts(done, /^Opus /), [`Opus の発言を飛ばしました（${overloaded}）。`]);
      assert.ok(done.participants.every((p) => p.status === "active"));
    } finally {
      engine.stop();
    }
  });

  it("keeps the time used up to the last save when gasho-daemon restarts in the middle of the discussion", async () => {
    let fakeNow = 1_000_000;
    let turns = 0;
    const { ctx } = fakeContext({
      run: meetingRun(async (call) => {
        if (call !== "discussing") return undefined;
        if (++turns === 2) await new Promise<void>(() => {}); // still generating when gasho-daemon stops
        fakeNow += 60_000;
        return undefined;
      }),
    });
    const engine1 = new MeetingEngine(ctx.dataDir, { now: () => fakeNow, emitThrottleMs: 0 });
    const { id } = await engine1.startMeeting(params({ maxTurns: 80 }), ctx);
    await waitUntil(() => turns === 2);
    engine1.stop();
    fakeNow += 10 * 60_000;

    const engine2 = new MeetingEngine(ctx.dataDir, { now: () => fakeNow, emitThrottleMs: 0 });
    try {
      await engine2.ensureReady(ctx);
      const recovered = await engine2.get({ id }, ctx);
      assert.equal(recovered.elapsedMs, 60_000);
      assert.equal(recovered.runningSince, null);
    } finally {
      engine2.stop();
    }
  });

  it("tells the AI that its Web search failed, not that nothing was found", async () => {
    let afterSearch = "";
    const { ctx } = fakeContext({
      run: meetingRun((call, ran) => {
        const prompt = promptArg(ran);
        if (call === "research") return execError({ killed: true });
        if (call === "opening" && ran.command === "claude") {
          return claudeJson(JSON.stringify({ speech: "ちょっと調べてみます。", monologue: null, research: "採用事例" }));
        }
        if (prompt.includes("あなたが先ほど行った Web 検索の結果")) afterSearch = prompt;
        return undefined;
      }),
    });
    const engine = new MeetingEngine(ctx.dataDir, { emitThrottleMs: 0 });
    try {
      const { id } = await engine.startMeeting(params({ maxTurns: 6 }), ctx);
      await waitUntil(async () => (await engine.get({ id }, ctx)).status === "finished");
      assert.match(afterSearch, /検索できませんでした（時間切れ（60秒））/);
      assert.doesNotMatch(afterSearch, /見つかりませんでした/);
    } finally {
      engine.stop();
    }
  });

  it("says why the minutes cannot be written when Antigravity's folder cannot be made, and writes them on retryMinutes once it can", async () => {
    const { ctx } = fakeContext({ run: meetingRun(() => undefined) });
    const agyDir = path.join(ctx.dataDir, "agy-minutes");
    fs.writeFileSync(agyDir, "not a folder");
    const engine = new MeetingEngine(ctx.dataDir, { emitThrottleMs: 0, agyBin: writeFakeAgy(ctx.dataDir) });
    try {
      const { id } = await engine.startMeeting(params({ minutesWriter: AGY_WRITER }), ctx);
      await waitUntil(async () => (await engine.get({ id }, ctx)).minutesError !== undefined);
      const failed = await engine.get({ id }, ctx);
      assert.equal(failed.status, "minutes");
      assert.equal(failed.generatingMinutes, false);
      assert.ok(failed.minutesError?.includes(agyDir), failed.minutesError);
      assert.match(failed.minutesError ?? "", /ENOTDIR|EEXIST/);
      await waitUntil(() => savedMeeting(ctx.dataDir, id).minutesError === failed.minutesError);

      fs.rmSync(agyDir);
      await engine.retryMinutes({ id }, ctx);
      await waitUntil(async () => (await engine.get({ id }, ctx)).status === "finished");
      assert.match((await engine.get({ id }, ctx)).minutes ?? "", /Antigravity 議事録/);
    } finally {
      engine.stop();
    }
  });

  it("can write the minutes again after a failure nobody foresaw", async () => {
    const { ctx } = fakeContext({ run: meetingRun(() => undefined) });
    const engine = new MeetingEngine(ctx.dataDir, { emitThrottleMs: 0, agyBin: writeFakeAgy(ctx.dataDir) });
    const agyDir = engine.store.agyMinutesDir;
    let broken = true;
    Object.defineProperty(engine.store, "agyMinutesDir", {
      get: () => {
        if (broken) throw new Error("思わぬ失敗");
        return agyDir;
      },
    });
    try {
      const { id } = await engine.startMeeting(params({ minutesWriter: AGY_WRITER }), ctx);
      await waitUntil(async () => (await engine.get({ id }, ctx)).minutesError !== undefined);
      const failed = await engine.get({ id }, ctx);
      assert.equal(failed.generatingMinutes, false);
      assert.match(failed.minutesError ?? "", /思わぬ失敗/);

      broken = false;
      await engine.retryMinutes({ id }, ctx);
      await waitUntil(async () => (await engine.get({ id }, ctx)).status === "finished");
    } finally {
      engine.stop();
    }
  });

  it("tells in every event when a meeting was last removed, so that a screen that missed the event of the removal still learns of it, also after a restart", async () => {
    const { ctx, events } = fakeContext({ run: meetingRun(() => undefined) });
    const removedAts = () => [...new Set(events.splice(0).map((e) => (e.data as MeetingEvent).lastRemovedAt))];
    let engine = new MeetingEngine(ctx.dataDir, { emitThrottleMs: 0 });
    try {
      const run = async () => {
        const { id } = await engine.startMeeting(params(), ctx);
        await waitUntil(async () => (await engine.get({ id }, ctx)).status === "finished");
        return id;
      };
      const first = await run();
      const second = await run();
      assert.deepEqual(removedAts(), [null]);
      await engine.remove({ id: first }, ctx);
      const told = removedAts();
      assert.deepEqual(told.map((t) => typeof t), ["number"]);
      await run();
      assert.deepEqual(removedAts(), told);

      // The screen reads the list again only when this changes: what it saw before the restart must not come again.
      engine.stop();
      engine = new MeetingEngine(ctx.dataDir, { emitThrottleMs: 0 });
      await engine.remove({ id: second }, ctx);
      const afterRestart = removedAts();
      assert.equal(typeof afterRestart.at(-1), "number");
      assert.ok(!afterRestart.some((t) => told.includes(t)));
    } finally {
      engine.stop();
    }
  });

  it("ends what claude, codex and agy run for a meeting, with their children, once it is removed, and records no failure", async () => {
    const cases: { hangs: Call; searches?: boolean; names: string[]; minutesWriter?: MinutesModelConfig }[] = [
      { hangs: "rewrite", names: ["claude"] },
      { hangs: "opening", names: ["claude", "codex"] },
      { hangs: "research", searches: true, names: ["claude", "codex"] },
      { hangs: "router", names: ["claude"] },
      { hangs: "minutes", names: ["claude"] },
      { hangs: "minutes", names: ["codex"], minutesWriter: CODEX_GPT },
      { hangs: "minutes", names: ["agy"], minutesWriter: AGY_WRITER },
    ];
    await Promise.all(
      cases.map(({ hangs, searches, names, minutesWriter = MINUTES_WRITER }) =>
        withHangingClis({ hangs, searches }, async ({ engine, ctx, clis, events, logs }) => {
          const { id } = await engine.startMeeting(params({ minutesWriter }), ctx);
          const hung = await hungOnes(clis, names.length);
          assert.deepEqual(hung.map((h) => h.name).sort(), names);
          assert.ok(hung.every(running));

          await engine.remove({ id }, ctx);
          const told = events.length;
          await waitUntil(() => hung.every(gone));
          await new Promise((r) => setTimeout(r, 100));
          assert.equal(events.length, told);
          assert.deepEqual(logs, []);
          assert.deepEqual(fs.readdirSync(engine.store.meetingsDir), []);
          assert.equal(clis.hung().length, names.length);
        }),
      ),
    );
  });

  it("leaves what another meeting runs alone when a meeting is removed", async () => {
    await withHangingClis({ hangs: "research", searches: true }, async ({ engine, ctx, clis }) => {
      // Finished, with the searches of both its AIs still going on.
      const first = await engine.startMeeting(params(), ctx);
      const ofFirst = await hungOnes(clis, 2);
      await engine.wrapUp({ id: first.id }, ctx);
      await waitUntil(async () => (await engine.get({ id: first.id }, ctx)).status === "finished", 20_000);
      const second = await engine.startMeeting(params(), ctx);
      const ofSecond = (await hungOnes(clis, 4)).slice(2);
      assert.ok([...ofFirst, ...ofSecond].every(running));

      await engine.remove({ id: first.id }, ctx);
      await waitUntil(() => ofFirst.every(gone));
      assert.ok(ofSecond.every(running));
      assert.ok((await engine.get({ id: second.id }, ctx)).participants.every((p) => p.researching));

      await engine.remove({ id: second.id }, ctx);
      await waitUntil(() => ofSecond.every(gone));
    });
  });

  it("leaves nothing running when the plugin stops, not even what goes on after SIGTERM, and records no failure", async () => {
    const daemon = await loadDaemon("conversession");
    const { ctx } = fakeContext();
    ctx.exec = exec;
    const clis = hangingClis(ctx.dataDir, { ignoresTerm: true });
    const env = { GASHO_CLAUDE_BIN: clis.claudeBin, GASHO_CODEX_BIN: clis.codexBin, GASHO_AGY_BIN: clis.agyBin, CODEX_HOME: ctx.dataDir };
    const before = Object.fromEntries(Object.keys(env).map((k) => [k, process.env[k]]));
    Object.assign(process.env, env);
    try {
      const { id } = (await daemon.call("start", params(), ctx)) as MeetingSnapshot;
      const call = new AbortController();
      const models = daemon.definition.methods.models!({ wantCodex: true, wantAntigravity: true }, { ...ctx, signal: call.signal });
      const hung = await hungOnes(clis, 3);
      assert.deepEqual(hung.map((h) => h.name).sort(), ["agy", "claude", "codex"]);

      // As gasho-daemon does: the calls under way are aborted, and `stop` has 5 seconds.
      const at = Date.now();
      call.abort();
      await daemon.stop();
      assert.ok(Date.now() - at < 5_000);
      await waitUntil(() => hung.every(gone), 1_000);
      assert.deepEqual(await models, { codex: [], antigravity: [] });
      assert.deepEqual(systemTexts(savedMeeting(ctx.dataDir, id), /./), []);
    } finally {
      for (const [k, v] of Object.entries(before)) {
        if (v === undefined) delete process.env[k];
        else process.env[k] = v;
      }
      clis.clean();
      fs.rmSync(ctx.dataDir, { recursive: true, force: true });
    }
  });
});
