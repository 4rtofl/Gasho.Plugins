// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The parts of a plugin of plugin API 2 that are WebAssembly components (gasho-plugin.json `wasm`): building them from
// the plugin's crate (buildComponents, which `npm run build` runs through scripts/wasm.ts), and checking a built one
// before it is released (inspectComponent, which release.ts runs on each component in a plugin's dist/): it is a
// component, of the world of its part (gasho:plugin/daemon-plugin, hub-plugin or app-plugin of wit/), of a plugin API
// 2.N no newer than its wasm.api, importing nothing but what that world does, and not too large to hand out.
//
// Both run wasm-tools (https://github.com/bytecodealliance/wasm-tools; $WASM_TOOLS, or wasm-tools on the PATH), and
// buildComponents cargo, with the target wasm32-wasip3 (rust-toolchain.toml).
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

/** A part of a plugin that is a component, and the world of wit/ it is built for. */
export const WORLDS = { daemon: "daemon-plugin", hub: "hub-plugin", app: "app-plugin" } as const;
export type PartKind = keyof typeof WORLDS;
export const PARTS = Object.keys(WORLDS) as PartKind[];

/** The largest component that is released: every working server downloads a daemon part. */
export const MAX_COMPONENT_BYTES = 16 * 1024 * 1024;

/** A component's preamble: \0asm, then the version 0x0d of the component model's layer 1. */
const COMPONENT_HEADER = Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x0d, 0x00, 0x01, 0x00]);
const GASHO_RE = /^\s*(?:import|export) gasho:plugin\/[\w-]+@(\d+)\.(\d+)\.(\d+);\s*$/gm;

const wasmTools = () => process.env.WASM_TOOLS || "wasm-tools";

/** Whether wasm-tools is there to run. */
export function hasWasmTools(): boolean {
  try {
    execFileSync(wasmTools(), ["--version"], { stdio: "ignore" });
    return true;
  } catch {
    return false;
  }
}

/** What wasm-tools says, or the first line of why it failed. */
function tool(args: string[]): { ok: true; out: string } | { ok: false; why: string } {
  try {
    return { ok: true, out: execFileSync(wasmTools(), args, { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], maxBuffer: 64 * 1024 * 1024 }) };
  } catch (e) {
    const err = e as { stderr?: string; message?: string; code?: string };
    if (err.code === "ENOENT") throw new Error(`${wasmTools()} is not there: install wasm-tools (cargo install --locked wasm-tools@1.264.0), or name it in $WASM_TOOLS`);
    const lines = (err.stderr || err.message || "").split("\n").map((l) => l.trim()).filter((l) => l && !l.startsWith("Caused by"));
    return { ok: false, why: lines.slice(0, 3).join(" ").replace(/^error: /, "") };
  }
}

export interface Inspected {
  /** The world it is of: gasho:plugin/daemon-plugin@2.N, N the newest minor version of what it imports and exports. */
  world: string;
  size: number;
}

/**
 * Checks the component `file` of the part `part`, built for wasm.api `api` ("2.N"), against the WIT of `wit`: it is a
 * component; what it imports and exports of gasho:plugin is of plugin API 2.M with M up to N; it targets the world of
 * its part (imports only what the world imports, and exports what the world exports); and it is up to
 * MAX_COMPONENT_BYTES. Gives the world, or the problem.
 */
export function inspectComponent(file: string, part: PartKind, api: string, wit: string): Inspected | { problem: string } {
  const data = fs.readFileSync(file);
  if (data.length > MAX_COMPONENT_BYTES) return { problem: `it is ${data.length} bytes, more than the ${MAX_COMPONENT_BYTES} a component may be` };
  if (!data.subarray(0, COMPONENT_HEADER.length).equals(COMPONENT_HEADER)) {
    return { problem: "it is not a component (of the component model): build it for wasm32-wasip3" };
  }
  const read = tool(["component", "wit", file]);
  if (!read.ok) return { problem: `it is not a component wasm-tools can read (${read.why})` };
  const versions = [...read.out.matchAll(GASHO_RE)].map((m) => ({ major: Number(m[1]), minor: Number(m[2]) }));
  if (versions.length === 0) return { problem: "it is not a component of a plugin: it imports and exports nothing of gasho:plugin" };
  const allowed = Number(/^2\.(\d+)$/.exec(api)?.[1] ?? -1);
  const wrong = versions.find((v) => v.major !== 2 || v.minor > allowed);
  if (wrong) return { problem: `it is of the plugin API ${wrong.major}.${wrong.minor}, not of wasm.api ${api} or before` };
  const world = `gasho:plugin/${WORLDS[part]}`;
  const targets = tool(["component", "targets", wit, file, "--world", world]);
  if (!targets.ok) return { problem: `it is not a component of the world ${world} (${targets.why})` };
  return { world: `${world}@2.${Math.max(...versions.map((v) => v.minor))}`, size: data.length };
}

/** A crate's [package] name, from its Cargo.toml. */
export function crateName(cargoToml: string): string | undefined {
  const pkg = /^\[package\]\s*$([\s\S]*?)(?=^\[|(?![\s\S]))/m.exec(cargoToml)?.[1] ?? "";
  return /^\s*name\s*=\s*"([^"]+)"/m.exec(pkg)?.[1];
}

