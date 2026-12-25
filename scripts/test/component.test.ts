// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Plugin API 2.1 (4rtofl/Gasho.Epic#1673): wit/ only adds to 2.0, and a component of either is checked (component.ts).
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { inspectComponent, witAt } from "../component.ts";

const ROOT = path.resolve(import.meta.dirname, "..", "..");
const WIT = path.join(ROOT, "wit");
/** wit/ as it was when plugin API 2.0 was released (without its deps/): what the plugins built for it import. */
const WIT_2_0 = path.join(import.meta.dirname, "fixtures", "wit-2.0");
const PERMISSIONS_2_1 = ["github.read", "github.write", "files.read", "session.read", "session.ask"];

const run = (command: string, args: string[]) => execFileSync(command, args, { cwd: ROOT, encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] });
const temp = () => fs.mkdtempSync(path.join(os.tmpdir(), "gasho-plugins-component-"));

/** The declarations of a WIT file: its text without comments, a space for each run of white space. */
const declarations = (dir: string, file: string) =>
  fs
    .readFileSync(path.join(dir, file), "utf8")
    .replace(/\/\/.*$/gm, "")
    .replace(/\s+/g, " ")
    .trim();

/** The daemon part of plugin API 2.0 that does nothing and imports all there is (wasm-tools' dummy). */
function daemonOf20(): string {
  const dir = temp();
  const wit = path.join(dir, "wit");
  fs.cpSync(WIT_2_0, wit, { recursive: true });
  fs.cpSync(path.join(WIT, "deps"), path.join(wit, "deps"), { recursive: true });
  run("wasm-tools", ["component", "embed", "--dummy", wit, "-w", "daemon-plugin", "-o", path.join(dir, "core.wasm")]);
  run("wasm-tools", ["component", "new", path.join(dir, "core.wasm"), "-o", path.join(dir, "daemon.wasm")]);
  return path.join(dir, "daemon.wasm");
}

test("wit/ is right, and has every declaration of plugin API 2.0 as it was: what is new says since when", () => {
  assert.match(run("wasm-tools", ["component", "wit", WIT]), /^package gasho:plugin@2\.\d+\.0/m);
  const dir = witAt(WIT, 0);
  try {
    const files = fs.readdirSync(WIT_2_0).sort();
    assert.ok(files.length > 0);
    for (const f of files) assert.equal(declarations(dir, f), declarations(WIT_2_0, f), f);
    // A file that came later has nothing of 2.0.
    for (const f of fs.readdirSync(dir).filter((f) => f.endsWith(".wit") && !files.includes(f))) assert.equal(declarations(dir, f), "package gasho:plugin@2.0.0;", f);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("a component the SDK makes with all of plugin API 2.1 is right for wasm.api 2.1 with the permissions of what it imports, and for no older one", () => {
  run("cargo", ["build", "--quiet", "--release", "--target", "wasm32-wasip3", "-p", "gasho-plugin", "--features", "daemon", "--example", "plugin_api_2_1"]);
  const file = path.join(ROOT, "target", "wasm32-wasip3", "release", "examples", "plugin_api_2_1.wasm");
  const inspect = (api: string, permissions: string[]) => inspectComponent(file, "daemon", api, WIT, permissions);
  const right = inspect("2.1", PERMISSIONS_2_1);
  assert.ok(!("problem" in right), JSON.stringify(right));
  assert.equal(right.world, "gasho:plugin/daemon-plugin@2.1");
  assert.deepEqual(inspect("2.0", []), { problem: "it is of the plugin API 2.1, not of wasm.api 2.0 or before" });

  const without = (...left: string[]) => inspect("2.1", PERMISSIONS_2_1.filter((p) => !left.includes(p)));
  const problem = (what: string, needs: string) => ({ problem: `it uses ${what}, which needs ${needs} in wasm.permissions` });
  assert.deepEqual(without("github.read", "github.write"), problem("gasho:plugin/github", "github.read or github.write"));
  assert.deepEqual(without("github.write"), right);
  assert.deepEqual(without("files.read"), problem("gasho:plugin/files", "files.read"));
  assert.deepEqual(without("session.read"), problem("messages of gasho:plugin/sessions", "session.read"));
  assert.deepEqual(without("session.ask"), problem("ask-copy of gasho:plugin/sessions", "session.ask"));
});

test("a component of plugin API 2.0 is right as before: with github's permission only for wasm.api 2.1", () => {
  const file = daemonOf20();
  const right = inspectComponent(file, "daemon", "2.0", WIT);
  assert.ok(!("problem" in right), JSON.stringify(right));
  assert.equal(right.world, "gasho:plugin/daemon-plugin@2.0");
  assert.deepEqual(inspectComponent(file, "daemon", "2.1", WIT, ["process", "github.read"]), right);
  assert.deepEqual(inspectComponent(file, "daemon", "2.1", WIT, ["process"]), { problem: "it uses gasho:plugin/github, which needs github.read or github.write in wasm.permissions" });
  const other = inspectComponent(file, "hub", "2.0", WIT);
  assert.ok("problem" in other && /not a component of the world gasho:plugin\/hub-plugin/.test(other.problem), JSON.stringify(other));
});
