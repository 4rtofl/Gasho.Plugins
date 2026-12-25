// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The board's cards and headings (src/cards.ts) and the 「プラグインを作る」 panel's own (src/chat.ts). The daemon part's
// tests are in Rust (test/*.rs).
import assert from "node:assert/strict";
import { test } from "node:test";
import type { MachineInfo, SessionInfo } from "@gasho/plugin-sdk";
import {
  arrangeCards,
  assignSessions,
  blockTarget,
  boardCards,
  boardHeadings,
  cardsOf,
  issueOf,
  kanbanCards,
  placeCard,
  placementKey,
  withMachines,
  type BoardPlugins,
  type SessionLike,
} from "../src/cards.ts";
import type { FetchRepo, StateCard } from "../plugins/types.ts";
import { cardKey, heldBoard, movedCards, newPluginProblem } from "../src/chat.ts";
import type { Board, OpenPr, RepoMaterial } from "../src/types.ts";

const pr = (over: Partial<OpenPr> = {}): OpenPr => ({ number: 1, title: "t", url: "https://github.com/o/r/pull/1", headRefName: "feat/1-x", ...over });
const session = (status: SessionLike["status"], cwd = "/r/wt", over: Partial<SessionLike> = {}): SessionLike => ({ sessionId: `s-${status}`, cwd, status, ...over });
const NONE: BoardPlugins = new Map();

test("cards: a worktree without a pull request, a pull request without a worktree, and the primary checkout only when needed", () => {
  const m: RepoMaterial = {
    repo: "o/r",
    primary: { path: "/r/main", branch: "main" },
    worktrees: [
      { branch: "feat/2-a", path: "/r/wt-a" },
      { branch: "feat/3-b", path: "/r/wt-b", head: "b" },
    ],
    prs: [pr({ number: 9, headRefName: "feat/9-c", title: "C", isDraft: true, updatedAt: "2026-01-01T00:00:00Z" })],
    closed: [{ number: 4, headRefName: "feat/3-b", headRefOid: "b", state: "MERGED", title: "B", url: "https://github.com/o/r/pull/4" }],
  };
  assert.deepEqual(
    cardsOf(m, new Map(), NONE).map((c) => [c.label, c.title, c.issue, c.pr?.state, c.pr?.draft, c.column]),
    [
      ["wt-a", "feat/2-a", 2, undefined, undefined, "mine"],
      ["wt-b", "B", 3, "merged", undefined, "mine"],
      ["PR #9", "C", 9, "open", true, "mine"],
    ],
  );
  // The primary checkout shows while a session there works or awaits an answer; an idle one does not bring it.
  assert.equal(cardsOf(m, new Map([["/r/main", [session("idle", "/r/main")]]]), NONE).some((c) => c.primary), false);
  const busy = cardsOf(m, new Map([["/r/main", [session("busy", "/r/main", { managed: true })]]]), NONE);
  assert.deepEqual(busy.find((c) => c.primary)?.sessions, [{ sessionId: "s-busy", status: "busy", managed: true }]);
  assert.equal(issueOf("release/2.1"), undefined);
});

test("cards: a fork's pull request and one merged before on the same branch are not the worktree's, and a review worktree has the pull request it is for", () => {
  const merged = { number: 4, headRefName: "feat/3-b", headRefOid: "old", state: "MERGED", title: "B", url: "https://github.com/o/r/pull/4" };
  const m: RepoMaterial = {
    repo: "o/r",
    primary: { path: "/r/main", branch: "main", head: "m" },
    worktrees: [
      { branch: "feat/3-b", path: "/r/wt-b", head: "new" },
      { branch: "feat/8-c", path: "/r/review-8", head: "c" },
    ],
    // From my fork's main: not the primary checkout's.
    prs: [pr({ number: 9, headRefName: "main", isCrossRepository: true })],
    closed: [merged],
    reviews: [{ path: "/r/review-8", number: 8, title: "Someone's", url: "https://github.com/o/r/pull/8", state: "open", isDraft: true }],
  };
  const busy = new Map([["/r/main", [session("busy", "/r/main")]]]);
  assert.deepEqual(
    cardsOf(m, busy, NONE).map((c) => [c.label, c.title, c.pr?.number, c.pr?.state, c.pr?.draft, c.review]),
    [
      ["wt-b", "feat/3-b", undefined, undefined, undefined, undefined],
      ["review-8", "Someone's", 8, "open", true, true],
      ["main", "main", undefined, undefined, undefined, undefined],
      ["PR #9", "t", 9, "open", undefined, undefined],
    ],
  );
  // On the merged pull request's last commit, the worktree is still that pull request's.
  const at = cardsOf({ ...m, worktrees: [{ branch: "feat/3-b", path: "/r/wt-b", head: "old" }] }, new Map(), NONE);
  assert.deepEqual(at.find((c) => c.label === "wt-b")?.pr, { number: 4, url: merged.url, state: "merged" });
});

