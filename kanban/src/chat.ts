// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the board's 「プラグインを作る」 panel decides, apart from drawing it: the names a new board plugin may take, what
// the first message of a conversation says, what stays typed once it was sent, which session runs a plugin's
// conversation now, how the board keeps the board plugins as they were while Claude works on them, and which cards a
// reload moved. No React here, so that the tests run it as it is.
import type { MachineInfo, SessionInfo } from "@gasho/plugin-sdk";
import type { PluginProblem } from "./board-code.ts";
import type { BoardColumn, PlacedCard } from "./cards.ts";
import type { Board } from "./types.ts";

/** A new board plugin's name, which is its folder's: letters, digits, - and _, not starting with - or _. */
const NAME = /^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$/;
/** Folders of the board plugins' folder that are not plugins (src/daemon/folder.ts). */
const RESERVED = new Set(["node_modules"]);

/** Why `name` cannot be a new board plugin's, for people; undefined when it can. `names`: the plugins there are. */
export function newPluginProblem(name: string, names: readonly string[]): string | undefined {
  if (!name) return "名前を入れてください。";
  if (!NAME.test(name)) return "名前に使えるのは、英数字と - と _ です（64 文字まで。先頭は英数字）。";
  if (RESERVED.has(name)) return `${name} は、カンバンが使う名前です。`;
  if (names.includes(name)) return `${name} は、もう置き場にあります。`;
  return undefined;
}

/** The first message of a conversation about a new board plugin: where it goes, and what it is for, then the request. */
export function newPluginMessage(name: string, repos: readonly string[], sample: boolean, text: string): string {
  const lines = [
    `このフォルダー（カンバン用のプラグインの置き場）の ${name}/ に、カンバン用のプラグイン「${name}」を作ってください。書き方は AGENTS.md にあります。`,
    sample ? `${name}/ には、見本（example/）を写してあります。` : `${name}/ は空のフォルダーです。`,
    repos.length > 0 ? `カンバンは、このプラグインを ${repos.join("・")} のカードに使います。` : undefined,
  ];
  return `${lines.filter(Boolean).join("\n")}\n\n${text.trim()}`;
}

/** The first message of a new conversation about a board plugin there is. */
export function pluginMessage(name: string, text: string): string {
  return `このフォルダー（カンバン用のプラグインの置き場）の ${name}/ にある、カンバン用のプラグイン「${name}」について頼みます。書き方は AGENTS.md にあります。\n\n${text.trim()}`;
}

/** What 「Claude に直してもらう」 sends: the plugin's problems, each with its file and line, as the board shows them. */
export function fixMessage(name: string, problems: readonly PluginProblem[]): string {
  const lines = problems.map((p) => `- ${p.file ? `${p.file}${p.line !== undefined ? `:${p.line}` : ""}：` : ""}${p.error}`);
  return [
    `このフォルダー（カンバン用のプラグインの置き場）の ${name}/ にある、カンバン用のプラグイン「${name}」を、カンバンが読み込めません。読み込めるように直してください。書き方は AGENTS.md にあります。`,
    "",
    "カンバンが出した理由：",
    ...lines,
  ].join("\n");
}

/** What is left in the panel's box once `sent` was sent: what was typed after it meanwhile, or all of it when `sent` was changed. */
export function leftAfter(now: string, sent: string): string {
  return now.startsWith(sent) ? now.slice(sent.length).trimStart() : now;
}

/**
 * The session that runs a conversation now: the one it was started with, or the one that went on from it under another
 * id (/clear and the like keep the earlier ids in previousSessionIds). Undefined when Gasho no longer lists it.
 */
export function chatSession(machine: MachineInfo | undefined, sessionId: string | undefined): SessionInfo | undefined {
  if (!machine || !sessionId) return undefined;
  return machine.sessions.find((s) => s.sessionId === sessionId) ?? machine.sessions.find((s) => s.previousSessionIds?.includes(sessionId));
}

/**
 * The board while Claude works on the board plugins: as it is now, but with each repository's board plugin, what its
 * `fetch` gave and its error as they were in `held` (when the work started), so that a file saved half written neither
 * moves a card nor shows an error. A repository watched since then shows as it is.
 */
export function heldBoard(now: Board, held: Board): Board {
  const before = new Map(held.repos.map((m) => [m.primary.path, m]));
  const heldPaths = new Set(held.watched);
  return {
    ...now,
    repos: now.repos.map((m) => {
      const h = before.get(m.primary.path);
      if (!h) return m;
      const { plugin: _, fetched: __, ...rest } = m;
      return { ...rest, ...(h.plugin !== undefined ? { plugin: h.plugin } : {}), ...(h.fetched !== undefined ? { fetched: h.fetched } : {}) };
    }),
    errors: [...now.errors.filter((e) => !heldPaths.has(e.path)), ...held.errors.filter((e) => now.watched.includes(e.path))],
  };
}

/** A card on the board, the same across readings: its working server's id and the card's. */
export const cardKey = (row: PlacedCard): string => `${row.machine.id}/${row.card.id}`;

/** The column of each card of `rows`. */
export const columnsOf = (rows: readonly PlacedCard[]): Map<string, BoardColumn> => new Map(rows.map((r) => [cardKey(r), r.card.column]));

/** The cards of `rows` whose column is not the one `before` had, with the column they were in. */
export function movedCards(before: ReadonlyMap<string, BoardColumn>, rows: readonly PlacedCard[]): Map<string, BoardColumn> {
  const moved = new Map<string, BoardColumn>();
  for (const r of rows) {
    const from = before.get(cardKey(r));
    if (from !== undefined && from !== r.card.column) moved.set(cardKey(r), from);
  }
  return moved;
}

/** The requests a new board plugin's panel offers, to put in the box. */
export const IDEAS = ["CI が落ちている PR のカードを「自分の番」に置く", "Draft の PR のカードを「自分の番」に置く", "PR のラベルで、カードを置く列を決める"];
