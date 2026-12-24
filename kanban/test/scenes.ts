// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the samples of test/samples/ are recorded from (npm run samples -- kanban; test/samples.ts). The files that the
// kanban places in the board plugins' folder are "<plugins/AGENTS.md>" and so on there, in place of their text.
import fs from "node:fs";
import path from "node:path";
import { execError, type Ran } from "../../test/daemon.ts";
import type { Scene, SceneAnswer, SceneCall, SceneRun } from "../../test/samples.ts";

// The marks of the sample have dates in the working server's time zone.
process.env.TZ = "Asia/Tokyo";

const TEMPLATE = path.join(import.meta.dirname, "../plugins");
const placed = Object.fromEntries(
  ["AGENTS.md", "CLAUDE.md", "package.json", "place.ts", "tsconfig.json", "types.ts", "example/index.test.ts", "example/index.ts", "example/stacks.ts"].map((f) => [
    fs.readFileSync(path.join(TEMPLATE, f), "utf8"),
    `<plugins/${f}>`,
  ]),
);

const NOW = Date.UTC(2026, 11, 24, 3, 4, 5);
const MIN = 60_000;
const start = { start: true, settleMs: 200 } as const;
/** For a call after which a repository may be read: a fetch reads its store between two commands. */
const READS = { settleMs: 60 };
const code = (...lines: string[]) => `${lines.join("\n")}\n`;
const json = (v: unknown) => JSON.stringify(v);

// ---- a working server ----

const url = (n: number) => `https://github.com/o/r/pull/${n}`;
const tree = (at: string, head: string, branch?: string) => `worktree ${at}\nHEAD ${head}\n${branch === undefined ? "detached" : `branch refs/heads/${branch}`}\n`;
const TREES = [
  tree("/r/main", "a0", "main"),
  tree("/r/wt-1", "a1", "feat/1-deploys"),
  tree("/r/wt-2", "a2", "feat/2-ci"),
  tree("/r/wt-3", "a3", "feat/3-review"),
  tree("/r/wt-5", "a5", "feat/5-merged"),
  tree("/r/wt-6", "a6"),
  `${tree("/r/gone", "a7", "feat/7-gone")}prunable gitdir file points to non-existent location\n`,
].join("\n");
const OPEN = [
  { number: 12, title: "CI", url: url(12), headRefName: "feat/2-ci", isDraft: false, updatedAt: "2026-11-01T00:00:00Z", isCrossRepository: false },
  { number: 13, title: "Review", url: url(13), headRefName: "feat/3-review", isDraft: true, updatedAt: "2026-11-02T00:00:00Z", isCrossRepository: false },
  { number: 14, title: "from a fork", url: url(14), headRefName: "main", isCrossRepository: true },
  { number: 15, title: "elsewhere", url: "javascript:alert(1)", headRefName: "x" },
  null,
  { number: "16", title: "odd", url: url(16), headRefName: "x" },
];
const CLOSED = [
  { number: 20, title: "Merged", url: url(20), headRefName: "feat/5-merged", headRefOid: "a5", state: "MERGED", isCrossRepository: false },
  { number: 19, title: "older", url: url(19), headRefName: "feat/5-merged", headRefOid: "a4", state: "CLOSED", isCrossRepository: false },
  { number: 21, headRefName: "feat/9", state: "CLOSED", url: url(21) },
  { number: 22, title: "fork", headRefName: "feat/9", state: "MERGED", url: url(22), isCrossRepository: true },
];
const CHECKS = [
  { number: 12, mergeable: "MERGEABLE", statusCheckRollup: [{ __typename: "CheckRun", status: "IN_PROGRESS", conclusion: "" }, { __typename: "StatusContext", state: "SUCCESS" }] },
  { number: 13, mergeable: "CONFLICTING", statusCheckRollup: [{ __typename: "CheckRun", status: "COMPLETED", conclusion: "FAILURE" }] },
];

interface Server {
  trees?: string | (() => SceneAnswer);
  open?: unknown;
  closed?: unknown;
  points?: number;
  name?: SceneAnswer;
  /** Before anything else: what it answers, or undefined for the rest. */
  first?: (line: string, ran: Ran) => SceneAnswer | undefined;
}

/** The repository o/r at /r/main, with its worktrees, its git and gh. */
const server =
  ({ trees = TREES, open = OPEN, closed = CLOSED, points = 5000, name, first }: Server = {}): SceneRun =>
  (ran) => {
    const line = [ran.command, ...(ran.args[0] === "-C" ? ran.args.slice(2) : ran.args)].join(" ");
    const given = first?.(line, ran);
    if (given !== undefined) return given;
    if (line === "git rev-parse --git-common-dir") return ran.args[1]?.startsWith("/r/") ? "/r/main/.git\n" : execError({ code: 128, stderr: "fatal: not a git repository (or any of the parent directories): .git\n" });
    if (line === "git rev-parse --absolute-git-dir") return `/r/main/.git/worktrees/${path.basename(ran.args[1] ?? "")}\n`;
    if (line === "git worktree list --porcelain") return typeof trees === "string" ? trees : trees();
    if (line === "git remote get-url origin") return "git@github.com:o/r.git\n";
    if (line === "ps axww -o pid=,command=") return "";
    if (line === "gh api rate_limit") return json({ resources: { graphql: { limit: 5000, remaining: points, reset: (NOW + 30 * MIN) / 1000 } } });
    if (line.startsWith("gh api graphql") && line.includes("nameWithOwner")) return name ?? json({ data: { repository: { nameWithOwner: "o/r" } } });
    if (line.startsWith("gh pr list") && line.includes("statusCheckRollup")) return json(CHECKS);
    if (line.startsWith("gh pr list")) return json(line.includes("--state open") ? open : closed);
    throw new Error(`no answer for ${line}`);
  };

