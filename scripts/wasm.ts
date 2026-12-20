// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Builds the components of a plugin of plugin API 2 (gasho-plugin.json `wasm`) into its dist/, after gasho-plugin build:
// a plugin's package.json runs it in its build script, `gasho-plugin build && node ../scripts/wasm.ts build`. It
// needs cargo with the target wasm32-wasip3 and wasm-tools (scripts/component.ts).
//
//   node scripts/wasm.ts build [<plugin folder>]
import path from "node:path";
import { buildComponents } from "./component.ts";

if (import.meta.main) {
  const [command, folder = "."] = process.argv.slice(2);
  try {
    if (command !== "build") throw new Error("usage: node scripts/wasm.ts build [<plugin folder>]");
    const root = path.resolve(import.meta.dirname, "..");
    buildComponents(root, path.relative(root, path.resolve(folder)), (line) => console.log(line));
  } catch (e) {
    console.error(e instanceof Error ? e.message : String(e));
    process.exitCode = 1;
  }
}
