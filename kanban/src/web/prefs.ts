// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// How this browser shows each column of the kanban: its width, detailed or one-line cards, and the order of the cards
// (moved here from lib/kanban-prefs.ts of 4rtofl/Gasho.Legacy#8). Kept in localStorage; a private window or blocked
// storage starts from the defaults and keeps changes for the page view.
import { useSyncExternalStore } from "react";
import { COLUMN_DEFAULTS, COLUMN_WIDTH, KANBAN_SORTS, type BoardColumn, type KanbanSort } from "../cards.ts";

const KEY = "gasho.plugin.kanban.columns";

export interface KanbanPrefs {
  widths: Partial<Record<BoardColumn, number>>;
  compact: Partial<Record<BoardColumn, boolean>>;
  sort: Partial<Record<BoardColumn, KanbanSort>>;
}

const COLUMNS = new Set<string>(Object.keys(COLUMN_DEFAULTS));
export const clampWidth = (w: number): number => Math.round(Math.min(COLUMN_WIDTH.max, Math.max(COLUMN_WIDTH.min, w)));

/** What was stored, without anything an older or broken value left in it. */
function parse(raw: string | null): KanbanPrefs {
  const out: KanbanPrefs = { widths: {}, compact: {}, sort: {} };
  let v: Partial<Record<keyof KanbanPrefs, Record<string, unknown>>>;
  try {
    v = JSON.parse(raw ?? "{}") as typeof v;
  } catch {
    return out;
  }
  if (typeof v !== "object" || v === null) return out;
  for (const [col, w] of Object.entries(v.widths ?? {})) if (COLUMNS.has(col) && typeof w === "number") out.widths[col as BoardColumn] = clampWidth(w);
  for (const [col, c] of Object.entries(v.compact ?? {})) if (COLUMNS.has(col) && typeof c === "boolean") out.compact[col as BoardColumn] = c;
  for (const [col, s] of Object.entries(v.sort ?? {})) {
    const { key, desc } = (s ?? {}) as { key?: unknown; desc?: unknown };
    if (COLUMNS.has(col) && typeof key === "string" && Object.hasOwn(KANBAN_SORTS, key) && typeof desc === "boolean") {
      out.sort[col as BoardColumn] = { key: key as KanbanSort["key"], desc };
    }
  }
  return out;
}

function read(): KanbanPrefs {
  try {
    return parse(localStorage.getItem(KEY));
  } catch {
    return parse(null);
  }
}

let prefs: KanbanPrefs | undefined;
const listeners = new Set<() => void>();
const current = (): KanbanPrefs => (prefs ??= read());

function update(next: KanbanPrefs): void {
  prefs = next;
  try {
    localStorage.setItem(KEY, JSON.stringify(next));
  } catch {
    // kept for this page view only
  }
  for (const l of listeners) l();
}

export function useKanbanPrefs(): KanbanPrefs {
  return useSyncExternalStore((l) => {
    listeners.add(l);
    return () => listeners.delete(l);
  }, current);
}

export const columnWidth = (p: KanbanPrefs, id: BoardColumn): number => p.widths[id] ?? COLUMN_DEFAULTS[id].width;
export const columnCompact = (p: KanbanPrefs, id: BoardColumn): boolean => p.compact[id] ?? COLUMN_DEFAULTS[id].compact;

/** `width` undefined goes back to the default width. */
export function setColumnWidth(id: BoardColumn, width: number | undefined): void {
  const widths = { ...current().widths };
  if (width === undefined) delete widths[id];
  else widths[id] = clampWidth(width);
  update({ ...current(), widths });
}

export function setColumnCompact(id: BoardColumn, compact: boolean): void {
  update({ ...current(), compact: { ...current().compact, [id]: compact } });
}

/** `sort` undefined goes back to the default order. */
export function setColumnSort(id: BoardColumn, sort: KanbanSort | undefined): void {
  const next = { ...current().sort };
  if (sort) next[id] = sort;
  else delete next[id];
  update({ ...current(), sort: next });
}