const watch = (plugin?: string, over: Partial<SceneCall> = {}): SceneCall => ({ method: "watch", params: { paths: ["/r/main"], ...(plugin === undefined ? {} : { plugins: { "/r/main": plugin } }) }, ...READS, ...over });
const board = (over: Partial<SceneCall> = {}): SceneCall => ({ method: "board", ...READS, ...over });
const card = (id: string, over: Record<string, unknown> = {}) => ({ id, repo: "o/r", label: id, title: id, sessions: [], ...over });
/** Asks where `cards` go, with the plugins of the last answer that says their version. */
const place = (plugin: string, cards: unknown[], over: Partial<SceneCall> = {}): SceneCall => ({
  method: "place",
  params: (answers) => {
    const last = answers.findLast((a) => typeof (a as { version?: unknown; pluginsVersion?: unknown } | undefined)?.pluginsVersion === "string") as { pluginsVersion: string };
    return { version: last.pluginsVersion, repos: [{ path: "/r/main", plugin, cards }] };
  },
  ...over,
});
const scene = (s: Omit<Scene, "now" | "replace" | "folders"> & Partial<Scene>): Scene => ({ now: NOW, replace: placed, folders: ["/r/main"], run: server(), ...s });

// ---- the board plugins of the scenes ----

const STATE = 'export const state = () => ({ column: "mine" });';

/** Plugins that cannot be used, and a few that can, by what is in them. */
const PROBLEMS: Record<string, string> = {
  "plugins/syntax/index.ts": code(STATE, "const x: = 1;"),
  "plugins/syntax-end/index.ts": 'export const state = () => ({ column: "mine" ',
  "plugins/syntax-string/index.ts": code("", 'const a = "日本', STATE),
  "plugins/syntax-lib/index.ts": code('import { a } from "./lib.ts";', "export const state = () => ({ column: a });"),
  "plugins/syntax-lib/lib.ts": code("// 日本語", "", "export const a = ;"),
  "plugins/syntax-twice/index.ts": code("const a = 1;", "const a = 2;", STATE),
  "plugins/syntax-await/index.ts": code("export const state = () => { await 1; };"),
  "plugins/enum/index.ts": code('export enum Column { Mine = "mine" }', "export const state = () => ({ column: Column.Mine });"),
  "plugins/namespace/index.ts": code("", "namespace A { export const a = 1; }", STATE),
  "plugins/parameter/index.ts": code("class A {", "  constructor(private a: number) {}", "}", STATE),
  "plugins/import-equals/index.ts": code('import fs = require("fs");', STATE),
  "plugins/assertion/index.ts": code("const a = <string>\"x\";", STATE),
  "plugins/nostate/index.ts": code("export const headings = () => [];"),
  "plugins/odd-state/index.ts": code('export const state = "mine";'),
  "plugins/odd-fetch/index.ts": code("export const fetch = 1;", STATE),
  "plugins/odd-headings/index.ts": code("export const headings = null;", STATE),
  "plugins/node/index.ts": code('import fs from "node:fs";', 'export const state = () => ({ column: fs ? "mine" : "done" });'),
  "plugins/npm/index.ts": code("", "/* a", '*/ import _ from "lodash";', STATE),
  "plugins/absolute/index.ts": code('import a from "/etc/a.ts";', STATE),
  "plugins/reexport/index.ts": code(STATE, 'export * from "zod";'),
  "plugins/missing/index.ts": code('import { a } from "./a.ts";', "export const state = () => ({ column: a });"),
  "plugins/outside/index.ts": code('import { a } from "../../a.ts";', "export const state = () => ({ column: a });"),
  "plugins/extension/index.ts": code('import { a } from "./a";', "export const state = () => ({ column: a });"),
  "plugins/extension-js/index.ts": code('import { a } from "./a.js";', "export const state = () => ({ column: a });"),
  "plugins/dynamic/index.ts": code("const あ = 1;", 'const a = await import("./a.ts");', STATE),
  "plugins/loop/index.ts": code('import { a } from "./a.ts";', "export const state = () => ({ column: a });"),
  "plugins/loop/a.ts": code('import { b } from "./b.ts";', "export const a = b;"),
  "plugins/loop/b.ts": code('import { a } from "./a.ts";', 'export const b = "mine";', "export const c = a;"),
  "plugins/loop-self/index.ts": code('import * as me from "./index.ts";', "export const state = () => ({ column: me });"),
  "plugins/no-export/index.ts": code("", 'import { a, b } from "./lib.ts";', "export const state = () => ({ column: a, b });"),
  "plugins/no-export/lib.ts": code('export const a = "mine";'),
  "plugins/no-default/index.ts": code('import a from "./lib.ts";', "export const state = () => ({ column: a });"),
  "plugins/no-default/lib.ts": code('export const a = "mine";'),
  "plugins/throws/index.ts": code('import { a } from "./lib.ts";', "export const state = () => ({ column: a });"),
  "plugins/throws/lib.ts": code('export const a = "mine";', 'throw new Error("boom");'),
  "plugins/throws-deep/index.ts": code(STATE, "function f() {", "  g();", "}", "const g = () => {", '  throw new TypeError("deep");', "};", "f();"),
  "plugins/throws-text/index.ts": code(STATE, 'throw "a text";'),
  "plugins/throws-undefined/index.ts": code(STATE, "throw undefined;"),
  // These can be used.
  "plugins/typed/index.ts": code(
    'import type { State } from "../types.ts";',
    'import { type Info, columnOf, 名前 } from "./lib.ts";',
    'import { shared } from "../shared.ts";',
    'export type { Info } from "./lib.ts";',
    "interface A<T extends object = {}> { a?: T }",
    "declare const nothing: string;",
    "abstract class B implements A { declare x: number; readonly y: number = 1; #z?: string; abstract w(): void; get z(): string | undefined { return this.#z as string | undefined; } }",
    "class C extends B { override w(): void {} }",
    "function f(this: void, a: number, b?: string): asserts a is 1;",
    "function f(a: any): void {}",
    "const g = async <T,>(t: T): Promise<T> => t!;",
    "export const state: State<Info> = (card, info) => ({ column: columnOf(info satisfies Info | undefined), reason: `${名前}${shared}${card.label}${new C().y}` as string });",
  ),
  "plugins/typed/lib.ts": code('export interface Info { open: number }', 'export const columnOf = (info: Info | undefined): "github" | "mine" => (info && info.open > 0 ? "github" : "mine");', 'export const 名前 = "名前";'),
  "plugins/shared.ts": code('export const shared: string = "・";'),
  "plugins/later/index.ts": code("const a = await Promise.resolve(1);", 'export { state } from "./lib.ts";', "export * as lib from './lib.ts';", "export const at = import.meta.url === undefined ? a : a;"),
  "plugins/later/lib.ts": code("export function state() { return { column: 'done' }; }"),
  "plugins/Upper/index.ts": STATE,
  "plugins/a_b/index.ts": STATE,
  "plugins/a-c/index.ts": STATE,
  "plugins/ab/index.ts": STATE,
  "plugins/10/index.ts": STATE,
  "plugins/9/index.ts": STATE,
  "plugins/日本/index.ts": STATE,
  // Not plugins.
  "plugins/.hidden/index.ts": STATE,
  "plugins/node_modules/x/index.ts": STATE,
  "plugins/notes/readme.md": "not a plugin",
  "plugins/top.ts": STATE,
};

