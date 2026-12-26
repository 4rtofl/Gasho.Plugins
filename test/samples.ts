// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Records what a daemon part in TypeScript (src/daemon/index.ts) answers, as samples that the same part in Rust is
// checked against (gasho_plugin::samples, sdk/src/samples.rs), when a plugin's daemon part moves to Rust
// (docs/development.md, "daemon の部分を Rust に移す").
//
//   npm run samples -- git              records the scenes of git/test/scenes.ts into git/test/samples/<name>.json
//   npm run samples -- --check git      only says which files are not as they are recorded now
//
// A scene (Scene) is a row of calls to one daemon part, started anew: what a call leaves (the files of its data-dir, what
// its modules keep) is there for the next. A sample (Sample) holds all that the calls were given and all that they gave,
// so that it is enough by itself once the TypeScript is gone. It is the same each time it is recorded:
//
// - the time stands still (Scene.now, Call.now) but for what a command is said to have taken (tookMs)
// - crypto.randomUUID gives 00000000-0000-4000-8000-000000000001 and so on (gasho_plugin::random_uuid does on the fake host)
// - the data-dir is "<data-dir>" in every text, in the scene as in the sample; `replace` does the same for other folders
// - the commands of a call are sorted: which of those run at the same time started first says nothing
//
// A text (stdout, stderr, a file) is a string; one of several lines is { lines }, joined with "\n"; JSON is { json }.
import crypto from "node:crypto";
import fs from "node:fs";
import { syncBuiltinESMExports } from "node:module";
import os from "node:os";
import path from "node:path";
import { mock } from "node:test";
import { isDeepStrictEqual } from "node:util";
import type { ExecError, ExecResult } from "@gasho/plugin-sdk/daemon";
import { CallError, fakeContext, loadDaemon, type FakeSession, type Ran } from "./daemon.ts";

const ROOT = path.resolve(import.meta.dirname, "..");
const DATA_DIR = "<data-dir>";
/** The time of a scene that gives none. */
const NOW = Date.UTC(2026, 0, 1);

/** The session of a scene. The url of a repository is that of GitHub, as gasho-daemon gives it. */
export type SceneSession = Omit<FakeSession, "github" | "repos"> & {
  github?: { owner: string; name: string };
  repos?: { path: string; github?: { owner: string; name: string }; branch?: string }[];
};

/** A command's answer: its stdout, both outputs, or execError's error; with how long it took, when that matters. */
export type SceneAnswer = string | (Partial<ExecResult> & { tookMs?: number }) | Error | { fails: Error; tookMs?: number };

export type SceneRun = (ran: Ran) => SceneAnswer | Promise<SceneAnswer>;

/** A message of a session's conversation (WIT sessions.message). */
export interface SceneMessage {
  id?: string;
  role: "user" | "assistant";
  text: string;
}

export interface SceneCall {
  method: string;
  /** What the method is given, or a function of the answers of the calls before (undefined for one that failed). */
  params?: Record<string, unknown> | unknown[] | string | number | boolean | null | ((answers: unknown[]) => unknown);
  /** The time from this call on. */
  now?: number;
  /** For this call only, in place of the scene's. `session: null`: a call about no session. */
  session?: SceneSession | null;
  settings?: Record<string, unknown>;
  folders?: string[];
  run?: SceneRun;
  /**
   * The session's conversation as gasho-daemon gives it to the Rust (sessions.messages), in place of the transcript the
   * TypeScript reads: the scene writes that one itself (in `params`, a function).
   */
  messages?: SceneMessage[];
  /** Waits this long (real milliseconds) without a command before the call is over: for what goes on after the answer by way of files. */
  settleMs?: number;
}

/** The daemon part's start (in Rust, init), where the scene is of one that needs it. */
export interface SceneStart extends Pick<SceneCall, "now" | "settings" | "folders" | "run" | "settleMs"> {
  start: true;
}

