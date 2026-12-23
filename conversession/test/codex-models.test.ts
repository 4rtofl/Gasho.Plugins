// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { describe, it } from "node:test";
import { fakeContext, loadDaemon } from "../../test/daemon.ts";
import {
  clearCodexModelsCache,
  parseAppServerModels,
  parseModelsCache,
  readCodexModels,
  readCodexModelsFromAppServer,
} from "../src/daemon/codex-models.ts";
import type { DaemonModelsResponse } from "../src/types.ts";

describe("codex-models", () => {
  it("parses models_cache.json filtering visibility=list and sorting by priority", () => {
    const models = parseModelsCache({
      models: [
        {
          slug: "gpt-6-luna",
          display_name: "GPT-6-Luna",
          visibility: "list",
          priority: 9,
          default_reasoning_level: "medium",
          supported_reasoning_levels: [{ effort: "low" }, { effort: "medium" }, { effort: "high" }],
        },
        {
          slug: "hidden-internal",
          display_name: "Hidden",
          visibility: "hide",
          priority: 0,
          supported_reasoning_levels: [{ effort: "low" }],
        },
        {
          slug: "gpt-6.3-astra",
          display_name: "GPT-6.3-Astra",
          visibility: "list",
          priority: 1,
          default_reasoning_level: "low",
          supported_reasoning_levels: [{ effort: "low" }, { effort: "high" }, { effort: "ultra" }],
        },
      ],
    });
    assert.deepEqual(models, [
      { id: "gpt-6.3-astra", name: "GPT-6.3-Astra", efforts: ["low", "high", "ultra"], defaultEffort: "low" },
      { id: "gpt-6-luna", name: "GPT-6-Luna", efforts: ["low", "medium", "high"], defaultEffort: "medium" },
    ]);
  });

  it("parses app-server model/list pages, skipping hidden entries and reading nextCursor", () => {
    const page = parseAppServerModels({
      data: [
        { model: "gpt-6.3-astra", displayName: "GPT-6.3-Astra", defaultReasoningEffort: "low", supportedReasoningEfforts: [{ reasoningEffort: "low" }, { reasoningEffort: "max" }] },
        { model: "secret", displayName: "Secret", hidden: true, supportedReasoningEfforts: [] },
      ],
      nextCursor: "page-2",
    });
    assert.deepEqual(page, {
      models: [{ id: "gpt-6.3-astra", name: "GPT-6.3-Astra", efforts: ["low", "max"], defaultEffort: "low" }],
      nextCursor: "page-2",
    });
  });

  it("reads models from models_cache.json in CODEX_HOME without spawning codex", async () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "codex-home-cache-"));
    try {
      fs.writeFileSync(
        path.join(dir, "models_cache.json"),
        JSON.stringify({
          models: [
            {
              slug: "gpt-6.2-sol",
              display_name: "GPT-6.2-Sol",
              visibility: "list",
              priority: 2,
              default_reasoning_level: "low",
              supported_reasoning_levels: [{ effort: "low" }, { effort: "medium" }],
            },
          ],
        }),
      );
      const models = await readCodexModels({ codexHome: dir, codexBin: "/nonexistent/codex" });
      assert.deepEqual(models, [{ id: "gpt-6.2-sol", name: "GPT-6.2-Sol", efforts: ["low", "medium"], defaultEffort: "low" }]);
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  it("falls back to codex app-server model/list (with pagination) when models_cache.json is missing", async () => {
    clearCodexModelsCache();
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "codex-home-rpc-"));
    const fakeBin = path.join(dir, "fake-codex");
    try {
      fs.writeFileSync(
        fakeBin,
        `#!/usr/bin/env node
process.stdin.setEncoding("utf8");
let buf = "";
process.stdin.on("data", (chunk) => {
  buf += chunk;
  for (const line of buf.split("\\n")) {
    if (!line.trim()) continue;
    const msg = JSON.parse(line);
    if (msg.method === "initialize") {
      process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id: msg.id, result: {} }) + "\\n");
    } else if (msg.method === "model/list") {
      if (!msg.params.cursor) {
        process.stdout.write(JSON.stringify({
          jsonrpc: "2.0",
          id: msg.id,
          result: {
            data: [{ model: "gpt-6.3-astra", displayName: "GPT-6.3-Astra", defaultReasoningEffort: "low", supportedReasoningEfforts: [{ reasoningEffort: "low" }, { reasoningEffort: "ultra" }] }],
            nextCursor: "c2"
          }
        }) + "\\n");
      } else {
        process.stdout.write(JSON.stringify({
          jsonrpc: "2.0",
          id: msg.id,
          result: {
            data: [{ model: "gpt-6.2-sol", displayName: "GPT-6.2-Sol", defaultReasoningEffort: "medium", supportedReasoningEfforts: [{ reasoningEffort: "medium" }] }]
          }
        }) + "\\n");
      }
    }
  }
  buf = buf.slice(buf.lastIndexOf("\\n") + 1);
});
`,
        { mode: 0o755 },
      );

      const models = await readCodexModels({ codexHome: path.join(dir, "empty"), codexBin: fakeBin, cwd: dir });
      assert.deepEqual(models, [
        { id: "gpt-6.3-astra", name: "GPT-6.3-Astra", efforts: ["low", "ultra"], defaultEffort: "low" },
        { id: "gpt-6.2-sol", name: "GPT-6.2-Sol", efforts: ["medium"], defaultEffort: "medium" },
      ]);
    } finally {
      clearCodexModelsCache();
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  it("ends with the models read so far, 20 times over, when codex ends at once or stops reading", async () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "codex-ends-"));
    try {
      const endsAtOnce = path.join(dir, "ends-at-once");
      fs.writeFileSync(endsAtOnce, "#!/bin/sh\nexit 0\n", { mode: 0o755 });
      // Closed before the answer, so that the next request always meets a closed pipe.
      const stopsReading = path.join(dir, "stops-reading");
      const page = { jsonrpc: "2.0", id: 2, result: { data: [{ model: "gpt-6.3-astra", displayName: "GPT-6.3-Astra" }], nextCursor: "c2" } };
      fs.writeFileSync(
        stopsReading,
        `#!/bin/sh\nread -r a\necho '{"jsonrpc":"2.0","id":1,"result":{}}'\nread -r b\nexec 0<&-\necho '${JSON.stringify(page)}'\nsleep 0.05\n`,
        { mode: 0o755 },
      );
      for (let i = 0; i < 20; i++) {
        assert.deepEqual(await readCodexModelsFromAppServer(endsAtOnce, dir), []);
        assert.deepEqual(await readCodexModelsFromAppServer(stopsReading, dir), [{ id: "gpt-6.3-astra", name: "GPT-6.3-Astra", efforts: [] }]);
      }
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  it("exposes models method via loadDaemon", async () => {
    const daemon = await loadDaemon("conversession");
    const { ctx } = fakeContext();
    const res = (await daemon.call("models", {}, ctx)) as DaemonModelsResponse;
    assert.ok(Array.isArray(res.codex));
    await daemon.stop();
  });
});