/** What `state` and `headings` may give: each card by its label. */
const ODD = {
  "plugins/odd/index.ts": code(
    "const given = {",
    '  ok: { column: "review", reason: "  理由 \\n", marks: [{ text: " a ", detail: " b ", active: true, more: 1 }, { text: "c", active: 1, detail: " " }], actions: [{ label: " l ", text: " t ", more: 1 }], more: 1 },',
    '  none: undefined, nil: null, number: 1, column: { column: "later" }, object: { column: { a: 1 } }, list: { column: ["mine", "done"] }, nocolumn: {},',
    '  reason: { column: "mine", reason: 5, marks: [], actions: [] },',
    '  marks: { column: "mine", marks: "a" }, mark: { column: "mine", marks: [{ text: " " }] }, nullmark: { column: "mine", marks: [null] },',
    '  actions: { column: "mine", actions: {} }, action: { column: "mine", actions: [{ label: "a", text: " " }] }, nullaction: { column: "mine", actions: [null] }, nullactions: { column: "mine", actions: null },',
    "};",
    "export const state = (card, info) => {",
    '  if (card.label === "throws") throw new Error("boom");',
    '  if (card.label === "text") throw "a text";',
    '  if (card.label === "object") throw { a: 1 };',
    '  if (card.label === "promise") return Promise.resolve({ column: "mine" });',
    '  if (card.label === "info") return { column: "mine", reason: `${typeof info} ${JSON.stringify(card)}` };',
    '  if (card.label === "surrogate") return { column: "mine", reason: "a\\ud800b😀" };',
    '  return card.label === "thrown-object" ? given.object : given[card.label];',
    "};",
    "let n = 0;",
    "export const headings = (repo, info) => {",
    "  n++;",
    '  if (n === 1) return [{ label: " a ", text: " b ", at: 5, active: true, detail: " d ", more: 1 }, { label: "c", text: 1, at: Infinity, active: 1 }, { label: Object.keys(repo).join(), text: `${typeof info}` }];',
    '  if (n === 2) return [{ label: "a" }, { label: " " }];',
    '  if (n === 3) return "a";',
    '  if (n === 4) throw new RangeError("bang");',
    "  return [];",
    "};",
  ),
  "plugins/changes/index.ts": code(
    'export const fetch = async (repo) => { repo.worktrees.length = 0; return { list: ["b", "a"], nothing: undefined, 2: "two", 1: "one" }; };',
    'export const state = (card, info) => ({ column: "mine", reason: `${info?.list.push("x")} ${Object.keys(info ?? {})}` });',
    "export const headings = (repo, info) => [{ label: String(repo.worktrees.splice(0).length), text: String(info?.list.length) }];",
  ),
};

