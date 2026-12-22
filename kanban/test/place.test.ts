// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The daemon part's `place`, called as gasho-daemon calls it (test/daemon.ts): the board plugins of the working
// server's folder run `state` and `headings` there, and the web part makes its cards and headings of the answer alone.
import assert from "node:assert/strict";
import fs from "node:fs/promises";
import path from "node:path";
import { after, before, test } from "node:test";
import type { MachineInfo, SessionInfo } from "@gasho/plugin-sdk";
import { fakeContext, loadDaemon, type Daemon, type Run } from "../../test/daemon.ts";
import { headings as sampleHeadings, state as sampleState } from "../plugins/example/index.ts";
import type { StateCard } from "../plugins/types.ts";
import type { PluginSet } from "../src/board-code.ts";
import { boardHeadings, kanbanCards, type BoardPlugins } from "../src/cards.ts";
import { asksFor, placesOf, type PlaceAnswer, type PlaceAsk } from "../src/places.ts";
import type { Board } from "../src/types.ts";

/** What the daemon part may get in one call, as JSON (RequestTarget.params of the SDK). */
const PARAMS_MAX = 64 * 1024;

const tree = (name: string, branch: string, head: string) => `worktree /r/${name}\nHEAD ${head}\nbranch refs/heads/${branch}\n`;
const WORKTREES = [
  tree("main", "main", "a0"),
  tree("wt-1", "feat/1-deploys", "a1"),
  tree("wt-2", "feat/2-ci", "a2"),
  tree("wt-3", "feat/3-review", "a3"),
  tree("wt-4", "feat/4-draft", "a4"),
  tree("wt-5", "feat/5-merged", "a5"),
  tree("wt-6", "feat/6-busy", "a6"),
  tree("wt-7", "feat/7-new", "a7"),
].join("\n");
const url = (n: number) => `https://github.com/o/r/pull/${n}`;
const OPEN = [
  { number: 12, title: "CI", url: url(12), headRefName: "feat/2-ci", isDraft: false, updatedAt: "2026-11-01T00:00:00Z", isCrossRepository: false, statusCheckRollup: [{ __typename: "CheckRun", status: "IN_PROGRESS" }] },
  { number: 13, title: "Review", url: url(13), headRefName: "feat/3-review", isDraft: false, updatedAt: "2026-11-02T00:00:00Z", isCrossRepository: false },
  { number: 14, title: "Draft", url: url(14), headRefName: "feat/4-draft", isDraft: true, updatedAt: "2026-11-03T00:00:00Z", isCrossRepository: false },
];
const CLOSED = [{ number: 15, title: "Merged", url: url(15), headRefName: "feat/5-merged", headRefOid: "a5", state: "MERGED", isCrossRepository: false }];

/** A working server with the repository o/r at /r/main: its git, gh, and two deploys going on. */
const run: Run = ({ command, args }) => {
  const rest = args[0] === "-C" ? args.slice(2) : args;
  if (command === "ps") return "  101 bash /r/wt-1/deploy.sh --stage dev1\n  102 bash /r/main/deploy.sh --stage dev2\n";
  if (command === "git") {
    if (rest.includes("rev-parse")) return "/r/main/.git\n";
    if (rest.includes("worktree")) return WORKTREES;
    return "git@github.com:o/r.git\n";
  }
  if (rest.includes("rate_limit")) return JSON.stringify({ resources: { graphql: { limit: 5000, remaining: 5000, reset: 2_000 } } });
  if (rest.includes("graphql")) return JSON.stringify({ data: { repository: { nameWithOwner: "o/r" } } });
  return JSON.stringify(rest[rest.indexOf("--state") + 1] === "open" ? OPEN : CLOSED);
};

const session = (sessionId: string, cwd: string, status: SessionInfo["status"]): SessionInfo => ({ sessionId, cwd, status, rcMode: "none", prLinks: [], managed: true });
const machine: MachineInfo = { id: "m1", name: "mac", connected: true, lastSeen: 0, sessions: [session("s6", "/r/wt-6/src", "busy"), session("s7", "/r/wt-7", "waiting")] };

let daemon: Daemon;
const { ctx, events } = fakeContext({ run, folders: ["/r/main"] });
const FOLDER = path.join(ctx.dataDir, "plugins");

const call = async <T,>(method: string, params?: unknown): Promise<T> => (await daemon.call(method, params, ctx)) as T;
/** The version the web parts were told last. */
const told = (): string => (events.findLast((e) => e.topic === "plugins")?.data as { version: string } | undefined)?.version ?? "";

/** Waits until `ok` holds, running `again` every second meanwhile (a watcher that did not hear a file saved). */
async function until(ok: () => boolean | Promise<boolean>, again: () => Promise<unknown> = async () => undefined): Promise<void> {
  const end = Date.now() + 30_000;
  let next = Date.now() + 1000;
  while (!(await ok())) {
    if (Date.now() > end) throw new Error("timed out");
    if (Date.now() >= next) {
      await again();
      next = Date.now() + 1000;
    }
    await new Promise((r) => setTimeout(r, 20));
  }
}