/** A crate's [package] version, from its Cargo.toml. */
export function crateVersion(cargoToml: string): string | undefined {
  const pkg = /^\[package\]\s*$([\s\S]*?)(?=^\[|(?![\s\S]))/m.exec(cargoToml)?.[1] ?? "";
  return /^\s*version\s*=\s*"([^"]+)"/m.exec(pkg)?.[1];
}

/** The features of a crate's Cargo.toml. */
export function crateFeatures(cargoToml: string): string[] {
  const features = /^\[features\]\s*$([\s\S]*?)(?=^\[|(?![\s\S]))/m.exec(cargoToml)?.[1] ?? "";
  return [...features.matchAll(/^\s*([\w-]+)\s*=/gm)].map((m) => m[1]!);
}

/** The members of the workspace of the root's Cargo.toml. */
export function workspaceMembers(cargoToml: string): string[] {
  const members = /^\s*members\s*=\s*\[([^\]]*)\]/m.exec(cargoToml)?.[1] ?? "";
  return [...members.matchAll(/"([^"]+)"/g)].map((m) => m[1]!);
}

/**
 * The runs of `cargo <command> <args>` that check the workspace of `root`, one world at a time: the SDK's features are
 * worlds (a build has one), so no run takes the whole workspace, which would join every crate's features. A crate
 * with a gasho-plugin.json (a plugin's) is run once for each of its parts, with that part's feature alone: the parts of
 * its `wasm`, or, while it has none (its crate is made before its daemon.js is replaced), those of PARTS that are
 * features of the crate. Any other crate is run once for each part of PARTS that is one of its features (the SDK), or
 * once as it is. Each run is the arguments of cargo.
 */
export function cargoRuns(root: string, command: string, args: string[]): string[][] {
  const members = workspaceMembers(fs.readFileSync(path.join(root, "Cargo.toml"), "utf8"));
  return members.flatMap((folder) => {
    const toml = fs.readFileSync(path.join(root, folder, "Cargo.toml"), "utf8");
    const name = crateName(toml);
    if (!name) throw new Error(`${folder}/Cargo.toml: it has no [package] name`);
    const manifest = path.join(root, folder, "gasho-plugin.json");
    const features = crateFeatures(toml);
    const worlds = PARTS.filter((p) => features.includes(p));
    if (fs.existsSync(manifest)) {
      const { wasm } = JSON.parse(fs.readFileSync(manifest, "utf8")) as WasmManifest;
      return (wasm ? PARTS.filter((p) => wasm[p]) : worlds).map((p) => [command, "-p", name, "--no-default-features", "--features", p, ...args]);
    }
    if (worlds.length === 0) return [[command, "-p", name, ...args]];
    return worlds.map((p) => [command, "-p", name, "--features", p, ...args]);
  });
}

interface WasmManifest {
  id: string;
  wasm?: { api: string } & Partial<Record<PartKind, string>>;
}

/**
 * Builds the components of the plugin in `folder` (gasho-plugin.json `wasm`) into its dist/, each from the plugin's
 * crate with the feature of its part (cargo build --release --target wasm32-wasip3), and checks each
 * (inspectComponent; without wasm-tools, it says so and checks none: a release checks them all the same). Its
 * dist/gasho-plugin.json goes first and comes back last, as gasho-plugin build has it, so that
 * a Gasho server that watches the folder takes the whole build. Throws when one cannot be built or is not right.
 */
export function buildComponents(root: string, folder: string, log: (line: string) => void = () => {}): void {
  const dir = path.join(root, folder);
  const m = JSON.parse(fs.readFileSync(path.join(dir, "gasho-plugin.json"), "utf8")) as WasmManifest;
  if (!m.wasm) return;
  const name = crateName(fs.readFileSync(path.join(dir, "Cargo.toml"), "utf8"));
  if (!name) throw new Error(`${folder}/Cargo.toml: it has no [package] name`);
  const dist = path.join(dir, "dist");
  const manifest = path.join(dist, "gasho-plugin.json");
  const built = fs.existsSync(manifest) ? fs.readFileSync(manifest) : undefined;
  fs.mkdirSync(dist, { recursive: true });
  fs.rmSync(manifest, { force: true });
  for (const part of PARTS) {
    const file = m.wasm[part];
    if (!file) continue;
    execFileSync("cargo", ["build", "--release", "--target", "wasm32-wasip3", "-p", name, "--no-default-features", "--features", part], { cwd: root, stdio: "inherit" });
    const out = path.join(root, "target", "wasm32-wasip3", "release", `${name.replaceAll("-", "_")}.wasm`);
    const to = path.join(dist, file);
    fs.mkdirSync(path.dirname(to), { recursive: true });
    fs.copyFileSync(out, to);
    if (!hasWasmTools()) {
      log(`${m.id}: built ${file}, not checked: there is no ${wasmTools()} (cargo install --locked wasm-tools@1.264.0)`);
      continue;
    }
    const inspected = inspectComponent(to, part, m.wasm.api, path.join(root, "wit"));
    if ("problem" in inspected) throw new Error(`${folder}/dist/${file}: ${inspected.problem}`);
    log(`${m.id}: built ${file} (world ${inspected.world}, ${inspected.size} bytes)`);
  }
  if (built) fs.writeFileSync(manifest, built);
}