const FETCHES = {
  "plugins/count/index.ts": code(
    'export const fetch = async (repo, { exec, store }) => {',
    '  const { stdout } = await exec("ps", ["axww", "-o", "pid=,command="]);',
    "  const n = (store.get()?.n ?? 0) + 1;",
    '  await store.set({ n, z: "z", a: ["日本", 1.5, null, undefined], nothing: undefined });',
    "  store.get().n = 99;",
    "  return { n: store.get().n, stdout, repo };",
    "};",
    'export const state = (_, info) => ({ column: "mine", reason: String(info?.n) });',
  ),
  "plugins/other/index.ts": code("export const fetch = async (_, { store }) => store.get() ?? null;", STATE),
  "plugins/plain/index.ts": STATE,
  "plugins/nothing/index.ts": code("export const fetch = () => undefined;", STATE),
  "plugins/boom/index.ts": code('export const fetch = async () => { throw new TypeError("boom"); };', STATE),
  "plugins/sync/index.ts": code('export const fetch = () => { throw "a text"; };', STATE),
  "plugins/large/index.ts": code('export const fetch = async () => "あ".repeat(90_000);', STATE),
  "plugins/large-store/index.ts": code('export const fetch = async (_, { store }) => { await store.set("x".repeat(256 * 1024)); };', STATE),
  "plugins/gh/index.ts": code(
    "export const fetch = async (repo, { github }) => {",
    '  const [a, b] = await Promise.all([github.read(["pr", "checks", "12", "--repo", repo.repo], { timeoutMs: 5000, maxAgeSeconds: 7 }), github.read(["api", "graphql", "-f", "query=query { viewer { login } }"], { repo: repo.repo, maxBuffer: 1000 })]);',
    "  return [a, b];",
    "};",
    STATE,
  ),
  "plugins/ps/index.ts": code('export const fetch = async (_, { exec }) => exec("ps", ["-A"], { timeoutMs: 1000, maxBuffer: 2000, env: { LC_ALL: "C" }, cwd: "/r/main" });', STATE),
  "plugins/caught/index.ts": code(
    "export const fetch = async (repo, { exec, github }) => {",
    "  const of = (e) => ({ error: e instanceof Error, code: e.code, killed: e.killed, stdout: e.stdout, stderr: e.stderr, message: e.message });",
    '  const all = [await exec("lsof", ["-p", "7"]).catch(of), await github.read(["pr", "checks", "13", "--repo", repo.repo]).catch(of)];',
    "  return all;",
    "};",
    STATE,
  ),
};

const DATES = {
  "plugins/dates/index.ts": code(
    "const d = (ms) => new Date(ms);",
    'const short = { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" };',
    "const formats = {",
    '  sample: (t) => d(t).toLocaleString("ja-JP", short),',
    '  ja: (t) => [d(t).toLocaleString("ja-JP"), d(t).toLocaleDateString("ja-JP"), d(t).toLocaleTimeString("ja-JP")].join("|"),',
    '  long: (t) => d(t).toLocaleDateString("ja-JP", { year: "numeric", month: "long", day: "numeric", weekday: "short" }),',
    '  parts: (t) => [d(t).getFullYear(), d(t).getMonth(), d(t).getDate(), d(t).getDay(), d(t).getHours(), d(t).getMinutes(), d(t).getTimezoneOffset()].join(),',
    "  iso: (t) => d(t).toISOString(),",
    "  text: (t) => d(t).toDateString(),",
    "  local: (t) => String(new Date(d(t).getFullYear(), d(t).getMonth(), 1).getTime()),",
    "  now: () => String(Date.now()),",
    "};",
    'export const state = (card) => ({ column: "mine", reason: formats[card.label](Number(card.title)) });',
  ),
};

/** What the kanban kept before: right, and with what is odd in it. */
const KEPT = {
  "watched.json": { paths: ["/r/main", 5, "/r/main", "/r/none"], plugins: { "/r/main": "count", "/r/none": "", "/elsewhere": "x", "/r/x": 5 }, more: 1 },
  "blocked.json": {
    blocked: [
      { primary: "/r/main", path: "/r/wt-1", note: "レビューの返事", at: 5 },
      { primary: "/r/main", pr: 14, note: "n".repeat(250), at: 6.5 },
      { primary: "/r/main", path: "/r/wt-5", note: "its pull request is merged", at: 7 },
      { primary: "/r/none", path: "/r/x", note: "not read", at: 8 },
      { primary: "/r/main", path: "/r/wt-2", pr: 12, note: "", at: 9 },
      { primary: "/r/main", path: "/r/wt-2", note: 5, at: 9 },
      { primary: "", path: "/r/wt-2", note: "", at: 9 },
      { primary: "/r/main", pr: 1.5, note: "", at: 9 },
      null,
    ],
  },
  "chats.json": { count: "s1", "a/b": "s2", other: 5, "": "s3", long: "x".repeat(201) },
  "stores/count/f5a2d9d37e6b1c08.json": { path: "/elsewhere", value: { n: 5 } },
};

/** `calls` with each failing as `error` says: a reading that starts a minute after the one before. */
const failing = (errors: (() => SceneAnswer)[], what: (line: string) => boolean): SceneCall[] =>
  errors.flatMap((error, i) => [board({ now: NOW + (i + 1) * MIN, run: server({ first: (line) => (what(line) ? error() : undefined) }) }), board()]);