test("sessions go to the deepest worktree that holds their folder, across the repositories of a working server", () => {
  const byPath = assignSessions([session("busy", "/r/main/sub"), session("idle", "/r/main/wt/x"), session("waiting", "/elsewhere")], ["/r/main", "/r/main/wt"]);
  assert.deepEqual([...byPath].map(([p, ss]) => [p, ss.map((s) => s.status)]), [
    ["/r/main", ["busy"]],
    ["/r/main/wt", ["idle"]],
  ]);
  const s = (id: string, cwd: string, status: SessionInfo["status"], managed = false): SessionInfo => ({ sessionId: id, cwd, status, prLinks: [], managed }) as unknown as SessionInfo;
  const machine = { id: "m", name: "mac", connected: true, lastSeen: 0, sessions: [s("a", "/r/wt-a/src", "busy", true), s("b", "/r/wt-a", "unknown"), s("c", "/r/inner/wt", "waiting")] } as MachineInfo;
  const outer: RepoMaterial = { repo: "o/r", primary: { path: "/r/main" }, worktrees: [{ branch: "feat/2-a", path: "/r/wt-a" }], prs: [], closed: [] };
  const inner: RepoMaterial = { repo: "o/in", primary: { path: "/r/inner" }, worktrees: [{ branch: "x", path: "/r/inner/wt" }], prs: [], closed: [] };
  const board = { watched: ["/r/main", "/r/inner"], repos: [outer, inner], errors: [] };
  assert.deepEqual(
    boardCards(machine, board, NONE).map((c) => [c.label, c.sessions.map((x) => x.sessionId)]),
    [
      ["wt-a", ["a"]],
      ["wt", ["c"]],
    ],
  );
  // An offline working server shows no cards.
  assert.equal(kanbanCards([{ machine: { ...machine, connected: false }, board, plugins: NONE }]).length, 0);
});

test("a working server's placement key changes with what the cards' places come from, and with nothing else", () => {
  const s = (over: Partial<SessionInfo> = {}): SessionInfo => ({ sessionId: "a", cwd: "/r/wt-a", status: "busy", rcMode: "none", prLinks: [], managed: true, ...over });
  const m = (sessions: SessionInfo[], over: Partial<MachineInfo> = {}): MachineInfo => ({ id: "m", name: "mac", connected: true, lastSeen: 0, sessions, ...over });
  const key = placementKey(m([s(), s({ sessionId: "b", status: "unknown" })]));
  // Tokens, names, last activity, the working server's name, a session whose status is not known: the cards take none of them.
  assert.equal(
    placementKey(m([s({ tokens: { input: 9, output: 9, cacheWrite: 0, cacheRead: 9 }, name: "実装", lastActivityAt: 5 }), s({ sessionId: "b", status: "unknown", cwd: "/x" })], { name: "mini", lastSeen: 9 })),
    key,
  );
  for (const other of [
    m([s({ status: "waiting" })]),
    m([s({ cwd: "/r/wt-b" })]),
    m([s({ managed: false })]),
    m([s({ sessionId: "c" })]),
    m([s(), s({ sessionId: "b" })]),
    m([]),
    m([s()], { connected: false }),
    m([s()], { id: "n" }),
  ])
    assert.notEqual(placementKey(other), key);
});

