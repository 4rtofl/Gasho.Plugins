// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Records what the daemon part in TypeScript asks the agents and gives of their answers, which the samples
// (test/samples.ts) cannot: it runs the agents itself, not with ctx.exec. The daemon part in Rust is checked against
// fixtures/peeks.json (test/peek.rs), and this goes with the TypeScript.
//
//   node --disable-warning=ExperimentalWarning kaimami/test/record.ts [--check]
import fs from "node:fs";
import path from "node:path";
import { fakeContext, loadDaemon } from "../../test/daemon.ts";
import { configure } from "../src/daemon/peek.ts";
import type { Peek } from "../src/types.ts";
import { claudeAnswer, fakeSpawn, tempDir, type Played } from "./fake.ts";

const FILE = path.join(import.meta.dirname, "fixtures", "peeks.json");
for (const name of ["GASHO_CLAUDE_BIN", "GASHO_CODEX_BIN", "GASHO_AGY_BIN"]) delete process.env[name];
process.env.HOME = tempDir("home");

interface Case {
  name: string;
  agent?: string;
  settings?: Record<string, unknown>;
  params?: Record<string, unknown>;
  /** What the agent answers; none: it does not answer in time. */
  says?: string;
}

const Q = "なぜ sleep？";
const AGENTS = ["claude", "codex", "antigravity"];
const cases: Case[] = [
  ...AGENTS.flatMap((agent): Case[] => [
    { name: `${agent}: no question`, agent, says: "いま: `sleep 25` を実行中" },
    { name: `${agent}: a question`, agent, params: { question: Q }, says: "答え" },
    { name: `${agent}: out of time`, agent, settings: { timeoutSeconds: 10 } },
    ...["haiku", "sonnet", "session"].map((model): Case => ({ name: `${agent}: the setting model ${model}`, agent, settings: { model }, params: { model: "m-1" }, says: "答え" })),
  ]),
  ...[...["", " \n\u3000\ufeff\u00a0", "  なぜ\n sleep？ \u3000\ufeff", "\u0085なぜ\u0085", "x".repeat(1000), "😀".repeat(500), "- 箇条書き", '"引用" \\ と $(x)'].entries()].map(
    ([n, question]): Case => ({ name: `question ${n}`, params: { question }, says: "答え" }),
  ),
  ...[600, 100, 99, 0, -1, 2000, 2001, 250.4, 250.5, 1e9, "300", null, true].map((maxChars): Case => ({ name: `maxChars ${JSON.stringify(maxChars)}`, settings: { maxChars }, params: { question: Q }, says: "答え" })),
  ...["opus", "", 1, null].map((model): Case => ({ name: `the setting model ${JSON.stringify(model)}`, settings: { model }, says: "答え" })),
  ...[9, 0, 10.4, 10.5, 55, 110, 111, "20", null].map((timeoutSeconds): Case => ({ name: `timeoutSeconds ${JSON.stringify(timeoutSeconds)}`, settings: { timeoutSeconds } })),
  ...[
    ["as long as three times maxChars", "あ".repeat(300)],
    ["one longer", "あ".repeat(301)],
    ["emoji, cut between two", "😀".repeat(151)],
    ["much longer", "1 行目\n".repeat(200)],
  ].map(([name, says]): Case => ({ name: `an answer ${name}`, settings: { maxChars: 100 }, says })),
];

/** The agent of a case: what it was asked, once it was. */
function agentOf(c: Case, asked: { prompt?: string; model?: string }): (p: Played) => void {
  if (c.agent === "codex")
    return (p) => {
      asked.prompt = p.args[3];
      if (c.says === undefined) return;
      p.say(c.says);
      p.exit(0);
    };
  if (c.agent === "antigravity")
    return (p) => {
      if (p.args[0] !== "acp") return p.exit(0);
      p.onLine = (line) => {
        const m = JSON.parse(line) as { id: number; method: string; params: { prompt?: { text: string }[] } };
        const reply = (result: object) => p.say({ jsonrpc: "2.0", id: m.id, result });
        if (m.method === "initialize") reply({ protocolVersion: 1 });
        if (m.method === "session/fork") reply({ sessionId: "f1" });
        if (m.method !== "session/prompt") return;
        asked.prompt = m.params.prompt?.[0]?.text;
        if (c.says === undefined) return;
        p.say({ jsonrpc: "2.0", method: "session/update", params: { sessionId: "f1", update: { sessionUpdate: "agent_message_chunk", content: { type: "text", text: c.says } } } });
        reply({ stopReason: "end_turn" });
      };
    };
  return (p) => {
    asked.prompt = p.args[p.args.indexOf("-p") + 1];
    const model = p.args.indexOf("--model");
    if (model >= 0) asked.model = p.args[model + 1];
    if (c.says === undefined) return;
    p.say(claudeAnswer(c.says));
    p.exit(0);
  };
}

const daemon = await loadDaemon("kaimami");
const claude = tempDir("claude");
fs.mkdirSync(path.join(claude, "projects", "-work-app"), { recursive: true });
// Without a reply, so that --model is only that of the setting.
fs.writeFileSync(path.join(claude, "projects", "-work-app", "s1.jsonl"), "{}\n");

const lines: string[] = [];
// The time limit alone does not keep Node.js running.
const awake = setInterval(() => {}, 1000);
for (const c of cases) {
  const asked: { prompt?: string; model?: string } = {};
  const { spawn } = fakeSpawn(agentOf(c, asked));
  // Seconds of 20 ms for the cases without an answer: enough for agy to be asked before the time is up.
  configure({ spawn, claudeDir: () => claude, second: c.says === undefined ? 20 : 1000 });
  const { ctx } = fakeContext({ session: { cwd: "/work/app", sessionId: "s1" }, settings: c.settings });
  (ctx.session as { agent?: string }).agent = c.agent ?? "claude";
  const out = await (daemon.call("peek", { waiter: "w1", ...c.params }, ctx) as Promise<Peek>).then(
    (r) => ({ answer: r.answer }),
    (e: Error) => ({ error: e.message }),
  );
  const file = path.join(ctx.dataDir, "answers", "s1.json");
  const kept = fs.existsSync(file) ? (JSON.parse(fs.readFileSync(file, "utf8")) as { peeks: { question: string }[] }).peeks[0]?.question : undefined;
  lines.push(JSON.stringify({ ...c, asked, out, kept }));
}
clearInterval(awake);
const text = `[\n${lines.join(",\n")}\n]\n`;
if (process.argv.includes("--check")) {
  const same = fs.existsSync(FILE) && fs.readFileSync(FILE, "utf8") === text;
  console.log(same ? "the fixture is as it is recorded now" : `${FILE} is not as it is recorded now`);
  process.exitCode = same ? 0 : 1;
} else {
  fs.mkdirSync(path.dirname(FILE), { recursive: true });
  fs.writeFileSync(FILE, text);
  console.log(`${lines.length} peeks`);
}