async function save(name: string, code: string): Promise<void> {
  await fs.mkdir(path.join(FOLDER, name), { recursive: true });
  await fs.writeFile(path.join(FOLDER, name, "index.ts"), code);
}

/** The board once o/r is read with the board plugin `name`, and `ok` holds. */
async function boardWith(name: string, ok: (fetched: unknown) => boolean): Promise<Board> {
  await call("watch", { paths: ["/r/main"], plugins: { "/r/main": name } });
  let board: Board | undefined;
  await until(async () => {
    board = await call<Board>("board");
    return !board.checking && board.repos[0]?.plugin === name && ok(board.repos[0]?.fetched);
  });
  return board!;
}

/** What the web part has of `board`: the daemon part's answers to what it asks, read. */
async function placed(board: Board, version: string): Promise<BoardPlugins> {
  const asks = asksFor(machine, board, version);
  return placesOf(asks, await Promise.all(asks.map((ask) => call<unknown>("place", ask))));
}

before(async () => {
  daemon = await loadDaemon("kanban");
  await daemon.start(ctx);
  await call("plugins");
});

after(async () => {
  await daemon.stop();
  await fs.rm(ctx.dataDir, { recursive: true, force: true });
});

test("the sample gives the same columns, marks, instructions and headings through the daemon part as its state and headings do", async () => {
  const board = await boardWith("example", (f) => f !== undefined);
  const plugins = await placed(board, told());
  const direct: BoardPlugins = new Map([["example", { state: sampleState, headings: sampleHeadings }]]);

  const cards = kanbanCards([{ machine, board, plugins }]);
  assert.deepEqual(cards, kanbanCards([{ machine, board, plugins: direct }]));
  assert.deepEqual(boardHeadings([{ machine, board, plugins }]), boardHeadings([{ machine, board, plugins: direct }]));
  assert.deepEqual(
    Object.fromEntries(cards.map(({ card }) => [card.label, [card.column, card.reason?.text, card.marks?.map((m) => m.text), card.actions?.map((a) => a.label)]])),
    {
      "wt-1": ["github", "dev1 にデプロイしている", ["dev1 デプロイ中"], undefined],
      "wt-2": ["github", "CI が動いている", undefined, undefined],
      "wt-3": ["review", "PR がレビュー待ち", undefined, ["レビューのコメントに対応する"]],
      "wt-4": ["mine", "PR が Draft", undefined, ["PR を見直す"]],
      "wt-5": ["done", "マージ済み", undefined, undefined],
      "wt-6": ["agent", "Claude が作業している", undefined, undefined],
      "wt-7": ["mine", "Claude が答えを待っている", undefined, undefined],
    },
  );
  assert.deepEqual(
    boardHeadings([{ machine, board, plugins }]).flatMap((r) => r.headings.map((h) => [h.label, h.active])),
    [
      ["dev1", true],
      ["dev2", true],
    ],
  );
});

test("the daemon part answers with its board plugins' names and versions, and never with their code", async () => {
  await save("noted", 'export const state = () => ({ column: "mine", reason: "a text of the code" });\n');
  await until(async () => (await call<PluginSet>("plugins")).names.includes("noted"), () => save("noted", 'export const state = () => ({ column: "mine", reason: "a text of the code" });\n'));
  const set = await call<PluginSet>("plugins");
  assert.equal(set.places, true);
  assert.deepEqual(set.plugins.map((p) => [p.name, Object.keys(p).sort()]), [
    ["example", ["hash", "name"]],
    ["noted", ["hash", "name"]],
  ]);
  const made = await call<PluginSet>("createPlugin", { name: "copied", sample: true });
  assert.ok(made.names.includes("copied"));
  for (const answer of [set, made]) assert.doesNotMatch(JSON.stringify(answer), /a text of the code|modules|=>/);
});

test("saving a board plugin's file tells the web parts a new version, whose cards go where the saved code puts them; the version before stays for a board that keeps it, with what its fetch gave", async () => {
  const code = (column: string, key: string) =>
    [
      `export const fetch = async () => ({ ${key}: "${key}" });`,
      `export const state = (card, info) => ({ column: "${column}", reason: \`\${card.label} \${info?.${key}}\` });`,
      `export const headings = (repo, info) => [{ label: repo.repo, text: info?.${key} }];`,
    ].join("\n");
  const first = told();
  await save("flow", code("review", "one"));
  await until(() => told() !== first, () => save("flow", code("review", "one")));
  const one = told();
  const board = await boardWith("flow", (f) => (f as { one?: string } | undefined)?.one === "one");
  const shown = async (version: string) => {
    const plugins = await placed(board, version);
    const card = kanbanCards([{ machine, board, plugins }]).find((c) => c.card.label === "wt-7")?.card;
    return [card?.column, card?.reason?.text, ...boardHeadings([{ machine, board, plugins }]).flatMap((r) => r.headings.map((h) => h.text))];
  };
  assert.deepEqual(await shown(one), ["review", "wt-7 one", "one"]);

  await save("flow", code("agent", "two"));
  await until(() => told() !== one, () => save("flow", code("agent", "two")));
  const two = told();
  await until(async () => (await shown(two))[1] === "wt-7 two");
  assert.deepEqual(await shown(two), ["agent", "wt-7 two", "two"]);
  assert.deepEqual(await shown(one), ["review", "wt-7 one", "one"]);
  // A version this process never had (gasho-daemon started again): the plugins as they are now.
  assert.deepEqual(await shown("gone"), ["agent", "wt-7 two", "two"]);
});

