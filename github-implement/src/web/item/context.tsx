// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What every part of one item's screen shares (useItem): the item as last read, where it is, the clock, and running a
// change. A change is one operation of the daemon part; when it is done, a toast says so (an Undo Toast when it can be
// put back), and the item, the worktree's tabs and what the parts read themselves (useAfterChange) are read again. What
// is typed on the screen (useDraft) stays for its number while the page is open.
import { createContext, useContext, useEffect, useRef, useState } from "react";
import { useNavigation, usePluginState, type MachineInfo, type Params, type WorktreeInfo } from "@gasho/plugin-sdk";
import type { GitHubItemDetail, GitHubKind } from "../../types.ts";
import { useWriteOp } from "../daemon.ts";
import { withDraft, type Drafts } from "../ui/input.ts";
import { useToast } from "../ui/toast.tsx";

export interface Where {
  repo: string;
  kind: GitHubKind;
  number: number;
}

export interface Change {
  /** Which button shows that it runs (busy). */
  id: string;
  /** The operation of src/daemon/ops, and its parameters besides `where`. */
  op: string;
  params: Record<string, unknown>;
  /** For Gasho's operation log: what it does ("#17 の担当から octocat を外す"). */
  summary: string;
  /** The toast once it is done ("担当から octocat を外しました"). */
  done: string;
  /** The change that puts it back, offered on an Undo Toast. */
  undo?: { op: string; params: Record<string, unknown>; summary: string };
}

export interface ItemScope {
  machine: string;
  /** The working server as Gasho knows it now (online, its sessions). */
  machineInfo: MachineInfo;
  /** The worktree the screen is open in. */
  worktree: WorktreeInfo;
  /** The screen's URL's, as Gasho gave them. */
  params: Params;
  where: Where;
  item: GitHubItemDetail;
  now: number;
  /** The id of the change that runs, if one does. One runs at a time. */
  busy?: string;
  run(change: Change): Promise<boolean>;
  /** Grows after every change and every reload. */
  revision: number;
  /** Reads the item, the tabs and every part again from GitHub (the reload button). */
  reload(): void;
}

const ItemContext = createContext<ItemScope | undefined>(undefined);

export const ItemProvider = ItemContext.Provider;

export function useItem(): ItemScope {
  const scope = useContext(ItemContext);
  if (!scope) throw new Error("useItem is for the parts of an item's screen");
  return scope;
}

/**
 * The tab of the screen that shows, of `ids`: the URL's first, so that reloading the page and the browser's back show
 * the tab it was; else the one shown last when the screen opened, as the item's worktree tab has no tab in its URL.
 * That one stays while the screen is open, so that going back to the URL without a tab shows it again: Gasho keeps the
 * screen while only its params change, and pressing the worktree tab again shows it too. Choosing one puts it in the
 * URL, beside the params of the worktree tab, as Gasho shows that tab as chosen while the URL has them all.
 */
export function useChosenTab(ids: string[]): [string | undefined, (id: string) => void] {
  const { where, params } = useItem();
  const nav = useNavigation();
  const [shownLast, remember] = usePluginState<string>(`tab:${where.repo}#${where.number}`, ids[0] ?? "");
  // The screen is made anew for every number (view.tsx), and both parts that use this are made with it.
  const opened = useRef(shownLast);
  const chosen = [params.tab, opened.current].find((id): id is string => id !== undefined && ids.includes(id)) ?? ids[0];
  // Not on remember, which is made anew on every drawing.
  useEffect(() => {
    if (chosen) remember(chosen);
  }, [chosen]);
  const choose = (id: string) => nav.openWorktreeView("item", { ...params, tab: id });
  return [chosen, choose];
}

/** Calls `reload` after every change made on the screen and every press of its reload button, for what a part reads itself. */
export function useAfterChange(reload: () => void): void {
  const { revision } = useItem();
  const first = useRef(revision);
  const latest = useRef(reload);
  latest.current = reload;
  useEffect(() => {
    if (revision !== first.current) latest.current();
  }, [revision]);
}

const draftsKey = (machine: string, worktree: WorktreeInfo) => `drafts:${machine}:${worktree.path}`;
// With the repository: the worktree's screen shows other repositories' numbers too (open.ts).
const draftsAt = (where: Where) => `${where.repo.toLowerCase()}/${where.kind}#${where.number}`;

/**
 * A draft of the screen of this number (a title, a comment, …), or undefined when none is being written. Gasho keeps it
 * while the page is open, so it stays when another tab of the screen (whose content is made anew), a session's tab or
 * another number (a link of the screen opens it in the same screen) is shown and then this one again.
 */
export function useDraft<T>(name: string): [T | undefined, (next: T | undefined | ((prev: T | undefined) => T | undefined)) => void] {
  const { machine, worktree, where } = useItem();
  const at = draftsAt(where);
  const [drafts, setDrafts] = usePluginState<Drafts | undefined>(draftsKey(machine, worktree), undefined);
  const value = drafts?.[at]?.[name] as T | undefined;
  const set = (next: T | undefined | ((prev: T | undefined) => T | undefined)) => setDrafts((d) => withDraft(d, at, name, next));
  return [value, set];
}

/**
 * What a part keeps for this number while the page is open, in whichever worktree it is shown, as `busy` is: the state
 * of a change that must not be sent twice. A part that went away with its screen can still set it.
 */
export function useKept<T>(name: string): [T | undefined, (next: T | undefined | ((prev: T | undefined) => T | undefined)) => void] {
  const { machine, where } = useItem();
  return usePluginState<T | undefined>(`${name}:${machine}:${draftsAt(where)}`, undefined);
}

/** Runs the changes of one item's screen; `after` reads the item and the tabs again. `changed` reads everything again. */
export function useChanges(machine: string, where: Where | undefined, after: () => void) {
  const write = useWriteOp();
  const toast = useToast();
  // Kept like the drafts: the screen made anew (another tab chosen and this one again) shows the change still running,
  // and what was sent, still in its box, cannot be sent again meanwhile.
  const [busy, setBusy] = usePluginState<string | undefined>(`busy:${machine}:${where ? draftsAt(where) : ""}`, undefined);
  const [revision, setRevision] = useState(0);
  const changed = () => {
    after();
    setRevision((r) => r + 1);
  };
  const run = async (c: Change): Promise<boolean> => {
    if (!where) return false;
    setBusy(c.id);
    const res = await write(machine, c.op, { ...where, ...c.params }, c.summary);
    setBusy(undefined);
    changed();
    if (!res.ok) {
      toast({ title: `「${c.summary}」ができませんでした`, description: res.error, tone: "error" });
      return false;
    }
    const undo = c.undo;
    toast({
      title: c.done,
      ...(undo && {
        undo: async () => {
          const back = await write(machine, undo.op, { ...where, ...undo.params }, `${undo.summary}（取り消し）`);
          changed();
          return back.ok ? undefined : back.error;
        },
      }),
    });
    return true;
  };
  return { busy, revision, run, changed };
}
