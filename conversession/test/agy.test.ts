// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { describe, it } from "node:test";
import {
  AGY_MINUTES_AGENT,
  clearAgyModelsCache,
  parseAgyModelsOutput,
  prepareAgyMinutesDir,
  readAgyModels,
  runAgyMinutes,
} from "../src/daemon/agy.ts";

/** Create a fake `agy` executable Node script in `dir`. Never invokes the real `agy`. */
function writeFakeAgy(dir: string, body: string): string {
  const file = path.join(dir, "fake-agy.mjs");
  fs.writeFileSync(file, `#!${process.execPath}\n${body}`, { mode: 0o755 });
  return file;
}

describe("conversession Antigravity minutes support (fake agy only)", () => {
  it("parses `agy models` output with spinner and ANSI escapes into base models and efforts", () => {
    const sample = [
      "\r⠋ Fetching available models...\r⠙ Fetching available models...\r\x1b[0mgemini-4-neon-high             Gemini 4 Neon (High)",
      "gemini-4-neon-xhigh            Gemini 4 Neon (XHigh)",
      "gemini-4-neon-medium           Gemini 4 Neon (Medium)",
      "gemini-4-neon-low              Gemini 4 Neon (Low)",
      "gemini-4-carbon-medium         Gemini 4 Carbon (Medium)",
      "gemini-4-carbon-high           Gemini 4 Carbon (High)",
      "gemini-pro-orchestrator-neon   Orchestrator (Neon)",
      "gemini-pro-orchestrator        Orchestrator (Carbon)",
      "claude-sonnet-5-5-low          Claude Sonnet 5.5 (Low)",
      "claude-sonnet-5-5-high         Claude Sonnet 5.5 (High)",
    ].join("\n");

    const parsed = parseAgyModelsOutput(sample);
    assert.deepEqual(parsed, [
      { id: "gemini-4-neon", name: "Gemini 4 Neon", efforts: ["low", "medium", "high", "xhigh"], defaultEffort: "high" },
      { id: "gemini-4-carbon", name: "Gemini 4 Carbon", efforts: ["medium", "high"], defaultEffort: "medium" },
      { id: "gemini-pro-orchestrator-neon", name: "Orchestrator (Neon)", efforts: [] },
      { id: "gemini-pro-orchestrator", name: "Orchestrator (Carbon)", efforts: [] },
      { id: "claude-sonnet-5-5", name: "Claude Sonnet 5.5", efforts: ["low", "high"], defaultEffort: "low" },
    ]);
  });

  it("reads models via fake `agy models` and returns [] when unauthenticated", async () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "conv-agy-models-"));
    try {
      clearAgyModelsCache();
      const fakeOk = writeFakeAgy(
        dir,
        `
if (process.argv[2] !== "models") process.exit(2);
process.stdout.write("gemini-4-neon-high             Gemini 4 Neon (High)\\n");
process.stdout.write("gemini-4-neon-low              Gemini 4 Neon (Low)\\n");
`,
      );
      const list = await readAgyModels({ agyBin: fakeOk, cwd: dir, skipCache: true });
      assert.deepEqual(list, [
        { id: "gemini-4-neon", name: "Gemini 4 Neon", efforts: ["low", "high"], defaultEffort: "high" },
      ]);

      const fakeLoggedOut = writeFakeAgy(dir, "process.exit(1);\n");
      const empty = await readAgyModels({ agyBin: fakeLoggedOut, cwd: dir, skipCache: true });
      assert.deepEqual(empty, []);
    } finally {
      clearAgyModelsCache();
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  it("prepares custom agent (tools: [], inheritMcp: false) and executable deny-all PreToolUse hook", async () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "conv-agy-prep-"));
    try {
      await prepareAgyMinutesDir(dir);

      const agentFile = path.join(dir, ".agents", "agents", `${AGY_MINUTES_AGENT}.md`);
      const agentText = fs.readFileSync(agentFile, "utf8");
      assert.match(agentText, /^---\nname: conversession-minutes\n/);
      assert.match(agentText, /\nmainAgent: true\n/);
      assert.match(agentText, /\nsubagent: false\n/);
      assert.match(agentText, /\ninheritMcp: false\n/);
      assert.match(agentText, /\ntools: \[\]\n/);
      assert.equal(fs.statSync(agentFile).mode & 0o777, 0o600);

      const hooksFile = path.join(dir, ".agents", "hooks.json");
      const hooks = JSON.parse(fs.readFileSync(hooksFile, "utf8")) as {
        "conversession-minutes": { PreToolUse: { matcher: string; hooks: { type: string; command: string }[] }[] };
      };
      const entry = hooks["conversession-minutes"].PreToolUse[0]!;
      assert.equal(entry.matcher, "*");
      assert.equal(entry.hooks[0]!.type, "command");

      // Execute the generated PreToolUse hook via `sh -c` for file read, shell command, and MCP tool calls.
      for (const toolName of ["read_file", "run_command", "call_mcp_tool"]) {
        const stdout = execFileSync("sh", ["-c", entry.hooks[0]!.command], {
          cwd: path.join(dir, ".agents"),
          input: JSON.stringify({ toolCall: { id: "t1", name: toolName, args: {} } }),
          encoding: "utf8",
        });
        const decision = JSON.parse(stdout.trim()) as { decision: string; reason: string };
        assert.equal(decision.decision, "deny");
        assert.ok(decision.reason.length > 0);
      }
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  it("runs one-shot ACP minutes generation with official flags, model/level selection, and mcpServers: []", async () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "conv-agy-acp-"));
    const logFile = path.join(dir, "acp-log.json");
    try {
      const fakeBin = writeFakeAgy(
        dir,
        `
import fs from "node:fs";
const log = { argv: process.argv.slice(2), cwd: process.cwd(), requests: [] };
const send = (m) => process.stdout.write(JSON.stringify(m) + "\\n");
let buf = "";
process.stdin.setEncoding("utf8");
process.stdin.on("data", (c) => {
  buf += c;
  let i;
  while ((i = buf.indexOf("\\n")) !== -1) {
    const line = buf.slice(0, i).trim();
    buf = buf.slice(i + 1);
    if (!line) continue;
    const req = JSON.parse(line);
    log.requests.push(req);
    fs.writeFileSync(${JSON.stringify(logFile)}, JSON.stringify(log));
    if (req.method === "initialize") {
      send({ jsonrpc: "2.0", id: req.id, result: { protocolVersion: 1, agentCapabilities: {} } });
    } else if (req.method === "session/new") {
      send({
        jsonrpc: "2.0",
        id: req.id,
        result: {
          sessionId: "sess-1",
          configOptions: [
            { id: "model", category: "model", currentValue: "gemini-4-neon", options: [{ value: "gemini-4-neon" }, { value: "gemini-4-carbon" }] },
            { id: "thought_level", category: "thought_level", currentValue: "high", options: [{ value: "low" }, { value: "medium" }, { value: "high" }] },
          ],
        },
      });
    } else if (req.method === "session/set_config_option") {
      send({
        jsonrpc: "2.0",
        id: req.id,
        result: {
          configOptions: [
            { id: "model", category: "model", currentValue: req.params.value, options: [{ value: "gemini-4-neon" }, { value: "gemini-4-carbon" }] },
            { id: "thought_level", category: "thought_level", currentValue: "medium", options: [{ value: "low" }, { value: "medium" }, { value: "high" }] },
          ],
        },
      });
    } else if (req.method === "session/prompt") {
      send({ jsonrpc: "2.0", method: "session/update", params: { sessionId: "sess-1", update: { sessionUpdate: "agent_message_chunk", content: { type: "text", text: "## 合意点\\n- テスト合意\\n" } } } });
      send({ jsonrpc: "2.0", method: "session/update", params: { sessionId: "sess-1", update: { sessionUpdate: "agent_message_chunk", content: { type: "text", text: "## ネクストアクション\\n- 実行する" } } } });
      send({ jsonrpc: "2.0", id: req.id, result: { stopReason: "end_turn" } });
    }
  }
});
`,
      );

      const agyDir = path.join(dir, "agy-minutes");
      const out = await runAgyMinutes({
        config: { agent: "antigravity", model: "gemini-4-carbon", modelLabel: "Gemini 4 Carbon", effort: "low" },
        prompt: "議事録を書いてください",
        agyDir,
        timeoutMs: 10_000,
        agyBin: fakeBin,
      });

      assert.equal(out.ok, true);
      if (out.ok) {
        assert.match(out.text, /## 合意点/);
        assert.match(out.text, /## ネクストアクション/);
      }

      const recorded = JSON.parse(fs.readFileSync(logFile, "utf8")) as {
        argv: string[];
        cwd: string;
        requests: { method: string; params: Record<string, unknown> }[];
      };
      assert.deepEqual(recorded.argv, ["acp", "--agent", AGY_MINUTES_AGENT]);
      assert.equal(recorded.cwd, agyDir);
      assert.deepEqual(
        recorded.requests.map((r) => r.method),
        ["initialize", "session/new", "session/set_config_option", "session/set_config_option", "session/prompt"],
      );
      assert.deepEqual(recorded.requests[0]!.params.clientCapabilities, {
        fs: { readTextFile: false, writeTextFile: false },
        terminal: false,
      });
      assert.deepEqual(recorded.requests[1]!.params.mcpServers, []);
      assert.deepEqual(recorded.requests[2]!.params, { sessionId: "sess-1", configId: "model", value: "gemini-4-carbon" });
      assert.deepEqual(recorded.requests[3]!.params, { sessionId: "sess-1", configId: "thought_level", value: "low" });
      assert.equal(recorded.requests.filter((r) => r.method === "session/prompt").length, 1);
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  it("aborts immediately as command_violation on tool_call update or session/request_permission", async () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "conv-agy-viol-"));
    try {
      const toolCallFake = writeFakeAgy(
        dir,
        `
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
    else if (req.method === "session/new") send({ jsonrpc: "2.0", id: req.id, result: { sessionId: "s1", configOptions: [] } });
    else if (req.method === "session/prompt") {
      send({ jsonrpc: "2.0", method: "session/update", params: { sessionId: "s1", update: { sessionUpdate: "tool_call", toolCallId: "t1", name: "read_file" } } });
    }
  }
});
`,
      );
      const out1 = await runAgyMinutes({
        config: { agent: "antigravity", model: "", modelLabel: "Antigravity", effort: "" },
        prompt: "minutes",
        agyDir: path.join(dir, "d1"),
        timeoutMs: 10_000,
        agyBin: toolCallFake,
      });
      assert.equal(out1.ok, false);
      if (!out1.ok) assert.equal(out1.kind, "command_violation");

      const permReplies = path.join(dir, "perm-reply.json");
      const permFake = writeFakeAgy(
        dir,
        `
import fs from "node:fs";
const send = (m) => process.stdout.write(JSON.stringify(m) + "\\n");
let buf = "";
process.stdin.setEncoding("utf8");
process.stdin.on("data", (c) => {
  buf += c;
  let i;
  while ((i = buf.indexOf("\\n")) !== -1) {
    const msg = JSON.parse(buf.slice(0, i));
    buf = buf.slice(i + 1);
    if (msg.id === 99 && msg.result) {
      fs.writeFileSync(${JSON.stringify(permReplies)}, JSON.stringify(msg.result));
    } else if (msg.method === "initialize") send({ jsonrpc: "2.0", id: msg.id, result: { protocolVersion: 1 } });
    else if (msg.method === "session/new") send({ jsonrpc: "2.0", id: msg.id, result: { sessionId: "s1", configOptions: [] } });
    else if (msg.method === "session/prompt") {
      send({ jsonrpc: "2.0", id: 99, method: "session/request_permission", params: { sessionId: "s1", toolCall: { name: "run_command" }, options: [{ kind: "reject_once", optionId: "deny-1" }] } });
    }
  }
});
`,
      );
      const out2 = await runAgyMinutes({
        config: { agent: "antigravity", model: "", modelLabel: "Antigravity", effort: "" },
        prompt: "minutes",
        agyDir: path.join(dir, "d2"),
        timeoutMs: 10_000,
        agyBin: permFake,
      });
      assert.equal(out2.ok, false);
      if (!out2.ok) assert.equal(out2.kind, "command_violation");
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  it("refuses to silently fall back to another model when the requested model is unavailable, and classifies -32000 as auth", async () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "conv-agy-err-"));
    try {
      const missingModelFake = writeFakeAgy(
        dir,
        `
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
      send({ jsonrpc: "2.0", id: req.id, result: { sessionId: "s1", configOptions: [{ id: "model", category: "model", currentValue: "gemini-4-neon", options: [{ value: "gemini-4-neon" }] }] } });
    } else if (req.method === "session/prompt") {
      throw new Error("should not prompt when requested model is unavailable");
    }
  }
});
`,
      );
      const out1 = await runAgyMinutes({
        config: { agent: "antigravity", model: "gemini-unknown", modelLabel: "Unknown", effort: "" },
        prompt: "minutes",
        agyDir: path.join(dir, "d1"),
        timeoutMs: 10_000,
        agyBin: missingModelFake,
      });
      assert.equal(out1.ok, false);
      if (!out1.ok) assert.match(out1.reason, /gemini-unknown/);

      const authFake = writeFakeAgy(
        dir,
        `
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
      send({ jsonrpc: "2.0", id: req.id, error: { code: -32000, message: "Authentication required" } });
    }
  }
});
`,
      );
      const out2 = await runAgyMinutes({
        config: { agent: "antigravity", model: "gemini-4-neon", modelLabel: "Gemini 4 Neon", effort: "high" },
        prompt: "minutes",
        agyDir: path.join(dir, "d2"),
        timeoutMs: 10_000,
        agyBin: authFake,
      });
      assert.equal(out2.ok, false);
      if (!out2.ok) assert.equal(out2.kind, "auth");
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  it("ends as a cut connection does, 20 times over, when agy ends at once or stops reading", async () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "conv-agy-ends-"));
    try {
      const run = (agyBin: string) =>
        runAgyMinutes({
          config: { agent: "antigravity", model: "", modelLabel: "Antigravity", effort: "" },
          prompt: "minutes",
          agyDir: path.join(dir, "d"),
          timeoutMs: 10_000,
          agyBin,
        });
      const endsAtOnce = path.join(dir, "ends-at-once");
      fs.writeFileSync(endsAtOnce, "#!/bin/sh\nexit 0\n", { mode: 0o755 });
      // Closed before the answer, so that the next request always meets a closed pipe.
      const stopsReading = path.join(dir, "stops-reading");
      fs.writeFileSync(
        stopsReading,
        `#!/bin/sh\nexec 0<&-\necho '{"jsonrpc":"2.0","id":1,"result":{}}'\nsleep 0.05\necho 'Not logged in' >&2\nexit 1\n`,
        { mode: 0o755 },
      );
      for (let i = 0; i < 20; i++) {
        assert.deepEqual(await run(endsAtOnce), { ok: false, kind: "error", reason: "Antigravity との接続が切れました" });
        assert.deepEqual(await run(stopsReading), { ok: false, kind: "auth", reason: "ログイン切れ" });
      }
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });
});
