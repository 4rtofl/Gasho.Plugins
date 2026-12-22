// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Runs the board plugins' `state` and `headings` (the daemon part's `place`): the web part sends the cards of the
// repositories that chose one, as it makes them from the board and the sessions of the moment, and gets where each
// goes, as JSON. It never gets the plugins' code.
import { PluginError } from "@gasho/plugin-sdk/daemon";
import type { Fetch, StateCard } from "../../plugins/types.ts";
import { placeCard, repoHeadings, type BoardPlugin } from "../cards.ts";
import type { PlaceAnswer, PlaceAsk } from "../places.ts";
import type { RepoMaterial } from "../types.ts";

/** A board plugin as this process runs it: what its index.ts exports, or why it cannot be used. */
export interface LoadedPlugin extends BoardPlugin {
  fetch?: Fetch;
}

export interface PlaceDeps {
  /** The board plugins of `version` of their folder, by name. */
  plugins: (version: string) => ReadonlyMap<string, LoadedPlugin>;
  /** The watched repository at `primary` as last read, with what `fetch` (the one of its board plugin `plugin`) gave. */
  repo: (primary: string, plugin: string, fetch: Fetch | undefined) => RepoMaterial | undefined;
}

const record = (v: unknown): Record<string, unknown> => (typeof v === "object" && v !== null ? (v as Record<string, unknown>) : {});

/** `params` as what the web part sends (PlaceAsk). */
function askOf(params: unknown): PlaceAsk {
  const { version, repos } = record(params);
  const card = (v: unknown) => typeof record(v).id === "string" && Array.isArray(record(v).sessions);
  const repo = (v: unknown) => {
    const { path, plugin, cards } = record(v);
    return typeof path === "string" && typeof plugin === "string" && Array.isArray(cards) && cards.every(card);
  };
  if (typeof version !== "string" || !Array.isArray(repos) || !repos.every(repo)) throw new PluginError("列を決めるカードの指定が正しくありません。");
  return { version, repos: repos as { path: string; plugin: string; cards: StateCard[] }[] };
}

/** Where the board plugins put the cards of `params` (a PlaceAsk), with the marks and instructions, and the headings. */
export function place(params: unknown, deps: PlaceDeps): PlaceAnswer {
  const { version, repos } = askOf(params);
  const plugins = deps.plugins(version);
  return {
    repos: repos.flatMap(({ path, plugin, cards }) => {
      const read = deps.repo(path, plugin, plugins.get(plugin)?.fetch);
      if (!read) return [];
      // A copy: what a plugin changes in it stays out of the board, and of what the next call gets.
      const m: RepoMaterial = { ...structuredClone(read), plugin };
      return [{ path, cards: cards.map((c) => ({ id: c.id, ...placeCard(c, plugin, plugins, m.fetched) })), ...repoHeadings(m, plugins) }];
    }),
  };
}