test("a board plugin that fails, and one that is not in the folder, say why on their cards; a repository that is not watched is left out", async () => {
  await save("broken", "export const headings = () => [];\n");
  await save("throws", 'export const state = () => { throw new Error("boom"); };\nexport const headings = () => { throw new Error("bang"); };\n');
  await until(async () => {
    const { names } = await call<PluginSet>("plugins");
    return names.includes("broken") && names.includes("throws");
  }, () => save("broken", "export const headings = () => [];\n"));
  const card: StateCard = { id: "x", repo: "o/r", label: "x", title: "", sessions: [] };
  const ask = (plugin: string, at = "/r/main"): PlaceAsk => ({ version: told(), repos: [{ path: at, plugin, cards: [card] }] });
  const answer = async (plugin: string) => (await call<PlaceAnswer>("place", ask(plugin))).repos[0];
  assert.deepEqual(await answer("throws"), {
    path: "/r/main",
    cards: [{ id: "x", column: "mine", reason: { text: "列を決められませんでした（throws）", error: "state が失敗しました：boom" } }],
    headings: [],
    error: "headings が失敗しました：bang",
  });
  assert.match((await answer("broken"))?.cards[0]?.reason?.error ?? "", /state を export していません/);
  assert.match((await answer("gone"))?.cards[0]?.reason?.error ?? "", /置き場に gone\/index.ts がありません/);
  assert.deepEqual(await call("place", ask("throws", "/elsewhere")), { repos: [] });
  for (const odd of [undefined, null, {}, { version: 1, repos: [] }, { version: "", repos: [{ path: "/r/main", plugin: "throws", cards: [null] }] }]) {
    await assert.rejects(call("place", odd), { message: "列を決めるカードの指定が正しくありません。", user: true });
  }
});

test("what a board plugin changes in what it gets stays out of the board and of the next call", async () => {
  const code = [
    'export const fetch = async () => ({ list: ["b", "a"] });',
    'export const state = (card, info) => ({ column: "mine", reason: String(info?.list.push("x")) });',
    "export const headings = (repo, info) => [{ label: String(repo.worktrees.splice(0).length), text: String(info?.list.length) }];",
  ].join("\n");
  const first = told();
  await save("changes", code);
  await until(() => told() !== first, () => save("changes", code));
  const board = await boardWith("changes", (f) => f !== undefined);
  const once = await placed(board, told());
  assert.deepEqual(await placed(board, told()), once);
  assert.deepEqual((await call<Board>("board")).repos[0]?.worktrees, board.repos[0]?.worktrees);
});

test("a board with more cards than one call takes is asked for in several, each card once", () => {
  const worktrees = Array.from({ length: 400 }, (_, i) => ({ path: `/r/${"深いフォルダー".repeat(5)}/wt-${i}`, branch: `feat/${i}-${"x".repeat(80)}` }));
  const repo = (name: string, trees: typeof worktrees, plugin?: string) => ({ repo: `o/${name}`, primary: { path: `/r/${name}` }, worktrees: trees, prs: [], closed: [], ...(plugin ? { plugin } : {}) });
  const board: Board = { watched: [], repos: [repo("many", worktrees, "a"), repo("none", [], "b"), repo("plain", worktrees.slice(0, 1))], errors: [] };
  const asks = asksFor(machine, board, "v");
  assert.ok(asks.length > 1);
  for (const ask of asks) assert.ok(JSON.stringify(ask).length <= PARAMS_MAX);
  assert.deepEqual(asks.flatMap((a) => a.repos.filter((r) => r.path === "/r/many").flatMap((r) => r.cards.map((c) => c.path))), worktrees.map((w) => w.path));
  // A repository without cards is asked for too, for its headings; one without a board plugin is not.
  assert.deepEqual([...new Set(asks.flatMap((a) => a.repos.map((r) => r.path)))], ["/r/many", "/r/none"]);
});

test("the web part makes no module of what it gets: its files have no import(), eval, Function or address of a Blob", async () => {
  const web = path.join(import.meta.dirname, "../src/web");
  const files = (await fs.readdir(web, { recursive: true })).filter((f) => /\.tsx?$/.test(f));
  assert.ok(files.includes("board.tsx"));
  for (const f of files) assert.doesNotMatch(await fs.readFile(path.join(web, f), "utf8"), /\bimport\s*\(|\bimport\s*\/\*|\beval\s*\(|\bFunction\s*\(|createObjectURL|linkPlugin/, f);
});