test("rows placed before take each working server as it is now, by its id", () => {
  const before: MachineInfo = { id: "m", name: "mac", connected: true, lastSeen: 0, sessions: [] };
  const now: MachineInfo = { ...before, name: "mini" };
  const gone: MachineInfo = { ...before, id: "gone" };
  const rows = [{ machine: before, n: 1 }, { machine: gone, n: 2 }];
  const after = withMachines(rows, [now]);
  assert.deepEqual(after, [{ machine: now, n: 1 }, { machine: gone, n: 2 }]);
  assert.equal(after[1], rows[1]);
  // The same working server: the rows stay as they were.
  assert.equal(withMachines(rows, [before])[0], rows[0]);
});

test("a card goes in the column its repository's board plugin gives, with its instructions, and in the first one when the plugin fails", () => {
  const m: RepoMaterial = { repo: "o/r", primary: { path: "/r/main" }, worktrees: [{ branch: "feat/2-a", path: "/r/wt-a" }], prs: [pr({ headRefName: "feat/2-a" })], closed: [], plugin: "mine" };
  const plugins: BoardPlugins = new Map<string, { state?: unknown; error?: string }>([
    ["broken", { error: "mine/lib.ts:3：TypeScript として読めません" }],
    ["mine", { state: (c: { pr?: { number: number } }) => ({ column: "review", reason: ` PR #${c.pr?.number} `, actions: [{ label: " レビューする ", text: `/review ${c.pr?.number}` }] }) }],
    ["blank", { state: () => ({ column: "agent", actions: [{ label: "送る", text: " " }] }) }],
    ["throws", { state: () => { throw new Error("boom"); } }],
    ["odd", { state: () => ({ column: "later" }) }],
    ["empty", {}],
    ["fetched", { state: (_: unknown, fetched?: { ci?: string }) => ({ column: fetched?.ci === "pending" ? "github" : "mine" }) }],
  ]);
  const placed = (name: string | undefined) => {
    const [card] = cardsOf({ ...m, ...(name ? { plugin: name } : { plugin: undefined }) }, new Map(), plugins);
    return [card?.column, card?.reason?.text, card?.reason?.error];
  };
  assert.deepEqual(placed("mine"), ["review", "PR #1", undefined]);
  assert.deepEqual(cardsOf(m, new Map(), plugins)[0]?.actions, [{ label: "レビューする", text: "/review 1" }]);
  assert.deepEqual(placed(undefined), ["mine", undefined, undefined]);
  // An instruction that would send nothing makes the card fail as a whole, so that the plugin's mistake shows.
  assert.deepEqual(placed("blank"), ["mine", "列を決められませんでした（blank）", "state が返した指示を使えません：actions のそれぞれに、空でない label と text が要ります。"]);
  assert.equal(cardsOf({ ...m, plugin: "blank" }, new Map(), plugins)[0]?.actions, undefined);
  assert.deepEqual(placed("throws"), ["mine", "列を決められませんでした（throws）", "state が失敗しました：boom"]);
  assert.deepEqual(placed("odd"), ["mine", "列を決められませんでした（odd）", "state が知らない列を返しました：later"]);
  assert.match(placed("empty")[2] ?? "", /state を export していません/);
  // `state` gets what the plugin's `fetch` gave for the repository.
  assert.equal(cardsOf({ ...m, plugin: "fetched", fetched: { ci: "pending" } }, new Map(), plugins)[0]?.column, "github");
  // A plugin that cannot be loaded says why; one no longer in the folder says so.
  assert.deepEqual(placed("broken"), ["mine", "列を決められませんでした（broken）", "mine/lib.ts:3：TypeScript として読めません"]);
  assert.match(placeCard({ id: "x", repo: "o/r", label: "x", title: "", sessions: [] }, "gone", plugins).reason?.error ?? "", /置き場に gone\/index.ts がありません/);

  // The marks `state` gives come on the card; marks that cannot be shown put the card in "mine".
  const card: StateCard = { id: "x", repo: "o/r", label: "x", title: "", sessions: [] };
  const marked = new Map([
    ["marks", { state: () => ({ column: "github", marks: [{ text: " dev1 デプロイ中 ", detail: " since 10:00 ", active: true }, { text: "dev2", active: "yes" }] }) }],
    ["blank", { state: () => ({ column: "github", marks: [{ text: " " }] }) }],
  ]);
  assert.deepEqual(placeCard(card, "marks", marked).marks, [{ text: "dev1 デプロイ中", detail: "since 10:00", active: true }, { text: "dev2" }]);
  assert.deepEqual(placeCard(card, "blank", marked), { column: "mine", reason: { text: "列を決められませんでした（blank）", error: "state が返した印を使えません：marks のそれぞれに、空でない text が要ります。" } });
});

