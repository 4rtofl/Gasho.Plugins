// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The gallery of the parts (sdk/gallery; 4rtofl/Gasho.Epic#1677): a plugin that is built and checked as the others are,
// and never released. What it shows is in its own tests (sdk/gallery/test/gallery.rs).
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { checkBuilt, checkPlugins, readPlugins } from "../release.ts";

const ROOT = path.resolve(import.meta.dirname, "..", "..");
const FOLDER = "sdk/gallery";

test("the gallery passes the checks of npm run check, and is not among the plugins released", () => {
  const { plugins, samples, problems } = checkPlugins(ROOT);
  assert.deepEqual(problems, []);
  assert.deepEqual(samples.map((s) => s.folder), [FOLDER]);
  assert.ok(plugins.length > 0 && !plugins.some((p) => p.folder === FOLDER || p.manifest.id === "gallery"));
  assert.ok(!readPlugins(ROOT).some((p) => p.folder === FOLDER));
});

test("the gallery that npm run build makes passes the checks of a release", () => {
  execFileSync("npm", ["run", "build", "-w", FOLDER], { cwd: ROOT, stdio: ["ignore", "ignore", "inherit"] });
  const { samples } = checkPlugins(ROOT);
  const built = checkBuilt(ROOT, FOLDER, samples[0]!.manifest);
  assert.ok("components" in built, JSON.stringify(built));
  assert.deepEqual(
    built.components.map((c) => [c.file, c.world]),
    [
      ["daemon.wasm", "gasho:plugin/daemon-plugin@2.2"],
      ["hub.wasm", "gasho:plugin/hub-plugin@2.2"],
    ],
  );
  // It is a dist/ that a Gasho server takes as a plugin being developed (gasho-hub plugin add --link).
  assert.deepEqual(fs.readdirSync(path.join(ROOT, FOLDER, "dist")).sort(), ["daemon.js", "daemon.wasm", "gasho-plugin.json", "hub.wasm"]);
});
