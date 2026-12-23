// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The kanban's cards (moved here from apps/daemon/src/kanban.ts and apps/web/src/lib/kanban.ts of
// 4rtofl/Gasho.Legacy#8): a card for each worktree of a watched repository, with its branch's pull request and the
// Claude Code sessions in it, and one for each open pull request of mine without a worktree. The web part makes them
// from what the daemon part read (Board) and the sessions of the working server (MachineInfo.sessions, Gasho's and the
// others alike). The board plugin chosen for the repository decides each card's column, the marks on it and the
// instructions on its menu, and the headings above the board (the working server's folder of board plugins,
// kanban/plugins/ of this repository at first); without one, every card goes in the first column. The daemon part runs
// the board plugins (placeCard, repoHeadings), and the web part has what it answered (Given, src/places.ts). A card put
// in "Blocked" by hand goes there instead, with what its board plugin gave. No React here, so that the tests run it as
// it is.
import type { MachineInfo } from "@gasho/plugin-sdk";
import { headingsWith, KANBAN_COLUMNS, placeWith } from "../plugins/place.ts";
import type { BoardHeading, CardAction, CardMark, CardSession, KanbanColumn, StateCard, Worktree } from "../plugins/types.ts";
import type { BlockedRecord, BlockTarget, Board, ClosedPr, OpenPr, RepoMaterial, ReviewPr } from "./types.ts";

export { KANBAN_COLUMNS };
export type { BoardHeading, CardAction, CardMark, CardSession, KanbanColumn };

/** The columns of the board: those a board plugin puts cards in, and "blocked", where the person puts them by hand. */
export type BoardColumn = KanbanColumn | "blocked";

/**
 * The columns, in their order on the board. They go by whose move it is next; a card in "Blocked" waits for another
 * person, as one in "レビュー待ち" does, so it comes after that and before "完了".
 */
export const BOARD_COLUMNS: { id: BoardColumn; label: string }[] = [
  ...KANBAN_COLUMNS.filter((c) => c.id !== "done"),
  { id: "blocked", label: "Blocked" },
  ...KANBAN_COLUMNS.filter((c) => c.id === "done"),
];

/** A session as the cards read it. */
export interface SessionLike extends CardSession {
  cwd: string;
}

/** A card on the board: what `state` gets, and where it put it. */
export interface KanbanCard extends StateCard {
  column: BoardColumn;
  /** The primary checkout of its repository (a real path): what "Blocked にする" names it by, with its worktree or pull request. */
  repoPath: string;
  /** Put in "Blocked" by hand: the record. The rest of the card is as its board plugin gave it. */
  blocked?: BlockedRecord;
  /** Why the card is in its column, as the board plugin said; `error` when it could not tell (the card is in "mine"). */
  reason?: { text: string; error?: string };
  /** The instructions the board plugin gave for the card's menu. */
  actions?: CardAction[];
  /** The marks the board plugin put on the card. */
  marks?: CardMark[];
}

export interface PlacedCard {
  machine: MachineInfo;
  card: KanbanCard;
}