export interface Scene {
  /** The sample's file name, without .json. */
  name: string;
  /** What it shows, for those who read the sample. */
  about?: string;
  /** Milliseconds since the Unix epoch. */
  now?: number;
  machine?: { id: string; name: string };
  session?: SceneSession;
  settings?: Record<string, unknown>;
  folders?: string[];
  /** What is in the data-dir at first, by path: a text as it is, or a value, written as JSON. A path that ends in "/" is a folder. */
  files?: Record<string, unknown>;
  /** Answers every command. One it does not answer stops the recording. */
  run?: SceneRun;
  /** Folders outside the data-dir whose paths differ each time, by path, with what to write in their place ("<work>"). */
  replace?: Record<string, string>;
  calls: (SceneCall | SceneStart)[];
}

export type Text = string | { lines: string[] } | { json: unknown };

/** How a command ended: with 0, or one of exitCode, notFound, timedOut and tooLarge. */
export interface SampleAnswer {
  exitCode?: number;
  notFound?: true;
  timedOut?: true;
  tooLarge?: true;
  stdout?: Text;
  stderr?: Text;
  tookMs?: number;
}

export interface SampleCommand {
  command: string;
  args: string[];
  via: Ran["via"];
  cwd?: string;
  env?: Record<string, string>;
  maxAgeSeconds?: number;
  repo?: string;
  timeoutMs?: number;
  maxBuffer?: number;
  answer: SampleAnswer;
}

export interface SampleSession {
  id: string;
  cwd: string;
  name?: string;
  managed: boolean;
  github?: { owner: string; name: string; url: string };
  branch?: string;
  repos: { path: string; github?: { owner: string; name: string; url: string }; branch?: string }[];
}

/** What a call gave: its answer, the message of a PluginError, or that it failed otherwise. */
export type SampleResult = { answer: unknown } | { error: string } | { failed: true };

export interface SampleCall {
  start?: true;
  method?: string;
  kind?: "read" | "write";
  params?: unknown;
  now?: number;
  session?: SampleSession | null;
  settings?: Record<string, unknown>;
  folders?: string[];
  messages?: SceneMessage[];
  commands: SampleCommand[];
  result?: SampleResult;
  /** What the call changed in the data-dir, by path: the new text, "folder" for a path that ends in "/", null for what is gone. */
  files: Record<string, Text | null>;
}

export interface Sample {
  plugin: string;
  scene: string;
  about?: string;
  given: {
    now: number;
    machine: { id: string; name: string };
    session?: SampleSession;
    settings: Record<string, unknown>;
    folders: string[];
    files: Record<string, Text>;
  };
  calls: SampleCall[];
}

/** A value with `f` on every string of it, keys too. */
function mapStrings(v: unknown, f: (s: string) => string): unknown {
  if (typeof v === "string") return f(v);
  if (Array.isArray(v)) return v.map((x) => mapStrings(x, f));
  if (typeof v !== "object" || v === null) return v;
  return Object.fromEntries(Object.entries(v).map(([k, x]) => [f(k), mapStrings(x, f)]));
}

/** An object without the keys whose value is undefined. */
function defined<T extends object>(o: T): T {
  return Object.fromEntries(Object.entries(o).filter(([, v]) => v !== undefined)) as T;
}