test("the headings above the board come from the board plugins that have them, with what their fetch gave, or say why not", () => {
  const machine = { id: "m", name: "mac", connected: true, lastSeen: 0, sessions: [] } as unknown as MachineInfo;
  const repo = (name: string, plugin?: string, fetched?: unknown): RepoMaterial => ({ repo: `o/${name}`, primary: { path: `/r/${name}` }, worktrees: [], prs: [], closed: [], ...(plugin ? { plugin } : {}), ...(fetched ? { fetched } : {}) });
  const plugins: BoardPlugins = new Map<string, { state?: unknown; headings?: unknown }>([
    ["stacks", { headings: (r: FetchRepo, f?: { last: string }) => [{ label: " dev1 ", text: `${f?.last} of ${r.repo}`, at: 5, active: false, extra: Object.keys(r).join() }] }],
    ["throws", { headings: () => { throw new Error("boom"); } }],
    ["odd", { headings: () => [{ text: "no label" }] }],
    ["plain", {}],
  ]);
  const board = { watched: [], repos: [repo("a", "stacks", { last: "wt" }), repo("b", "throws"), repo("c", "odd"), repo("d", "plain"), repo("e")], errors: [] };
  assert.deepEqual(
    boardHeadings([{ machine, board, plugins }]).map(({ repo: r, plugin, headings, error }) => [r, plugin, headings, error]),
    [
      ["o/a", "stacks", [{ label: "dev1", text: "wt of o/a", at: 5 }], undefined],
      ["o/b", "throws", [], "headings が失敗しました：boom"],
      ["o/c", "odd", [], "headings が返した見出しを使えません：それぞれに、空でない label が要ります。"],
    ],
  );
  assert.deepEqual(boardHeadings([{ machine: { ...machine, connected: false }, board, plugins }]), []);
});

test("cards put in Blocked go there with what their board plugin gave, and a pull request's record follows it to a worktree", () => {
  const m: RepoMaterial = {
    repo: "o/r",
    primary: { path: "/r/main", branch: "main" },
    worktrees: [
      { branch: "feat/2-a", path: "/r/wt-a" },
      { branch: "feat/9-c", path: "/r/wt-c" },
      { branch: "feat/3-b", path: "/r/wt-b", head: "b" },
    ],
    prs: [pr({ number: 9, headRefName: "feat/9-c" })],
    closed: [{ number: 4, headRefName: "feat/3-b", headRefOid: "b", state: "MERGED", title: "B", url: "https://github.com/o/r/pull/4" }],
    plugin: "p",
  };
  const plugins: BoardPlugins = new Map([["p", { state: () => ({ column: "review", reason: "PR がレビュー待ち", actions: [{ label: "直す", text: "/fix" }] }) }]]);
  const blocked = [
    { primary: "/r/main", path: "/r/wt-a", note: "レビューの返事", at: 5 },
    // Put in Blocked as a pull request without a worktree, before it got one.
    { primary: "/r/main", pr: 9, note: "", at: 6 },
    // Another clone's.
    { primary: "/other", path: "/r/wt-b", note: "x", at: 7 },
  ];
  const cards = cardsOf(m, new Map(), plugins, blocked);
  assert.deepEqual(
    cards.map((c) => [c.label, c.column, c.blocked?.note, c.reason?.text, c.actions?.[0]?.label]),
    [
      ["wt-a", "blocked", "レビューの返事", "PR がレビュー待ち", "直す"],
      ["wt-c", "blocked", "", "PR がレビュー待ち", "直す"],
      ["wt-b", "review", undefined, "PR がレビュー待ち", "直す"],
    ],
  );
  // What 「Blocked にする」 names a card by; a card whose pull request is done cannot go there.
  assert.deepEqual(cards.map(blockTarget), [{ primary: "/r/main", path: "/r/wt-a" }, { primary: "/r/main", path: "/r/wt-c" }, undefined]);
  const withoutWorktree = cardsOf({ ...m, worktrees: [] }, new Map(), plugins).find((c) => c.label === "PR #9");
  assert.deepEqual(withoutWorktree && blockTarget(withoutWorktree), { primary: "/r/main", pr: 9 });
});

