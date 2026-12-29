// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The minor versions of plugin API 2 (2.1: 4rtofl/Gasho.Epic#1673, 2.2: 4rtofl/Gasho.Epic#1677): wit/ only adds to
// those before, and a component of each is checked (component.ts).
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { inspectComponent, witAt } from "../component.ts";

const ROOT = path.resolve(import.meta.dirname, "..", "..");
const WIT = path.join(ROOT, "wit");
/** wit/ as it was at plugin API 2.`minor` (without its deps/): what the plugins built for it import and export. */
const witOf = (minor: number) => path.join(import.meta.dirname, "fixtures", `wit-2.${minor}`);
const BEFORE = [0, 1];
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

/** The daemon part of plugin API 2.`minor` that does nothing and imports all there is (wasm-tools' dummy). */
function daemonOf(minor: number): string {
  const dir = temp();
  const wit = path.join(dir, "wit");
  fs.cpSync(witOf(minor), wit, { recursive: true });
  fs.cpSync(path.join(WIT, "deps"), path.join(wit, "deps"), { recursive: true });
  run("wasm-tools", ["component", "embed", "--dummy", wit, "-w", "daemon-plugin", "-o", path.join(dir, "core.wasm")]);
  run("wasm-tools", ["component", "new", path.join(dir, "core.wasm"), "-o", path.join(dir, "daemon.wasm")]);
  return path.join(dir, "daemon.wasm");
}

for (const minor of BEFORE) {
  test(`wit/ is right, and has every declaration of plugin API 2.${minor} as it was: what is new says since when`, () => {
    assert.match(run("wasm-tools", ["component", "wit", WIT]), /^package gasho:plugin@2\.\d+\.0/m);
    const dir = witAt(WIT, minor);
    try {
      const files = fs.readdirSync(witOf(minor)).sort();
      assert.ok(files.length > 0);
      for (const f of files) assert.equal(declarations(dir, f), declarations(witOf(minor), f), f);
      // A file that came later has nothing of it.
      const later = fs.readdirSync(dir).filter((f) => f.endsWith(".wit") && !files.includes(f));
      for (const f of later) assert.equal(declarations(dir, f), `package gasho:plugin@2.${minor}.0;`, f);
      run("wasm-tools", ["component", "wit", dir]);
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });
}

test("the views of each world are those of ui-2 from plugin API 2.2 on: nothing else of a world was taken away", () => {
  const worlds = (dir: string) => declarations(dir, "plugin.wit");
  assert.equal(worlds(WIT).match(/export ui-2;/g)?.length, 3);
  const before = worlds(WIT).replace("package gasho:plugin@2.2.0;", "package gasho:plugin@2.1.0;").replaceAll("export ui-2;", "export ui;");
  assert.equal(before, worlds(witOf(1)));
});

test("a component the SDK makes exports ui-2, and is right for wasm.api 2.2 with the permissions of what it imports, and for no older one", () => {
  run("cargo", ["build", "--quiet", "--release", "--target", "wasm32-wasip3", "-p", "gasho-plugin", "--features", "daemon", "--example", "plugin_api"]);
  const file = path.join(ROOT, "target", "wasm32-wasip3", "release", "examples", "plugin_api.wasm");
  const inspect = (api: string, permissions: string[]) => inspectComponent(file, "daemon", api, WIT, permissions);
  const right = inspect("2.2", PERMISSIONS_2_1);
  assert.ok(!("problem" in right), JSON.stringify(right));
  assert.equal(right.world, "gasho:plugin/daemon-plugin@2.2");
  assert.match(run("wasm-tools", ["component", "wit", file]), /^\s*export gasho:plugin\/ui-2@2\.2\.0;$/m);
  for (const api of ["2.0", "2.1"]) {
    assert.deepEqual(inspect(api, PERMISSIONS_2_1), { problem: `2.2 の component です（wasm.api は ${api}）。wasm.api を 2.2 以上にしてください。` });
  }

  // Plugin API 2.3 added to gasho-plugin.json alone: its components are still of the WIT 2.2.
  assert.deepEqual(inspect("2.3", PERMISSIONS_2_1), right);

  const without = (...left: string[]) => inspect("2.2", PERMISSIONS_2_1.filter((p) => !left.includes(p)));
  const problem = (what: string, needs: string) => ({ problem: `it uses ${what}, which needs ${needs} in wasm.permissions` });
  assert.deepEqual(without("github.read", "github.write"), problem("gasho:plugin/github", "github.read or github.write"));
  assert.deepEqual(without("github.write"), right);
  assert.deepEqual(without("files.read"), problem("gasho:plugin/files", "files.read"));
  assert.deepEqual(without("session.read"), problem("messages of gasho:plugin/sessions", "session.read"));
  assert.deepEqual(without("session.ask"), problem("ask-copy of gasho:plugin/sessions", "session.ask"));
});

test("a component of plugin API 2.0 is right as before: with github's permission only for wasm.api 2.1", () => {
  const file = daemonOf(0);
  const right = inspectComponent(file, "daemon", "2.0", WIT);
  assert.ok(!("problem" in right), JSON.stringify(right));
  assert.equal(right.world, "gasho:plugin/daemon-plugin@2.0");
  assert.deepEqual(inspectComponent(file, "daemon", "2.1", WIT, ["process", "github.read"]), right);
  assert.deepEqual(inspectComponent(file, "daemon", "2.1", WIT, ["process"]), { problem: "it uses gasho:plugin/github, which needs github.read or github.write in wasm.permissions" });
  const other = inspectComponent(file, "hub", "2.0", WIT);
  assert.ok("problem" in other && /not a component of the world gasho:plugin\/hub-plugin/.test(other.problem), JSON.stringify(other));
});

test("a component of plugin API 2.1, which exports ui, is right as before for wasm.api 2.1 and later", () => {
  const file = daemonOf(1);
  for (const api of ["2.1", "2.2"]) {
    const right = inspectComponent(file, "daemon", api, WIT, PERMISSIONS_2_1);
    assert.ok(!("problem" in right), JSON.stringify(right));
    assert.equal(right.world, "gasho:plugin/daemon-plugin@2.1");
  }
  assert.ok("problem" in inspectComponent(file, "daemon", "2.0", WIT));
});