/** The value of a text that is a JSON object or array; undefined for any other, and for half a surrogate pair, which Rust does not read. */
function jsonOf(text: string): object | undefined {
  if (!/^\s*[[{]/.test(text) || /\\ud[89a-f]/i.test(text)) return undefined;
  try {
    return JSON.parse(text) as object;
  } catch {
    return undefined;
  }
}

function plain(text: string): Text {
  const lines = text.split("\n");
  return lines.length > 2 ? { lines } : text;
}

/** What a command wrote: as JSON only when nothing of the text is lost by it. */
function output(text: string): Text {
  const json = jsonOf(text);
  return json !== undefined && JSON.stringify(json) === text ? { json } : plain(text);
}

/** A file, as JSON whatever its spaces are: files are compared by what they hold. */
function fileText(text: string): Text {
  const json = jsonOf(text);
  return json === undefined ? plain(text) : { json };
}

/** The folders (paths that end in "/", "folder") and files of `dir`, by path. */
function snapshot(dir: string, outward: (s: string) => string): Map<string, Text> {
  const found = new Map<string, Text>();
  for (const e of fs.readdirSync(dir, { recursive: true, withFileTypes: true })) {
    const file = path.join(e.parentPath, e.name);
    const name = path.relative(dir, file).split(path.sep).join("/");
    if (e.isDirectory()) found.set(outward(`${name}/`), "folder");
    else found.set(outward(name), fileText(outward(new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(fs.readFileSync(file)))));
  }
  return new Map([...found].sort(([a], [b]) => (a < b ? -1 : 1)));
}

function changes(before: Map<string, Text>, after: Map<string, Text>): Record<string, Text | null> {
  const changed: Record<string, Text | null> = {};
  for (const name of [...new Set([...before.keys(), ...after.keys()])].sort()) {
    const now = after.get(name);
    if (now === undefined) changed[name] = null;
    else if (!isDeepStrictEqual(before.get(name), now)) changed[name] = now;
  }
  return changed;
}

function sampleSession(s: SceneSession): SampleSession {
  const github = (g?: { owner: string; name: string }) => g && { owner: g.owner, name: g.name, url: `https://github.com/${g.owner}/${g.name}` };
  return defined({
    id: s.sessionId ?? "s1",
    cwd: s.cwd,
    name: s.name,
    managed: s.managed ?? true,
    github: github(s.github),
    branch: s.gitBranch,
    repos: (s.repos ?? []).map((r) => defined({ path: r.path, github: github(r.github), branch: r.branch })),
  });
}

const fakeSession = (s: SampleSession): FakeSession => ({ sessionId: s.id, cwd: s.cwd, name: s.name, managed: s.managed, github: s.github, gitBranch: s.branch, repos: s.repos });

const OPTIONS = ["cwd", "env", "maxAgeSeconds", "repo", "timeoutMs", "maxBuffer"] as const;

/** The options of a command, those left out or undefined not there. */
function optionsOf(ran: Ran): Partial<SampleCommand> {
  const given = (ran.options ?? {}) as Record<string, unknown>;
  const unknown = Object.keys(given).filter((k) => !(OPTIONS as readonly string[]).includes(k));
  if (unknown.length > 0) throw new Error(`test/samples.ts does not know the option ${unknown.join(", ")} of ${ran.command} ${ran.args.join(" ")}`);
  const env = given.env && Object.fromEntries(Object.entries(given.env).sort(([a], [b]) => (a < b ? -1 : 1)));
  return defined(Object.fromEntries(OPTIONS.map((k) => [k, k === "env" ? env : given[k]])));
}

/** How a scene's answer ended, and what the daemon part gets: the error with the message gasho-daemon gives it (its github.rs and exec.ts). */
function answerOf(given: SceneAnswer, ran: Ran): { answer: SampleAnswer; gives: ExecResult | Error } {
  const wrapped = typeof given === "object" && "fails" in given;
  const a = wrapped ? given.fails : given;
  const tookMs = typeof given === "object" && "tookMs" in given ? given.tookMs : undefined;
  if (!(a instanceof Error)) {
    const { stdout = "", stderr = "" } = typeof a === "string" ? { stdout: a } : (a as Partial<ExecResult>);
    return { answer: defined({ stdout: stdout === "" ? undefined : output(stdout), stderr: stderr === "" ? undefined : output(stderr), tookMs }), gives: { stdout, stderr } };
  }
  const { code, killed, stdout, stderr } = a as Partial<ExecError>;
  if (stdout === undefined || stderr === undefined) throw a;
  const line = [ran.command, ...ran.args].join(" ");
  const ended =
    code === "ENOENT"
      ? { how: { notFound: true as const }, message: `${ran.command}: spawn ${ran.command} ENOENT` }
      : /\(output too large\)/.test(a.message)
        ? { how: { tooLarge: true as const }, message: `Command failed: ${line} (output too large)\n${stderr}` }
        : killed
          ? { how: { timedOut: true as const }, message: `Command failed: ${line} (stopped (took too long or was aborted))\n${stderr}` }
          : { how: { exitCode: Number(code) }, message: `Command failed: ${line} (exit code ${code})\n${stderr}` };
  const stopped = "tooLarge" in ended.how || "timedOut" in ended.how;
  return {
    answer: defined({ ...ended.how, stdout: stdout === "" ? undefined : output(stdout), stderr: stderr === "" ? undefined : output(stderr), tookMs }),
    gives: Object.assign(new Error(ended.message), { code: stopped ? undefined : code, killed: stopped, stdout, stderr }),
  };
}

/** crypto.randomUUID gives the UUIDs of a row, 00000000-0000-4000-8000-000000000001 first, until what it returns is called. */
function countUuids(): () => void {
  let n = 0;
  const next = () => `00000000-0000-4000-8000-${String(++n).padStart(12, "0")}` as const;
  const was = crypto.randomUUID;
  crypto.randomUUID = next;
  syncBuiltinESMExports();
  Object.defineProperty(globalThis.crypto, "randomUUID", { value: next, configurable: true });
  return () => {
    crypto.randomUUID = was;
    syncBuiltinESMExports();
    delete (globalThis.crypto as { randomUUID?: unknown }).randomUUID;
  };
}

/** A scene's answer with `f` on what the command wrote. */
function swapAnswer(a: SceneAnswer, f: (s: string) => string): SceneAnswer {
  if (typeof a === "string") return f(a);
  if (a instanceof Error) {
    const { stdout, stderr } = a as Partial<ExecError>;
    return Object.assign(new Error(a.message), a, stdout === undefined ? {} : { stdout: f(stdout), stderr: f(stderr ?? "") });
  }
  if ("fails" in a) return { ...a, fails: swapAnswer(a.fails, f) as Error };
  return defined({ ...a, stdout: a.stdout === undefined ? undefined : f(a.stdout), stderr: a.stderr === undefined ? undefined : f(a.stderr) });
}

let scenes = 0;

/**
 * Records a scene of the plugin in `folder` (loadDaemon's). `onFailed` is told why a call failed when it is not for the
 * person: the sample says only that it did. One at a time: it stops the time and the UUIDs of the whole process.
 */
export async function record(folder: string, scene: Scene, onFailed?: (call: string, cause: unknown) => void): Promise<Sample> {
  const dataDir = fs.mkdtempSync(path.join(fs.realpathSync(os.tmpdir()), "gasho-samples-"));
  const swaps: [string, string][] = [[dataDir, DATA_DIR], ...Object.entries(scene.replace ?? {})];
  // Half a surrogate pair is no text in Rust, which has U+FFFD in its place.
  const outText = (s: string) => swaps.reduce((t, [real, mark]) => t.replaceAll(real, mark), s).replace(/\p{Surrogate}/gu, "\uFFFD");
  const inText = (s: string) => swaps.reduce((t, [real, mark]) => t.replaceAll(mark, real), s);
  const outward = <T>(v: T) => mapStrings(v, outText) as T;
  const inward = <T>(v: T) => mapStrings(v, inText) as T;

  const machine = scene.machine ?? { id: "m1", name: "mac" };
  const given: Sample["given"] = defined({
    now: scene.now ?? NOW,
    machine,
    session: scene.session && outward(sampleSession(scene.session)),
    settings: outward(scene.settings ?? {}),
    folders: outward(scene.folders ?? []),
    files: Object.fromEntries(Object.entries(scene.files ?? {}).map(([f, v]) => [f, typeof v === "string" ? plain(outText(v)) : { json: outward(v) }])),
  });
  const restoreUuids = countUuids();
  mock.timers.enable({ apis: ["Date"], now: given.now });
  let daemon: Awaited<ReturnType<typeof loadDaemon>> | undefined;
  try {
    for (const [f, v] of Object.entries(scene.files ?? {})) {
      const file = path.join(dataDir, f);
      fs.mkdirSync(f.endsWith("/") ? file : path.dirname(file), { recursive: true });
      if (!f.endsWith("/")) fs.writeFileSync(file, typeof v === "string" ? inText(v) : `${JSON.stringify(inward(v), null, 2)}\n`);
    }
    daemon = await loadDaemon(folder, `scene-${++scenes}`);

    // Of the call that runs now, also for a context that an earlier one (start) was given and the daemon part kept.
    let commands: SampleCommand[] = [];
    let answers: SceneRun | undefined;
    let folders: string[] = [];
    let running = 0;
    let started = 0;
    // A command without an answer ends the recording at once, whatever the daemon part would make of its failure: the
    // command itself never ends.
    let ended = false;
    let stop: (why: Error) => void = () => {};
    const stopped = new Promise<never>((_, reject) => {
      stop = (why) => {
        ended = true;
        reject(why);
      };
    });
    stopped.catch(() => undefined);
    const run = async (ran: Ran): Promise<ExecResult> => {
      running++;
      started++;
      const into = commands;
      let kept: Omit<SampleCommand, "answer">;
      let answer: SampleAnswer;
      let gives: ExecResult | Error;
      try {
        kept = outward(defined({ command: ran.command, args: ran.args, via: ran.via, ...optionsOf(ran) }));
        const a = await answers?.(outward(ran));
        if (a === undefined) throw new Error(`the scene has no answer for: ${ran.command} ${ran.args.join(" ")}`);
        ({ answer } = answerOf(swapAnswer(a, outText), { ...ran, args: kept.args }));
        ({ gives } = answerOf(swapAnswer(a, inText), ran));
      } catch (e) {
        stop(e instanceof Error ? e : new Error(String(e)));
        return await new Promise<never>(() => {});
      }
      running--;
      into.push({ ...kept, answer });
      if (answer.tookMs) mock.timers.setTime(Date.now() + answer.tookMs);
      if (gives instanceof Error) throw gives;
      return gives;
    };

    // A file read by the daemon part may take long on a busy machine, and a command may follow it.
    const readsFiles = () => process.getActiveResourcesInfo().some((r) => r.startsWith("FSReq"));
    /** Until no command runs, none starts and no file is read: for what goes on after the answer. */
    const settle = async (ms: number) => {
      for (let seen = -1; !ended && (seen !== started || running > 0 || readsFiles()); ) {
        seen = started;
        for (let i = 0; i < 20; i++) await new Promise((r) => setImmediate(r));
        if (ms > 0) await new Promise((r) => setTimeout(r, ms));
      }
    };

    const calls: SampleCall[] = [];
    const gave: unknown[] = [];
    for (const c of scene.calls) {
      const start = "start" in c;
      const where = `${scene.name}, call ${calls.length + 1} (${start ? "start" : c.method})`;
      const kind = start ? undefined : daemon.kinds[c.method];
      if (!start && kind === undefined) throw new Error(`${where}: gasho-plugin.json lists no method ${c.method}`);
      commands = [];
      answers = c.run ?? scene.run;
      if (c.now !== undefined) mock.timers.setTime(c.now);
      const session = start ? undefined : c.session === undefined ? given.session : c.session === null ? undefined : outward(sampleSession(c.session));
      folders = inward(c.folders ?? scene.folders ?? []);
      const { ctx } = fakeContext({
        machine,
        session: session && inward(fakeSession(session)),
        settings: inward(c.settings ?? scene.settings ?? {}),
        dataDir,
      });
      ctx.folders = () => folders;
      ctx.exec = (command, args, options) => run({ command, args, via: "exec", options });
      ctx.github = {
        read: (args, options) => run({ command: "gh", args, via: "github.read", options }),
        write: (args, options) => run({ command: "gh", args, via: "github.write", options }),
      };
      const before = snapshot(dataDir, outText);
      const { start: starts, call: calling } = daemon;
      let params: unknown;
      let result: SampleResult | undefined;
      const answered = async () => {
        if (start) return await starts(ctx);
        params = JSON.parse(JSON.stringify((typeof c.params === "function" ? c.params(gave) : c.params) ?? null));
        try {
          result = { answer: outward((await calling(c.method, inward(params), ctx)) ?? null) };
        } catch (e) {
          if (!(e instanceof CallError)) throw e;
          result = e.user ? { error: outText(e.message) } : { failed: true };
          if (!e.user) onFailed?.(where, e.cause);
        }
      };
      try {
        await Promise.race([answered().then(() => settle(c.settleMs ?? 0)), stopped]);
      } catch (e) {
        throw new Error(`${where}: ${e instanceof Error ? e.message : String(e)}`, { cause: e });
      }
      const key = (r: SampleCommand) => JSON.stringify({ ...r, answer: undefined });
      calls.push(
        defined<SampleCall>({
          ...(start ? { start: true } : { method: c.method, kind, params: outward(params) }),
          now: c.now,
          session: start || c.session === undefined ? undefined : c.session === null ? null : session,
          settings: c.settings && outward(c.settings),
          folders: c.folders && outward(c.folders),
          messages: "messages" in c && c.messages ? outward(c.messages) : undefined,
          // sort keeps the order of the same command run twice: its second answer may be another.
          commands: commands.sort((a, b) => (key(a) < key(b) ? -1 : key(a) > key(b) ? 1 : 0)),
          result,
          files: changes(before, snapshot(dataDir, outText)),
        }),
      );
      gave.push(result && "answer" in result ? result.answer : undefined);
    }
    return defined({ plugin: path.basename(folder), scene: scene.name, about: scene.about, given, calls });
  } finally {
    await daemon?.stop();
    mock.timers.reset();
    restoreUuids();
    fs.rmSync(dataDir, { recursive: true, force: true });
  }
}

/** The scenes of a plugin: the default export of its test/scenes.ts. */
export async function scenesOf(folder: string): Promise<Scene[]> {
  return ((await import(path.join(ROOT, folder, "test", "scenes.ts"))) as { default: Scene[] }).default;
}

/** Records every scene of a plugin: the text of each sample, by its file name. */
export async function recordAll(folder: string, onFailed?: (call: string, cause: unknown) => void): Promise<Map<string, string>> {
  const made = new Map<string, string>();
  for (const scene of await scenesOf(folder)) {
    const file = `${scene.name}.json`;
    if (!/^[a-z0-9][a-z0-9-]*$/.test(scene.name)) throw new Error(`${folder}: the name of a scene is of a-z, 0-9 and -: ${scene.name}`);
    if (made.has(file)) throw new Error(`${folder}: two scenes are named ${scene.name}`);
    made.set(file, `${format(await record(folder, scene, onFailed))}\n`);
  }
  return made;
}

/** JSON that a person reads: a value on one line where it fits (a command's arguments up to 300 characters), else each of what it holds on its own. */
export function format(v: unknown, indent = ""): string {
  const flat = JSON.stringify(v);
  const room = Array.isArray(v) && v.every((x) => typeof x === "string") ? 300 : 120;
  if (typeof v !== "object" || v === null || indent.length + flat.length <= room) return flat;
  const inner = `${indent}  `;
  const list = Array.isArray(v);
  const lines = list ? v.map((x) => inner + format(x, inner)) : Object.entries(v).map(([k, x]) => `${inner}${JSON.stringify(k)}: ${format(x, inner)}`);
  return `${list ? "[" : "{"}\n${lines.join(",\n")}\n${indent}${list ? "]" : "}"}`;
}

const samplesDir = (folder: string) => path.join(ROOT, folder, "test", "samples");
const filesOf = (dir: string) => (fs.existsSync(dir) ? fs.readdirSync(dir).filter((f) => f.endsWith(".json")).sort() : []);

/** How the samples of a plugin differ from those recorded now, one line each. */
export function compareSamples(folder: string, made: Map<string, string>): string[] {
  const dir = samplesDir(folder);
  const there = filesOf(dir);
  return [
    ...[...made].flatMap(([f, text]) => (!there.includes(f) ? [`${f}: it is not there`] : fs.readFileSync(path.join(dir, f), "utf8") === text ? [] : [`${f}: it is not what is recorded now`])),
    ...there.filter((f) => !made.has(f)).map((f) => `${f}: no scene records it`),
  ];
}

if (import.meta.main) {
  const args = process.argv.slice(2);
  const check = args.includes("--check");
  const folders = args.filter((a) => a !== "--check");
  if (folders.length === 0) {
    console.error("usage: npm run samples -- [--check] <plugin folder>…");
    process.exitCode = 1;
  }
  for (const folder of folders) {
    // Not in the sample, and not always meant: said, so that a scene is not taken for more than it is.
    const made = await recordAll(folder, (call, cause) => console.log(`${folder}: ${call} failed: ${cause instanceof Error ? cause.message.split("\n")[0] : String(cause)}`));
    if (!check) {
      fs.mkdirSync(samplesDir(folder), { recursive: true });
      for (const [f, text] of made) fs.writeFileSync(path.join(samplesDir(folder), f), text);
    }
    const wrong = compareSamples(folder, made);
    for (const line of wrong) console.error(`${folder}/test/samples/${line}`);
    if (wrong.length > 0) process.exitCode = 1;
    else console.log(`${folder}: ${made.size} samples ${check ? "are as recorded now" : "recorded"}`);
  }
}
