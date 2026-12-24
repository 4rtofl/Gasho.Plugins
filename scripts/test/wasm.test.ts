// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { cargoRuns } from "../component.ts";

/** Writes files, by their path from `root`. */
function write(root: string, files: Record<string, string>): void {
  for (const [file, text] of Object.entries(files)) {
    fs.mkdirSync(path.dirname(path.join(root, file)), { recursive: true });
    fs.writeFileSync(path.join(root, file), text);
  }
}

test("cargo runs once a world: the SDK with each of its features, a plugin's crate with each part of its wasm alone, any other crate as it is", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "gasho-plugins-cargo-"));
  write(root, {
    "Cargo.toml": '[workspace]\nmembers = ["sdk", "two", "hub-only", "tool"]\n',
    "sdk/Cargo.toml": '[package]\nname = "gasho-plugin"\n\n[features]\ndaemon = []\nhub = []\napp = []\n',
    "two/Cargo.toml": '[package]\nname = "gasho-plugin-two"\n\n[features]\ndefault = ["daemon"]\ndaemon = []\napp = []\n',
    "two/gasho-plugin.json": JSON.stringify({ id: "two", wasm: { api: "2.0", daemon: "daemon.wasm", app: "app.wasm" } }),
    "hub-only/Cargo.toml": '[package]\nname = "gasho-plugin-hub-only"\n\n[features]\nhub = []\n',
    "hub-only/gasho-plugin.json": JSON.stringify({ id: "hub-only", wasm: { api: "2.0", hub: "hub.wasm" } }),
    "tool/Cargo.toml": '[package]\nname = "tool"\n',
  });
  assert.deepEqual(cargoRuns(root, "clippy", ["--all-targets", "--", "-D", "warnings"]), [
    ["clippy", "-p", "gasho-plugin", "--features", "daemon", "--all-targets", "--", "-D", "warnings"],
    ["clippy", "-p", "gasho-plugin", "--features", "hub", "--all-targets", "--", "-D", "warnings"],
    ["clippy", "-p", "gasho-plugin", "--features", "app", "--all-targets", "--", "-D", "warnings"],
    ["clippy", "-p", "gasho-plugin-two", "--no-default-features", "--features", "daemon", "--all-targets", "--", "-D", "warnings"],
    ["clippy", "-p", "gasho-plugin-two", "--no-default-features", "--features", "app", "--all-targets", "--", "-D", "warnings"],
    ["clippy", "-p", "gasho-plugin-hub-only", "--no-default-features", "--features", "hub", "--all-targets", "--", "-D", "warnings"],
    ["clippy", "-p", "tool", "--all-targets", "--", "-D", "warnings"],
  ]);
});

test("a part that a plugin's crate has and its wasm does not yet is run too: it is written before the plugin moves to it", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "gasho-plugins-cargo-"));
  write(root, {
    "Cargo.toml": '[workspace]\nmembers = ["moving"]\n',
    "moving/Cargo.toml": '[package]\nname = "gasho-plugin-moving"\n\n[features]\ndefault = ["daemon"]\ndaemon = []\nhub = []\n',
    "moving/gasho-plugin.json": JSON.stringify({ id: "moving", wasm: { api: "2.2", daemon: "daemon.wasm" } }),
  });
  assert.deepEqual(
    cargoRuns(root, "test", []).map((r) => r.at(-1)),
    ["daemon", "hub"],
  );
});

test("a plugin's crate made before its gasho-plugin.json has a wasm runs for each part it has a feature for, alone", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "gasho-plugins-cargo-"));
  write(root, {
    "Cargo.toml": '[workspace]\nmembers = ["moving"]\n',
    "moving/Cargo.toml": '[package]\nname = "gasho-plugin-moving"\n\n[features]\ndefault = ["daemon"]\ndaemon = ["gasho-plugin/daemon"]\n',
    "moving/gasho-plugin.json": JSON.stringify({ id: "moving", daemon: { js: "daemon.js" } }),
  });
  assert.deepEqual(cargoRuns(root, "test", []), [["test", "-p", "gasho-plugin-moving", "--no-default-features", "--features", "daemon"]]);
});

test("the plugins that move their daemon part to Rust have a crate of the workspace, whose source is beside the TypeScript, or in src/ with one of more parts", () => {
  const root = path.resolve(import.meta.dirname, "..", "..");
  const runs = cargoRuns(root, "test", []).map((r) => r.join(" "));
  for (const id of ["git", "github", "just-chat", "kanban", "conversession"]) {
    assert.ok(runs.includes(`test -p gasho-plugin-${id} --no-default-features --features daemon`), id);
    const lib = /^path = "(src\/(?:daemon\/)?lib\.rs)"$/m.exec(fs.readFileSync(path.join(root, id, "Cargo.toml"), "utf8"))?.[1];
    assert.ok(lib && fs.existsSync(path.join(root, id, lib)), id);
  }
});
