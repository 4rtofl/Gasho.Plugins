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
