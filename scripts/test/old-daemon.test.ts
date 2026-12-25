// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { pathToFileURL } from "node:url";
import type { DaemonPluginDefinition } from "@gasho/plugin-sdk/daemon";
import { updateNeeded, UPDATE_NEEDED } from "../../old-daemon/src/daemon/index.ts";
import { CallError, fakeContext, loadDaemon } from "../../test/daemon.ts";

const ROOT = path.resolve(import.meta.dirname, "..", "..");
const FIXTURE = "scripts/test/fixtures/old";

test("every method of a daemon.js left for an old gasho-daemon tells the person to update gasho-daemon and the Gasho server", async () => {
  assert.match(UPDATE_NEEDED, /もっと新しい gasho-daemon と Gasho サーバーが要ります/);
  // No version: which one serves the plugin API of a wasm.api is not the same for all plugins.
  assert.doesNotMatch(UPDATE_NEEDED, /\d/);
  const daemon = await loadDaemon(FIXTURE);
  assert.deepEqual(Object.keys(daemon.kinds), ["list", "remove"]);
  for (const method of Object.keys(daemon.kinds)) {
    await assert.rejects(daemon.call(method, {}, fakeContext().ctx), { name: "CallError", message: UPDATE_NEEDED, user: true });
  }
});

test("it has every method of the plugins that move to Rust", async () => {
  for (const id of ["git", "github", "just-chat", "kanban", "conversession"]) {
    const manifest = JSON.parse(fs.readFileSync(path.join(ROOT, id, "gasho-plugin.json"), "utf8")) as { methods: Record<string, unknown> };
    const { methods, start } = updateNeeded(manifest);
    assert.deepEqual(Object.keys(methods), Object.keys(manifest.methods), id);
    assert.equal(start, undefined);
    for (const f of Object.values(methods)) {
      const thrown = await Promise.resolve().then(() => f({}, fakeContext().ctx)).catch((e: unknown) => new CallError(e));
      assert.ok(thrown instanceof CallError && thrown.user && thrown.message === UPDATE_NEEDED, id);
    }
  }
});

test("gasho-plugin build bundles it into one daemon.js, which runs without the repository", async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "gasho-old-daemon-"));
  try {
    execFileSync(process.execPath, [path.join(ROOT, "node_modules/@gasho/plugin-sdk/bin/gasho-plugin.mjs"), "build", path.join(ROOT, FIXTURE)], { stdio: "pipe" });
    fs.cpSync(path.join(ROOT, FIXTURE, "dist", "daemon.js"), path.join(dir, "daemon.mjs"));
    const { default: plugin } = (await import(pathToFileURL(path.join(dir, "daemon.mjs")).href)) as { default: DaemonPluginDefinition };
    assert.deepEqual(Object.keys(plugin.methods), ["list", "remove"]);
    await assert.rejects(async () => plugin.methods.list!({}, fakeContext().ctx), { message: UPDATE_NEEDED, gashoPluginError: true });
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
    fs.rmSync(path.join(ROOT, FIXTURE, "dist"), { recursive: true, force: true });
  }
});