export default [
  scene({
    name: "start",
    about: "The first start: what is placed in the board plugins' folder, the sample's names and versions, an empty board, and nothing kept.",
    calls: [start, { method: "plugins" }, { method: "plugins", params: { seen: "x" } }, board(), { method: "refresh" }, { method: "chats" }, { method: "options" }],
  }),
  scene({
    name: "start-again",
    about: "An older kanban's files are written again or taken out, and what each person wrote stays.",
    files: {
      "plugins/AGENTS.md": "old guide",
      "plugins/types.ts": "<plugins/types.ts>",
      "plugins/check.ts": "old check",
      "plugins/example/index.ts": STATE,
      "plugins/mine/index.ts": STATE,
      "plugins/mine/check.ts": "mine",
    },
    calls: [start, { method: "plugins" }],
  }),
  scene({
    name: "refused",
    about: "Params that are not right, for each method that takes any.",
    calls: [
      start,
      ...[null, {}, { paths: "/r/main" }, { paths: [1] }, { paths: ["/etc"] }, { paths: ["/etc", "/r/main", "/x"] }, { paths: Array.from({ length: 31 }, (_, i) => `/r/${i}`) }].map((params): SceneCall => ({ method: "watch", params })),
      ...[1, null, { "/r/main": 1 }, { "/r/main": "" }, { "/r/main": "a/b" }, { "/r/main": "x".repeat(101) }, []].map((plugins): SceneCall => ({ method: "watch", params: { paths: [], plugins } })),
      ...[null, {}, { version: 1, repos: [] }, { version: "", repos: {} }, { version: "", repos: [null] }, { version: "", repos: [{ path: "/r/main", plugin: "x", cards: [null] }] }, { version: "", repos: [{ path: "/r/main", plugin: "x", cards: [{ id: "x" }] }] }, { version: "", repos: [] }].map(
        (params): SceneCall => ({ method: "place", params }),
      ),
      ...[null, {}, { name: 5 }, { name: "x", sample: 1 }, { name: "" }, { name: "../x" }, { name: "-x" }, { name: "x".repeat(65) }, { name: "日本" }, { name: "node_modules" }, { name: "example" }].map((params): SceneCall => ({ method: "createPlugin", params })),
      ...[null, {}, { plugin: "a/b", sessionId: "s" }, { plugin: "a", sessionId: 5 }, { plugin: "a", sessionId: "" }, { plugin: "a", sessionId: null }, { plugin: "a", sessionId: "x".repeat(201) }].map((params): SceneCall => ({ method: "rememberChat", params })),
      ...[null, {}, { primary: "/r/main" }, { primary: "/r/main", path: "/r/wt-1", pr: 1 }, { primary: "/r/main", pr: 0 }, { primary: "/r/main", pr: 1.5 }, { primary: "/r/main", path: "/r/wt-1", note: 5 }, { primary: "/r/main", path: "/r/wt-1", note: "あ".repeat(201) }, { primary: "/r/main", path: "/r/wt-1", note: null }].flatMap(
        (params): SceneCall[] => [{ method: "block", params }, { method: "unblock", params }],
      ),
    ],
  }),
  scene({
    name: "options",
    about: "The repositories that can be watched, one for each however many of its worktrees are there, by its primary checkout: those on GitHub first.",
    folders: ["/w/plain", "/w/b/sub", "/w/b", "/w/B2", "/w/a_1", "/w/a-1", "/w/local", "/w/gitlab", "/w/bare-wt", "/w/super/lib", "/w/unset", "/w/broken", "/w/slow", "/w/日本", "/w/10", "/w/9"],
    run: ({ args }) => {
      const at = args[1] ?? "";
      const line = args.slice(2).join(" ");
      if (line === "rev-parse --git-common-dir") {
        if (at === "/w/plain") return execError({ code: 128, stderr: "fatal: not a git repository\n" });
        if (at === "/w/slow") return execError({ killed: true });
        if (at === "/w/b/sub") return "../.git\n";
        if (at === "/w/bare-wt") return "/w/bare.git\n";
        if (at === "/w/super/lib") return "/w/super/.git/modules/lib\n";
        if (at === "/w/unset") return "/w/unset.git\n";
        return ".git\n";
      }
      if (line === "worktree list --porcelain") {
        if (at === "/w/broken") return execError({ code: 128, stderr: "fatal: broken\n" });
        if (at === "/w/bare-wt") return `worktree /w/bare.git\nbare\n\n${tree("/w/bare-wt", "a", "x")}`;
        if (at === "/w/super/lib") return tree("/w/super/.git/modules/lib", "a", "x");
        if (at === "/w/unset") return tree("/w/unset.git", "a", "x");
        return tree(at === "/w/b/sub" ? "/w/b" : at, "a", "main");
      }
      if (line.endsWith("config --get core.worktree")) return at === "/w/unset" ? execError({ code: 1 }) : "../../../lib\n";
      if (at === "/w/local" || at === "/w/unset.git") return execError({ code: 2, stderr: "error: No such remote 'origin'\n" });
      if (at === "/w/gitlab") return "https://gitlab.com/a/b.git\n";
      if (at === "/w/b") return "https://user:token@github.com/o/b\n";
      return `git@github.com:${at === "/w/B2" ? "O" : "o"}/${path.basename(at)}.git\n`;
    },
    calls: [start, { method: "options" }, { method: "options", now: NOW + 29_999 }, { method: "options", now: NOW + 30_000 }],
  }),
  scene({
    name: "watch",
    about: "Watching a repository: read at once, then at most once a minute while someone asks; its plugin is kept with it, and taking it off.",
    calls: [
      start,
      watch(),
      board(),
      board({ now: NOW + 49_999 }),
      board({ now: NOW + 50_000 }),
      board(),
      { method: "refresh", now: NOW + 59_999, ...READS },
      { method: "refresh", now: NOW + 60_000, ...READS },
      board(),
      watch("mine"),
      watch(),
      { method: "watch", params: { paths: ["/r/main"], plugins: { "/r/main": "example", "/elsewhere": "mine" } }, ...READS },
      { method: "watch", params: { paths: ["/r/main", "/r/main"], plugins: {} }, ...READS },
      { method: "watch", params: { paths: [] } },
      board({ now: NOW + 10 * MIN }),
    ],
  }),
  scene({
    name: "gh-errors",
    about: "Why a repository could not be read, with what was read of it before.",
    calls: [
      start,
      watch(),
      ...failing(
        [
          () => execError({ code: "ENOENT" }),
          () => execError({ killed: true }),
          () => execError({ tooLarge: true }),
          () => execError({ code: 4, stderr: "To get started with GitHub CLI, please run:  gh auth login\n" }),
          () => execError({ stderr: "error: authentication required\n" }),
          () => execError({ stderr: "GraphQL: Could not resolve to a Repository with the name 'o/r'. (repository)\n" }),
          () => execError({ stderr: "\n  error connecting to api.github.com  \nmore\n" }),
          () => execError({ stderr: `HTTP 502: ${"あ😀".repeat(100)}\n` }),
          () => execError(),
          () => "not JSON",
          () => "{}",
        ],
        (line) => line.startsWith("gh pr list") && line.includes("--state open"),
      ),
    ],
  }),
  scene({
    name: "git-errors",
    about: "Git that fails, a list without a worktree, a repository that is gone, and one that is not on GitHub.",
    calls: [
      start,
      watch(),
      ...failing([() => execError({ code: 128, stderr: "fatal: cannot change to '/r/main': No such file or directory\n" }), () => "", () => execError({ killed: true }), () => execError({ code: "ENOENT" })], (line) => line === "git worktree list --porcelain"),
      board({ now: NOW + 40 * MIN, run: server({ first: (line) => (line === "git remote get-url origin" ? "https://example.com/x.git\n" : undefined) }) }),
      board(),
    ],
  }),
  scene({
    name: "renamed",
    about: "A repository by the name GitHub has now, read again once an hour; one it does not find keeps its own; and one it cannot tell is asked about again.",
    calls: [
      start,
      watch(undefined, { run: server({ name: execError({ stderr: "HTTP 502\n" }) }) }),
      board({ now: NOW + MIN, run: server({ name: json({ data: { repository: { nameWithOwner: "new/r" } } }) }) }),
      board({ now: NOW + 2 * MIN }),
      board({ now: NOW + 62 * MIN, run: server({ name: execError({ stderr: "gh: Could not resolve\n", stdout: json({ data: { repository: null }, errors: [{ type: "NOT_FOUND" }] }) }) }) }),
      board({ now: NOW + 63 * MIN }),
      board({ now: NOW + 130 * MIN, run: server({ name: "odd" }) }),
      board(),
    ],
  }),
  scene({
    name: "reviews",
    about: "The review worktrees beside the primary checkout get the pull request each is for, also when GitHub has not got one of them.",
    run: server({
      trees: ["main", "review-R-8", "review-9", "review-o-r-10", "review-other-11", "other/review-12", "review-13", "review-0"].map((n) => tree(`/r/${n}`, "a", `b/${n}`)).join("\n"),
      first: (line) =>
        line.includes("pullRequest(number:")
          ? execError({
              stdout: json({
                data: {
                  repository: {
                    pr8: { number: 8, title: "Someone's", url: url(8), state: "MERGED", isDraft: false },
                    pr9: null,
                    pr10: { number: 10, title: "Draft", url: url(10), state: "OPEN", isDraft: true, updatedAt: "2026-11-02T00:00:00Z" },
                    pr13: { number: 13, title: "odd", url: "javascript:x", state: "OPEN" },
                  },
                },
              }),
              stderr: "gh: Could not resolve to a PullRequest with the number of 9.\n",
            })
          : undefined,
    }),
    calls: [start, watch(), board(), board({ now: NOW + MIN, run: server({ trees: tree("/r/main", "a", "main") + "\n" + tree("/r/review-9", "b"), first: (line) => (line.includes("pullRequest(number:") ? execError({ stderr: "HTTP 404: Not Found\n" }) : undefined) }) }), board()],
  }),
  scene({
    name: "blocked",
    about: "Cards put in Blocked and taken out, and dropped once their pull request is done or their worktree is gone.",
    calls: [
      start,
      { method: "block", params: { primary: "/r/main", path: "/r/wt-1" } },
      watch(),
      { method: "block", params: { primary: "/elsewhere", path: "/r/wt-1" } },
      { method: "block", params: { primary: "/r/main", path: "/r/nowhere" } },
      { method: "block", params: { primary: "/r/main", pr: 99 } },
      { method: "block", params: { primary: "/r/main", path: "/r/wt-5" } },
      { method: "block", params: { primary: "/r/main", path: "/r/wt-1", note: "  レビューの返事 \n" } },
      { method: "block", params: { primary: "/r/main", pr: 14 }, now: NOW + 1000 },
      { method: "block", params: { primary: "/r/main", path: "/r/wt-2", note: "x" } },
      { method: "block", params: { primary: "/r/main", path: "/r/wt-1", note: "y" }, now: NOW + 2000 },
      { method: "unblock", params: { primary: "/r/main", pr: 13 } },
      { method: "unblock", params: { primary: "/r/main", path: "/r/wt-2" } },
      { method: "block", params: { primary: "/r/main", path: "/r/main" } },
      board({ now: NOW + MIN, run: server({ trees: tree("/r/main", "a0", "main"), open: [] }) }),
      board(),
      { method: "watch", params: { paths: [] } },
    ],
  }),
  scene({
    name: "kept",
    about: "What was kept before: the repositories, the Blocked cards, the conversations and what a fetch kept, with what is odd in them left out.",
    files: { ...KEPT, ...FETCHES },
    calls: [start, { method: "chats" }, board(), board(), { method: "block", params: { primary: "/r/main", path: "/r/wt-2", note: "z" } }, { method: "rememberChat", params: { plugin: "plain", sessionId: "s9" } }, { method: "watch", params: { paths: ["/r/none", "/r/main"] }, ...READS }, board()],
  }),
  scene({
    name: "broken-files",
    about: "Files that are not JSON are taken for none, and written over by the next change.",
    files: { "watched.json": '{"paths": ["/r/main"', "blocked.json": "", "chats.json": "{ broken", ...FETCHES },
    calls: [start, { method: "chats" }, board(), watch("other"), board(), { method: "block", params: { primary: "/r/main", path: "/r/wt-1" } }, { method: "rememberChat", params: { plugin: "other", sessionId: "s1" } }],
  }),
  scene({
    name: "chats",
    about: "The conversation last used for each board plugin: kept, and forgotten on asking.",
    calls: [
      start,
      { method: "rememberChat", params: { plugin: "flow", sessionId: "s1" } },
      { method: "rememberChat", params: { plugin: "ci", sessionId: "s2" } },
      { method: "rememberChat", params: { plugin: "flow", sessionId: "s3" } },
      { method: "rememberChat", params: { plugin: "flow" } },
      { method: "rememberChat", params: { plugin: "gone" } },
      { method: "chats" },
    ],
  }),
  scene({
    name: "fetch",
    about: "A board plugin's fetch: in every other reading, with what it kept, on 「今すぐ見直す」, and not while few of GitHub's points are left.",
    files: FETCHES,
    calls: [
      start,
      watch("count"),
      board(),
      board({ now: NOW + MIN }),
      board({ now: NOW + 2 * MIN }),
      { method: "refresh", now: NOW + 3 * MIN, ...READS },
      board({ now: NOW + 5 * MIN, run: server({ points: 999 }) }),
      board(),
      board({ now: NOW + 8 * MIN }),
      board({ now: NOW + 30 * MIN }),
      board(),
      board({ now: NOW + 33 * MIN, run: server({ first: (line) => (line === "gh api rate_limit" ? execError({ stderr: "HTTP 502\n" }) : undefined) }) }),
      watch("other", { now: NOW + 34 * MIN }),
      board(),
      watch("plain"),
      watch("count"),
      board(),
      place("count", [card("x")]),
      place("plain", [card("x")]),
    ],
  }),
  scene({
    name: "fetch-errors",
    about: "Why a fetch failed: the plugin itself, gh or a command; what it gave before stays.",
    files: FETCHES,
    calls: [
      start,
      ...["boom", "sync", "nothing", "large", "large-store"].flatMap((name) => [watch(name), board()]),
      ...([
        ["gh", "gh pr checks", () => execError({ stderr: "HTTP 404: Not Found\n" })],
        ["gh", "gh pr checks", () => execError({ killed: true })],
        ["ps", "ps -A", () => execError({ code: "ENOENT" })],
        ["ps", "ps -A", () => execError({ code: 2, stderr: "\n ps: no \nmore" })],
        ["ps", "ps -A", () => execError()],
        ["ps", "ps -A", () => execError({ killed: true })],
      ] as [string, string, () => SceneAnswer][]).flatMap(([name, command, error], i) => [
        watch(name, { run: server({ first: (line) => (line.startsWith(command) ? error() : line.startsWith("gh api graphql -f query=query { viewer") ? "{}" : undefined) }), now: NOW + (i + 1) * 3 * MIN }),
        board(),
        watch("plain"),
      ]),
      watch("gh", { run: server({ first: (line) => (line.startsWith("gh pr checks") ? { stdout: "ok", stderr: "warned" } : line.startsWith("gh api graphql -f query=query { viewer") ? "{}" : undefined) }) }),
      board(),
      board({ now: NOW + 40 * MIN, run: server({ first: (line) => (line.startsWith("gh pr checks") ? execError({ stderr: "gone\n" }) : line.startsWith("gh api graphql -f query=query { viewer") ? "{}" : undefined) }) }),
      board(),
      watch("caught", { run: server({ first: (line) => (line === "lsof -p 7" ? execError({ code: 1, stdout: "p7\n", stderr: "lsof: status error\n" }) : line.startsWith("gh pr checks") ? execError({ code: 8, stdout: "x", stderr: "y" }) : undefined) }) }),
      board(),
    ],
  }),
  scene({
    name: "problems",
    about: "Why each board plugin cannot be used, with its file and line, on its cards too; and the versions of those that can.",
    files: PROBLEMS,
    calls: [
      start,
      { method: "plugins" },
      watch(),
      board(),
      ...["syntax", "enum", "loop", "throws", "gone", "typed", "later"].map((name) => place(name, [card("x")])),
    ],
  }),
  scene({
    name: "odd-places",
    about: "What state and headings give that cannot be used, and what is left out of what can.",
    files: ODD,
    calls: [
      start,
      watch("odd"),
      board(),
      place(
        "odd",
        ["ok", "none", "nil", "number", "column", "list", "nocolumn", "reason", "marks", "mark", "nullmark", "actions", "action", "nullaction", "nullactions", "throws", "text", "object", "thrown-object", "promise", "info", "surrogate"].map((l) =>
          card(l, { sessions: [{ sessionId: "s", status: "busy", managed: true }], issue: 5, pr: { number: 1, url: url(1), state: "open", draft: true } }),
        ),
      ),
      place("odd", []),
      place("odd", []),
      place("odd", []),
      place("odd", [card("ok")]),
      { method: "place", params: { version: "gone", repos: [{ path: "/r/main", plugin: "odd", cards: [card("ok")] }, { path: "/elsewhere", plugin: "odd", cards: [] }, { path: "/r/main", plugin: "none", cards: [card("a"), card("b")] }] } },
      watch("changes"),
      board(),
      place("changes", [card("a"), card("b")]),
      place("changes", [card("a"), card("b")]),
      board(),
    ],
  }),
  scene({
    name: "example",
    about: "The sample: CI and conflicts, a deploy found with ps and lsof, where each card goes, its marks and the headings; then with the deploys over.",
    run: server({
      first: (line) => {
        if (line === "ps axww -o pid=,command=")
          return [
            "  101 bash ./deploy.sh --stage dev1 -b",
            "  102 /bin/zsh -c cd /r/wt-2 && ./deploy.sh --stage dev1",
            "  103 /bin/bash /r/main/infra/deploy.sh --stage=dev2",
            "  104 vim deploy.sh --stage dev1",
            "  105 bash ./deploy.sh -b -- --stage dev3",
            "  106 bash /elsewhere/deploy.sh --stage dev4",
            "  107 bash ./deploy.sh --stage dev5",
          ].join("\n");
        if (line.startsWith("lsof")) return execError({ stdout: "p101\nfcwd\nn/r/wt-1/infra\n" });
        return undefined;
      },
    }),
    calls: (() => {
      const open = (n: number, draft = false) => ({ pr: { number: n, url: url(n), state: "open", ...(draft ? { draft: true } : {}) } });
      const cards = [
        card("wt-1", { path: "/r/wt-1", issue: 1 }),
        card("wt-2", { path: "/r/wt-2", ...open(12) }),
        card("wt-3", { path: "/r/wt-3", ...open(13, true) }),
        card("wt-5", { path: "/r/wt-5", pr: { number: 20, url: url(20), state: "merged" } }),
        card("wt-c", { path: "/r/wt-c", pr: { number: 21, url: url(21), state: "closed" } }),
        card("wt-6", { path: "/r/wt-6", sessions: [{ sessionId: "s", status: "busy" }] }),
        card("wt-7", { path: "/r/wt-7", sessions: [{ sessionId: "s", status: "waiting" }] }),
        card("wt-8", { path: "/r/wt-8", review: true, ...open(8) }),
        card("wt-9", { path: "/r/wt-9", issue: 9 }),
        card("PR #30", open(30)),
        card("PR #31", open(31, true)),
        card("main", { path: "/r/main", primary: true }),
      ];
      return [start, watch("example"), board(), place("example", cards), board({ now: NOW + 3 * MIN, run: server({ first: (line) => (line.startsWith("ps") ? "" : undefined) }) }), board(), place("example", cards), place("example", [])];
    })(),
  }),
  scene({
    name: "dates",
    about: "The time of day as the working server has it (Asia/Tokyo).",
    files: DATES,
    calls: [
      start,
      watch("dates"),
      board(),
      place(
        "dates",
        [Date.UTC(2026, 11, 24, 3, 4, 5), Date.UTC(2026, 0, 1, 15, 0, 0), Date.UTC(2026, 0, 1, 14, 59, 59, 999), Date.UTC(2024, 1, 28, 15, 5), 0].flatMap((t) => ["sample", "ja", "long", "parts", "iso", "text", "local", "now"].map((label, i) => card(`${label}`, { id: `${t}-${i}`, title: String(t) }))),
      ),
    ],
  }),
  scene({
    name: "create",
    about: "A new board plugin's folder: empty, or a copy of the sample as the folder has it, and never one there is.",
    files: { "plugins/example/index.ts": code("// changed", STATE), "plugins/example/lib/a.ts": "a", "plugins/example/node_modules/x/index.js": "installed", "plugins/notes/readme.md": "x", "plugins/mine/index.ts": STATE, "plugins/void/": null },
    calls: [
      start,
      { method: "createPlugin", params: { name: "ci-flow", sample: true } },
      { method: "createPlugin", params: { name: "blank" } },
      { method: "createPlugin", params: { name: "blank", sample: true } },
      { method: "createPlugin", params: { name: "blank", sample: true } },
      { method: "createPlugin", params: { name: "void", sample: false } },
      { method: "createPlugin", params: { name: "mine", sample: false } },
      { method: "createPlugin", params: { name: "notes", sample: true } },
      { method: "plugins" },
    ],
  }),
  scene({
    name: "create-placed",
    about: "A copy of the sample as the kanban places it, when the folder's has no index.ts.",
    files: { "plugins/example/notes.md": "x" },
    calls: [start, { method: "createPlugin", params: { name: "again", sample: true } }],
  }),
] satisfies Scene[];
