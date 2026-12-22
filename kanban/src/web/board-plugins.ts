// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What a working server's board plugins give for its board. The daemon part runs them (`place`): this asks it with the
// cards, whenever the board, the sessions the cards take or the plugins change, and keeps what it answered with the
// repositories it was asked for, so that the board changes once, when the cards have their places. One question at a
// time for a working server: what changed meanwhile is asked next, all at once.
import { useEffect, useMemo, useRef, useState } from "react";
import { useCall, usePluginState, type CallResult, type MachineInfo } from "@gasho/plugin-sdk";
import type { PluginProblem, PluginSet } from "../board-code.ts";
import { placementKey, type BoardPlugins } from "../cards.ts";
import { asksFor, placesOf, type PlaceAsk } from "../places.ts";
import type { Board, RepoMaterial } from "../types.ts";

/** What the board shows of a working server's board plugins. */
export interface ShownPlugins {
  /** The version of them it is from (PluginSet.version). */
  version: string;
  plugins: BoardPlugins;
  /** Those that cannot be used, and why. */
  problems: PluginProblem[];
  /** The repositories they were asked for, as the board had them then. */
  repos: RepoMaterial[];
}

const NONE: BoardPlugins = new Map();

/** Whether the daemon part is one from before `place`, which gave the plugins' code instead: they are not used then. */
export const outdated = (set: PluginSet | undefined): boolean => set !== undefined && set.places !== true;

/**
 * What the board plugins of `set` give for `board`, of a working server whose daemon part runs (`on`): what they gave
 * last while the daemon part is asked again, and undefined before it first answered. `error`: the last question failed;
 * the cards stay where they were.
 */
export function useBoardPlugins(machine: MachineInfo, on: boolean, set: PluginSet | undefined, board: Board | undefined): { shown?: ShownPlugins; error?: string } {
  const call = useCall();
  // Kept while Gasho's page is open, so that the board opens again with the cards where they were.
  const [answered, setAnswered] = usePluginState<ShownPlugins | undefined>(`shownPlugins.${machine.id}`, undefined);
  const [error, setError] = useState<string>();

  // Without a board plugin to run, there is nothing to ask.
  const plain = useMemo((): ShownPlugins | undefined => {
    if (!set || !board) return undefined;
    const { version, problems } = set;
    if (outdated(set)) return { version, plugins: NONE, problems, repos: board.repos.map(({ plugin: _, fetched: __, ...m }) => m) };
    return board.repos.some((m) => m.plugin !== undefined) ? undefined : { version, plugins: NONE, problems, repos: board.repos };
  }, [set, board]);
  const key = placementKey(machine);
  const question = useMemo(
    () => (on && set && board && !plain ? { asks: asksFor(machine, board, set.version), set, repos: board.repos } : undefined),
    [on, set, board, plain, key],
  );

  const next = useRef<{ asks: PlaceAsk[]; set: PluginSet; repos: RepoMaterial[] }>(undefined);
  const asking = useRef(false);
  const live = useRef(true);
  const ask = async () => {
    if (asking.current) return;
    asking.current = true;
    while (live.current && next.current) {
      const { asks, set, repos } = next.current;
      next.current = undefined;
      const answers: unknown[] = [];
      let failed: string | undefined;
      for (const params of asks) {
        const target = { machine: machine.id, method: "place", params };
        let r: CallResult<unknown> = await call(target);
        // The connection closed before the answer came: asked again on the new one.
        if (!r.ok && r.unknown) r = await call(target);
        if (!r.ok) {
          failed = r.error;
          break;
        }
        answers.push(r.data);
      }
      if (!live.current) break;
      setError(failed);
      setAnswered((before) => ({ version: set.version, plugins: placesOf(asks, answers, before?.plugins), problems: set.problems, repos }));
    }
    asking.current = false;
  };
  useEffect(() => {
    if (!question) return;
    next.current = question;
    void ask();
  }, [question]);
  useEffect(() => {
    if (!plain) return;
    next.current = undefined;
    setError(undefined);
    setAnswered(plain);
  }, [plain]);
  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);

  const shown = plain ?? answered;
  return { ...(shown ? { shown } : {}), ...(error !== undefined && !plain ? { error } : {}) };
}