/** A number between separators (/ - _ #), so versions such as release/2.1 are not taken for an issue. */
const ISSUE_NUMBER = /(?:^|[/_#-])(\d+)(?=$|[/_-])/;

export function issueOf(branch: string | undefined): number | undefined {
  const m = ISSUE_NUMBER.exec(branch ?? "");
  return m?.[1] ? Number(m[1]) : undefined;
}

const basename = (p: string): string => p.replace(/\/+$/, "").split("/").pop() || p;

/** Each session goes to the deepest of `paths` that holds its folder; sessions outside all of them are left out. */
export function assignSessions(sessions: readonly SessionLike[], paths: readonly string[]): Map<string, SessionLike[]> {
  const deepestFirst = [...new Set(paths)].sort((a, b) => b.length - a.length);
  const out = new Map<string, SessionLike[]>();
  for (const s of sessions) {
    const p = deepestFirst.find((d) => s.cwd === d || s.cwd.startsWith(`${d.replace(/\/+$/, "")}/`));
    if (p) out.set(p, [...(out.get(p) ?? []), s]);
  }
  return out;
}

/** Where a board plugin puts a card, why, the marks it puts on it and what its menu sends. */
export type Placed = Pick<KanbanCard, "reason" | "marks" | "actions"> & { column: KanbanColumn };

/** The headings a repository's board plugin gives; `error` (and no headings) when it failed. */
export interface ShownHeadings {
  headings: BoardHeading[];
  error?: string;
}

/** What the daemon part answered for a working server's board plugins: by the cards' ids, and the repositories' primary checkouts. */
export interface Given {
  cards: ReadonlyMap<string, Placed>;
  headings: ReadonlyMap<string, ShownHeadings>;
}

/**
 * A board plugin: in the daemon part, which runs it, what its index.ts exports, or why it cannot be used; in the web
 * part, what the daemon part answered (`given`).
 */
export interface BoardPlugin {
  state?: unknown;
  headings?: unknown;
  error?: string;
  given?: Given;
}

/** A working server's board plugins, by their folder's name. */
export type BoardPlugins = ReadonlyMap<string, BoardPlugin>;

/** Where a card goes when its board plugin `name` could not tell, with why. */
export const unplaced = (name: string, error: string): Placed => ({ column: "mine", reason: { text: `列を決められませんでした（${name}）`, error } });

/**
 * The board plugins chosen on `board`, before the daemon part has answered for any of their cards: the board waits for
 * them, rather than putting every card in "mine" first.
 */
export const notAnswered = (board: Board): BoardPlugins =>
  new Map(board.repos.flatMap((m) => (m.plugin === undefined ? [] : [[m.plugin, { given: { cards: new Map(), headings: new Map() } }]])));

/**
 * Where the board plugin `name` puts a card, the marks it puts on it and what its menu sends, with what its `fetch`
 * gave: "mine" and nothing without one, and when it fails.
 */
export function placeCard(card: StateCard, name: string | undefined, plugins: BoardPlugins, fetched?: unknown): Placed {
  if (name === undefined) return { column: "mine" };
  const plugin = plugins.get(name);
  const given = plugin?.given?.cards.get(card.id);
  if (given) return given;
  const placed = plugin === undefined ? { error: `置き場に ${name}/index.ts がありません。` } : plugin.error !== undefined ? { error: plugin.error } : placeWith(plugin.state, card, fetched);
  if ("error" in placed) return unplaced(name, placed.error);
  const { reason, ...rest } = placed;
  return { ...rest, ...(reason ? { reason: { text: reason } } : {}) };
}

/** The headings above the board from one repository's board plugin. */
export interface RepoHeadings extends ShownHeadings {
  machine: MachineInfo;
  repo: string;
  /** Its primary checkout: `repo` is the same for two clones of one repository. */
  path: string;
  plugin: string;
}

/** The headings the board plugin of the repository `m` gives, with what its `fetch` gave; undefined when it has none. */
export function repoHeadings(m: RepoMaterial, plugins: BoardPlugins): ShownHeadings | undefined {
  const { plugin, fetched, ...repo } = m;
  const loaded = plugin === undefined ? undefined : plugins.get(plugin);
  if (loaded?.given) return loaded.given.headings.get(m.primary.path);
  if (typeof loaded?.headings !== "function") return undefined;
  const shown = headingsWith(loaded.headings, repo, fetched);
  return "error" in shown ? { headings: [], error: shown.error } : { headings: shown };
}

/** The headings the board plugins of the connected working servers' repositories give, with what their `fetch` gave. */
export function boardHeadings(boards: { machine: MachineInfo; board: Board; plugins: BoardPlugins }[]): RepoHeadings[] {
  return boards
    .filter((b) => b.machine.connected)
    .flatMap(({ machine, board, plugins }) =>
      board.repos.flatMap((m): RepoHeadings[] => {
        const shown = repoHeadings(m, plugins);
        return m.plugin === undefined || !shown ? [] : [{ machine, repo: m.repo, path: m.primary.path, plugin: m.plugin, ...shown }];
      }),
    );
}

const cardSession = (s: SessionLike): CardSession => ({ sessionId: s.sessionId, status: s.status, ...(s.managed ? { managed: true } : {}) });

/** A pull request as a card shows it. */
interface ShownPr {
  pr: NonNullable<StateCard["pr"]>;
  title: string;
  updatedAt?: string;
}

const openShown = (p: OpenPr): ShownPr => ({
  pr: { number: p.number, url: p.url, state: "open", ...(p.isDraft ? { draft: true } : {}) },
  title: p.title,
  ...(p.updatedAt ? { updatedAt: p.updatedAt } : {}),
});

const closedShown = (p: ClosedPr): ShownPr => ({ pr: { number: p.number, url: p.url, state: p.state === "MERGED" ? "merged" : "closed" }, title: p.title });

const reviewShown = (p: ReviewPr): ShownPr => ({
  pr: { number: p.number, url: p.url, state: p.state, ...(p.isDraft ? { draft: true } : {}) },
  title: p.title,
  ...(p.updatedAt ? { updatedAt: p.updatedAt } : {}),
});

/**
 * The pull request each worktree of `m` shows on its card. A worktree gets the pull request of its branch only from
 * this repository (a fork's branch of the same name is another one), and a closed one only while it is on that pull
 * request's last commit (a new worktree on the branch of a pull request merged before is new work); a review worktree,
 * the one it is for.
 */
function worktreePrs(m: RepoMaterial): (t: Worktree) => { shown?: ShownPr; review: boolean } {
  const open = new Map(m.prs.filter((p) => !p.isCrossRepository).map((p) => [p.headRefName, p]));
  const closedOf = new Map(m.closed.map((p) => [p.headRefName, p]));
  const reviews = new Map((m.reviews ?? []).map((r) => [r.path, r]));
  return (t) => {
    const review = reviews.get(t.path);
    if (review) return { shown: reviewShown(review), review: true };
    const pr = t.branch === undefined ? undefined : open.get(t.branch);
    if (pr) return { shown: openShown(pr), review: false };
    const closed = t.branch === undefined ? undefined : closedOf.get(t.branch);
    return { ...(closed?.headRefOid !== undefined && closed.headRefOid === t.head ? { shown: closedShown(closed) } : {}), review: false };
  };
}

/**
 * The cards of one repository as its board plugin's `state` gets them: its worktrees, its primary checkout while it has
 * an open pull request or a session there works or awaits an answer (work on main is not missed), and my open pull
 * requests without a worktree.
 */
export function stateCardsOf(m: RepoMaterial, byPath: Map<string, SessionLike[]>): StateCard[] {
  const prOf = worktreePrs(m);
  const trees: (Worktree & { primary: boolean })[] = [...m.worktrees.map((w) => ({ ...w, primary: false })), { ...m.primary, primary: true }];
  const cards: StateCard[] = [];
  const card = (t: Partial<Worktree> & { primary: boolean }, shown: ShownPr | undefined, sessions: SessionLike[], review = false) => {
    const issue = issueOf(t.branch);
    cards.push({
      // A pull request without a worktree shows once per clone of its repository, so the clone is part of its id.
      id: `${m.repo}:${t.path ?? `${m.primary.path}#pr-${shown?.pr.number}`}`,
      repo: m.repo,
      label: t.path ? basename(t.path) : `PR #${shown?.pr.number}`,
      ...(t.path ? { path: t.path } : {}),
      ...(t.branch ? { branch: t.branch } : {}),
      ...(t.detached ? { detached: true } : {}),
      ...(t.rebasing ? { rebasing: true } : {}),
      ...(t.primary ? { primary: true } : {}),
      title: shown?.title || t.branch || basename(t.path ?? ""),
      ...(issue !== undefined ? { issue } : {}),
      ...(shown ? { pr: shown.pr } : {}),
      ...(review ? { review: true as const } : {}),
      ...(shown?.updatedAt ? { updatedAt: shown.updatedAt } : {}),
      sessions: sessions.map(cardSession),
    });
  };
  const taken = new Set<number>();
  for (const t of trees) {
    const sessions = byPath.get(t.path) ?? [];
    const { shown, review } = prOf(t);
    const open = !review && shown?.pr.state === "open";
    if (t.primary && !open && !sessions.some((s) => s.status === "busy" || s.status === "waiting")) continue;
    if (shown) taken.add(shown.pr.number);
    card(t, shown, sessions, review);
  }
  for (const pr of m.prs) if (!taken.has(pr.number)) card({ branch: pr.headRefName, primary: false }, openShown(pr), []);
  return cards;
}

/**
 * Whether `target` names a card of `m` that can be in "Blocked": a worktree that is there and whose pull request is not
 * merged or closed, or an open pull request of mine. The daemon part drops the records that no longer do.
 */
export function blockable(m: RepoMaterial, target: BlockTarget): boolean {
  if (target.pr !== undefined) return m.prs.some((p) => p.number === target.pr);
  const tree = [m.primary, ...m.worktrees].find((t) => t.path === target.path);
  const state = tree && worktreePrs(m)(tree).shown?.pr.state;
  return tree !== undefined && state !== "merged" && state !== "closed";
}

/** What "Blocked にする" names `card` by: its worktree, or else its open pull request; none once its pull request is done. */
export function blockTarget(card: KanbanCard): BlockTarget | undefined {
  if (card.pr?.state === "merged" || card.pr?.state === "closed") return undefined;
  if (card.path !== undefined) return { primary: card.repoPath, path: card.path };
  return card.pr?.state === "open" ? { primary: card.repoPath, pr: card.pr.number } : undefined;
}

/** The record that puts `card` in "Blocked": its worktree's, or its open pull request's. */
function blockedOf(card: StateCard, records: readonly BlockedRecord[]): BlockedRecord | undefined {
  const byPath = card.path === undefined ? undefined : records.find((r) => r.path === card.path);
  return byPath ?? (card.pr?.state === "open" ? records.find((r) => r.pr === card.pr?.number) : undefined);
}

/**
 * The cards of one repository, where its board plugin puts them, or in "Blocked" when put there by hand. In the web
 * part, a card the daemon part has not been asked for yet (a new worktree's) comes with its answer.
 */
export function cardsOf(m: RepoMaterial, byPath: Map<string, SessionLike[]>, plugins: BoardPlugins, blocked: readonly BlockedRecord[] = []): KanbanCard[] {
  const records = blocked.filter((r) => r.primary === m.primary.path);
  const given = m.plugin === undefined ? undefined : plugins.get(m.plugin)?.given;
  const cards = stateCardsOf(m, byPath).filter((c) => !given || given.cards.has(c.id));
  return cards.map((c) => {
    const record = blockedOf(c, records);
    return { ...c, ...placeCard(c, m.plugin, plugins, m.fetched), repoPath: m.primary.path, ...(record ? { column: "blocked" as const, blocked: record } : {}) };
  });
}

/** The sessions of a working server as they are now, by the folder of the board they work in. */
export function sessionsByPath(machine: MachineInfo, board: Board): Map<string, SessionLike[]> {
  const live: SessionLike[] = machine.sessions
    .filter((s) => s.status !== "unknown")
    .map((s) => ({ sessionId: s.sessionId, cwd: s.cwd, status: s.status, ...(s.managed ? { managed: true } : {}) }));
  // Across the repositories at once: a session in a repository inside another one goes to the inner one only.
  return assignSessions(
    live,
    board.repos.flatMap((m) => [m.primary.path, ...m.worktrees.map((w) => w.path)]),
  );
}

/**
 * Whether `card` is no longer one of `board`'s, in whatever column: its repository is watched no more, or has it no
 * more. A repository watched but not read yet (its daemon part just started) does not tell.
 */
export function cardGone(machine: MachineInfo, board: Board, card: KanbanCard): boolean {
  const m = board.repos.find((r) => r.primary.path === card.repoPath);
  if (!m) return !board.watched.includes(card.repoPath);
  return !stateCardsOf(m, sessionsByPath(machine, board)).some((c) => c.id === card.id);
}

/** The cards of one working server's board, with its sessions as they are now. */
export function boardCards(machine: MachineInfo, board: Board, plugins: BoardPlugins): KanbanCard[] {
  const byPath = sessionsByPath(machine, board);
  return board.repos.flatMap((m) => cardsOf(m, byPath, plugins, board.blocked));
}

/**
 * What of a working server the cards' places come from (boardCards, boardHeadings): its id, whether it is connected,
 * and its sessions the cards take, by their id, folder, status and whether Gasho started them. Its sessions' tokens,
 * names or last activity change none of it: the board plugins are not asked again for those, and a card reads them
 * from the working server as it is now (withMachines).
 */
export function placementKey(machine: MachineInfo): string {
  const sessions = machine.sessions.filter((s) => s.status !== "unknown").map((s) => [s.sessionId, s.cwd, s.status, s.managed === true]);
  return JSON.stringify([machine.id, machine.connected, sessions]);
}

/**
 * `rows` (cards or headings placed from the working servers as they were) with each working server as it is now in
 * `machines`, by its id: what a card shows of it (its sessions' names, the one used last, its name, whether it can
 * start sessions) follows it. A row whose working server is gone, or is the same, stays as it was.
 */
export function withMachines<T extends { machine: MachineInfo }>(rows: readonly T[], machines: readonly MachineInfo[]): T[] {
  const byId = new Map(machines.map((m) => [m.id, m]));
  return rows.map((r) => {
    const now = byId.get(r.machine.id);
    return now === undefined || now === r.machine ? r : { ...r, machine: now };
  });
}

const ORDER = new Map(BOARD_COLUMNS.map((c, i) => [c.id, i]));

/** By column, and in a column the pull request that has not moved for the longest first; cards without one last. */
export function sortCards(cards: PlacedCard[]): PlacedCard[] {
  return [...cards].sort(
    (a, b) =>
      (ORDER.get(a.card.column) ?? 0) - (ORDER.get(b.card.column) ?? 0) ||
      Number(a.card.updatedAt === undefined) - Number(b.card.updatedAt === undefined) ||
      (a.card.updatedAt ?? "").localeCompare(b.card.updatedAt ?? ""),
  );
}

/** The cards of the connected working servers, each with its own board plugins. */
export function kanbanCards(boards: { machine: MachineInfo; board: Board; plugins: BoardPlugins }[]): PlacedCard[] {
  return sortCards(
    boards.filter((b) => b.machine.connected).flatMap(({ machine, board, plugins }) => boardCards(machine, board, plugins).map((card) => ({ machine, card }))),
  );
}

/**
 * Each column's width at first (they fit a 1440-wide screen beside the sidebar), and whether its cards start as one
 * line: the columns I cannot move myself, as in the personal worktree-board.
 */
export const COLUMN_DEFAULTS: Record<BoardColumn, { width: number; compact: boolean }> = {
  mine: { width: 300, compact: false },
  agent: { width: 220, compact: false },
  github: { width: 220, compact: false },
  review: { width: 220, compact: true },
  // Detailed: the note of whom each card waits for shows on it.
  blocked: { width: 220, compact: false },
  done: { width: 200, compact: true },
};
export const COLUMN_WIDTH = { min: 180, max: 720 };

export type KanbanSortKey = "issue" | "pr" | "updated";
export interface KanbanSort {
  key: KanbanSortKey;
  desc: boolean;
}

/** The orders a column can take besides the default one; `asc` and `desc` say what each direction means. */
export const KANBAN_SORTS: Record<KanbanSortKey, { label: string; short: string; value: (c: KanbanCard) => number | undefined; asc: string; desc: string }> = {
  issue: { label: "Issue 番号", short: "Issue", value: (c) => c.issue, asc: "小さい順", desc: "大きい順" },
  pr: { label: "PR 番号", short: "PR", value: (c) => c.pr?.number, asc: "小さい順", desc: "大きい順" },
  updated: { label: "最終更新", short: "更新", value: (c) => (c.updatedAt ? Date.parse(c.updatedAt) : undefined), asc: "古い順", desc: "新しい順" },
};

/** A column's cards in `sort`; cards without the value stay below in either direction, ties keep the default order. */
export function arrangeCards(rows: PlacedCard[], sort: KanbanSort | undefined): PlacedCard[] {
  if (!sort) return rows;
  const value = KANBAN_SORTS[sort.key].value;
  return [...rows].sort((a, b) => {
    const x = value(a.card);
    const y = value(b.card);
    if (x === undefined || y === undefined) return Number(x === undefined) - Number(y === undefined);
    return sort.desc ? y - x : x - y;
  });
}
