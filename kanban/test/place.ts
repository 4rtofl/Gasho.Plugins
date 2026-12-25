// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The daemon part's `place` (src/daemon/place.rs), for the tests of the board: board plugins that are functions of the
// test put the cards, by the same rules (src/cards.ts).
import type { StateCard } from "../plugins/types.ts";
import { placeCard, repoHeadings, type BoardPlugin, type BoardPlugins } from "../src/cards.ts";
import type { PlaceAnswer, PlaceAsk } from "../src/places.ts";
import type { RepoMaterial } from "../src/types.ts";

/** Where the plugins of each version of their folder put the cards of `ask`, of the repositories `repos`. */
export function place(ask: PlaceAsk, versions: Record<string, Record<string, BoardPlugin>>, repos: RepoMaterial[]): PlaceAnswer {
  const plugins: BoardPlugins = new Map(Object.entries(versions[ask.version] ?? {}));
  return {
    repos: ask.repos.flatMap(({ path, plugin, cards }) => {
      const read = repos.find((m) => m.primary.path === path);
      if (!read) return [];
      const m = { ...read, plugin };
      return [{ path, cards: cards.map((c: StateCard) => ({ id: c.id, ...placeCard(c, plugin, plugins, m.fetched) })), ...repoHeadings(m, plugins) }];
    }),
  };
}