test("a column's order: cards without the value stay below in either direction", () => {
  const machine = {} as MachineInfo;
  const rows = [3, undefined, 1].map((issue, i) => ({ machine, card: { id: String(i), repo: "o/r", repoPath: "/r", label: String(i), title: "", column: "mine" as const, sessions: [], ...(issue ? { issue } : {}) } }));
  assert.deepEqual(arrangeCards(rows, { key: "issue", desc: false }).map((r) => r.card.issue), [1, 3, undefined]);
  assert.deepEqual(arrangeCards(rows, { key: "issue", desc: true }).map((r) => r.card.issue), [3, 1, undefined]);
});

test("a new board plugin's name is one the folder has not, of the letters a folder may have", () => {
  const names = ["example", "mine"];
  assert.equal(newPluginProblem("mine", names), "mine は、もう置き場にあります。");
  assert.equal(newPluginProblem("node_modules", names), "node_modules は、カンバンが使う名前です。");
  for (const bad of ["", "../x", "a/b", "-x", ".hidden", "x".repeat(65)]) assert.notEqual(newPluginProblem(bad, names), undefined, bad);
  assert.equal(newPluginProblem("ci_flow-2", names), undefined);
});

test("while Claude works on the board plugins, each repository keeps its plugin, what its fetch gave and its error, and the cards that moved after are told", () => {
  const repo = (p: string, over: Partial<RepoMaterial> = {}): RepoMaterial => ({ repo: `o/${p}`, primary: { path: `/r/${p}`, branch: "main" }, worktrees: [], prs: [], closed: [], ...over });
  const held: Board = {
    watched: ["/r/a", "/r/b"],
    repos: [repo("a", { plugin: "flow", fetched: { ci: "old" } }), repo("b")],
    errors: [{ path: "/r/a", repo: "o/a", error: "before" }],
  };
  const now: Board = {
    watched: ["/r/a", "/r/b", "/r/c"],
    plugins: { "/r/a": "flow", "/r/b": "ci-flow", "/r/c": "flow" },
    repos: [repo("a", { plugin: "flow", fetched: { ci: "half written" } }), repo("b", { plugin: "ci-flow" }), repo("c", { plugin: "flow", fetched: 1 })],
    errors: [
      { path: "/r/a", repo: "o/a", error: "カンバン用のプラグイン（flow）の fetch が失敗しました" },
      { path: "/r/c", repo: "o/c", error: "new" },
    ],
  };
  const shown = heldBoard(now, held);
  assert.deepEqual(
    shown.repos.map((m) => [m.primary.path, m.plugin, m.fetched]),
    [
      ["/r/a", "flow", { ci: "old" }],
      ["/r/b", undefined, undefined],
      ["/r/c", "flow", 1],
    ],
  );
  assert.deepEqual(shown.errors.map((e) => e.error).sort(), ["before", "new"]);
  // What the person chose stays as it is now ("表示するリポジトリ").
  assert.deepEqual(shown.plugins, now.plugins);

  const m = { id: "m1", name: "mac", connected: true, lastSeen: 0, sessions: [] } as MachineInfo;
  const row = (id: string, column: "mine" | "review") => ({ machine: m, card: { id, column } }) as unknown as Parameters<typeof cardKey>[0];
  const before = new Map([
    ["m1/x", "mine" as const],
    ["m1/y", "mine" as const],
  ]);
  assert.deepEqual([...movedCards(before, [row("x", "review"), row("y", "mine"), row("z", "review")])], [["m1/x", "mine"]]);
});
