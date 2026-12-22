// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the web part asks the daemon part's `place` with, and what it takes of the answer. The board plugins run in the
// daemon part only (src/daemon/place.ts): the web part sends the cards of the repositories that chose one, and gets
// JSON with where each card goes, its marks and instructions, and the headings above the board. It takes of that only
// what has the right form: a column of the board, and texts up to a length; anything else is dropped. No React here, so
// that the tests run it as it is.
import type { MachineInfo } from "@gasho/plugin-sdk";
import { KANBAN_COLUMNS, sessionsByPath, stateCardsOf, unplaced, type BoardPlugins, type Given, type Placed, type ShownHeadings } from "./cards.ts";
import type { BoardHeading, CardAction, CardMark, StateCard } from "../plugins/types.ts";
import type { Board } from "./types.ts";

/** What `place` gets: the cards to place, by their repository and the board plugin the board shows for it. */
export interface PlaceAsk {
  /** The version of the board plugins to run (PluginSet.version): an earlier one while the board keeps it (heldBoard). */
  version: string;
  /** `path`: the repository's primary checkout, a real path as the board has it. */
  repos: { path: string; plugin: string; cards: StateCard[] }[];
}

/** What `place` answers. A repository that is not watched any more is left out. */
export interface PlaceAnswer {
  repos: ({ path: string; cards: ({ id: string } & Placed)[] } & Partial<ShownHeadings>)[];
}

/** The longest JSON of one PlaceAsk: Gasho takes params up to 64 KB, and a board with more cards asks in several. */
const ASK_MAX = 60_000;
/** The longest text shown on a card, on its menu or in a heading. */
const LINE_MAX = 2_000;
/** The longest detail, error and instruction: a session takes no message longer than this. */
const TEXT_MAX = 20_000;

/** What to ask for `board`: the cards of its repositories with a board plugin, with the sessions as they are now. */
export function asksFor(machine: MachineInfo, board: Board, version: string): PlaceAsk[] {
  const byPath = sessionsByPath(machine, board);
  const asks: PlaceAsk[] = [];
  let size = ASK_MAX;
  for (const m of board.repos) {
    if (m.plugin === undefined) continue;
    const repo = { path: m.primary.path, plugin: m.plugin };
    const head = JSON.stringify({ version, repos: [{ ...repo, cards: [] }] }).length;
    let cards: StateCard[] | undefined;
    // `undefined`: the repository itself, which is asked for without cards too, for its headings.
    for (const card of [undefined, ...stateCardsOf(m, byPath)]) {
      const more = (card ? JSON.stringify(card).length + 1 : 0) + (cards ? 0 : head);
      if (size + more > ASK_MAX) {
        asks.push({ version, repos: [] });
        size = 0;
        cards = undefined;
      }
      if (!cards) {
        cards = [];
        asks.at(-1)?.repos.push({ ...repo, cards });
        size += head;
      }
      if (card) {
        cards.push(card);
        size += JSON.stringify(card).length + 1;
      }
    }
  }
  return asks;
}

const record = (v: unknown): Record<string, unknown> => (typeof v === "object" && v !== null ? (v as Record<string, unknown>) : {});
const list = (v: unknown): Record<string, unknown>[] => (Array.isArray(v) ? v.map(record) : []);
const text = (v: unknown, max: number): string | undefined => (typeof v === "string" && v.trim() !== "" && v.length <= max ? v : undefined);

function markOf(v: Record<string, unknown>): CardMark[] {
  const [said, detail] = [text(v.text, LINE_MAX), text(v.detail, TEXT_MAX)];
  return said === undefined ? [] : [{ text: said, ...(detail !== undefined ? { detail } : {}), ...(v.active === true ? { active: true } : {}) }];
}

function actionOf(v: Record<string, unknown>): CardAction[] {
  const [label, said] = [text(v.label, LINE_MAX), text(v.text, TEXT_MAX)];
  return label === undefined || said === undefined ? [] : [{ label, text: said }];
}

function headingOf(v: Record<string, unknown>): BoardHeading[] {
  const [label, said, detail] = [text(v.label, LINE_MAX), text(v.text, LINE_MAX), text(v.detail, TEXT_MAX)];
  if (label === undefined) return [];
  return [
    {
      label,
      ...(said !== undefined ? { text: said } : {}),
      ...(typeof v.at === "number" && Number.isFinite(v.at) ? { at: v.at } : {}),
      ...(v.active === true ? { active: true } : {}),
      ...(detail !== undefined ? { detail } : {}),
    },
  ];
}

/** Where the answer puts a card, or undefined when it names no column a board plugin can put cards in. */
function placedOf(v: Record<string, unknown>): Placed | undefined {
  const column = KANBAN_COLUMNS.find((c) => c.id === v.column)?.id;
  if (column === undefined) return undefined;
  const reason = record(v.reason);
  const [why, error] = [text(reason.text, LINE_MAX), text(reason.error, TEXT_MAX)];
  const [marks, actions] = [list(v.marks).flatMap(markOf), list(v.actions).flatMap(actionOf)];
  return {
    column,
    ...(why !== undefined ? { reason: { text: why, ...(error !== undefined ? { error } : {}) } } : {}),
    ...(marks.length > 0 ? { marks } : {}),
    ...(actions.length > 0 ? { actions } : {}),
  };
}

function headingsOf(v: Record<string, unknown>): ShownHeadings | undefined {
  const error = text(v.error, TEXT_MAX);
  if (error !== undefined) return { headings: [], error };
  return Array.isArray(v.headings) ? { headings: list(v.headings).flatMap(headingOf) } : undefined;
}

/**
 * The board plugins as the web part has them, from what `place` answered to each of `asks` (undefined: it did not):
 * every card asked for has a place, "mine" with the reason when its answer cannot be used. A repository that got no
 * answer keeps what `before` had for its cards.
 */
export function placesOf(asks: readonly PlaceAsk[], answers: readonly unknown[], before?: BoardPlugins): BoardPlugins {
  const cards = new Map<string, Placed>();
  const headings = new Map<string, ShownHeadings>();
  const given: Given = { cards, headings };
  const plugins = new Map<string, { given: Given }>();
  asks.forEach((ask, i) => {
    const repos = list(record(answers[i]).repos);
    for (const { path, plugin, cards: asked } of ask.repos) {
      plugins.set(plugin, { given });
      const answer = repos.find((r) => r.path === path);
      const was = before?.get(plugin)?.given;
      const places = new Map(list(answer?.cards).map((c) => [c.id, c]));
      for (const { id } of asked) {
        const place = answer ? placedOf(record(places.get(id))) : was?.cards.get(id);
        cards.set(id, place ?? unplaced(plugin, "working server の答えを使えませんでした。"));
      }
      const shown = answer ? headingsOf(answer) : was?.headings.get(path);
      if (shown) headings.set(path, shown);
    }
  });
  return plugins;
}
