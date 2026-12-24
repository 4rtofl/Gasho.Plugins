// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The Rust of the plugins of plugin API 2 (gasho-plugin.json `wasm`; scripts/component.ts):
//
// - build: builds the components of a plugin into its dist/, after gasho-plugin build: a plugin's package.json runs it in
//   its build script, `gasho-plugin build && node ../scripts/wasm.ts build`, and one with neither web nor daemon, which has
//   no JavaScript to build, `node ../scripts/wasm.ts build` alone. It needs cargo with the target wasm32-wasip3 and
//   wasm-tools
// - cargo: runs cargo on the Cargo workspace one world at a time (cargoRuns), in place of `cargo <command> --workspace`,
//   which would build the SDK with several worlds: `node scripts/wasm.ts cargo clippy --all-targets -- -D warnings`.
//   Stops at the first run that fails. --root runs it on another working tree (a release runs the scripts of main on
//   the commit it checks out)
//
//   node scripts/wasm.ts build [<plugin folder>]
//   node scripts/wasm.ts cargo [--root <folder>] <command> [<args>…]
import { spawnSync } from "node:child_process";
import path from "node:path";
import { buildComponents, cargoRuns } from "./component.ts";

const USAGE = "usage: node scripts/wasm.ts build [<plugin folder>] | cargo [--root <folder>] <command> [<args>…]";

if (import.meta.main) {
  const [command, ...rest] = process.argv.slice(2);
  try {
    let root = path.resolve(import.meta.dirname, "..");
    if (command === "cargo" && rest[0] === "--root" && rest[1]) root = path.resolve(rest.splice(0, 2)[1]!);
    if (command === "build") {
      buildComponents(root, path.relative(root, path.resolve(rest[0] ?? ".")), (line) => console.log(line));
    } else if (command === "cargo" && rest[0]) {
      for (const args of cargoRuns(root, rest[0], rest.slice(1))) {
        console.log(`cargo ${args.join(" ")}`);
        const ran = spawnSync("cargo", args, { cwd: root, stdio: "inherit" });
        if (ran.status !== 0) throw new Error(`cargo ${args.join(" ")}: ${ran.error?.message ?? `exited with ${ran.status ?? ran.signal}`}`);
      }
    } else {
      throw new Error(USAGE);
    }
  } catch (e) {
    console.error(e instanceof Error ? e.message : String(e));
    process.exitCode = 1;
  }
}
