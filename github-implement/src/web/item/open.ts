// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Opening an issue or pull request in the screen of one (item/view.tsx), in the worktree on screen: the worktree's
// repository's by { kind, number }, the params of its tabs, and another repository's by { kind, ref: owner/name#number }.
// Gasho shows a worktree tab as chosen while the URL has every param of it, so another repository's number in `number`
// would show the worktree's tab of the same number as chosen.
import type { MouseEvent } from "react";
import { useNavigation, type Params, type WorktreeInfo } from "@gasho/plugin-sdk";
import type { GitHubKind } from "../../types.ts";
import { useItem } from "./context.tsx";

/** GitHub takes the names of owners and repositories in any case. */
export const sameRepo = (a: string, b: string): boolean => a.toLowerCase() === b.toLowerCase();

/** owner/name of the worktree's repository on GitHub. */
export const worktreeRepo = (worktree: Pick<WorktreeInfo, "github">): string | undefined => worktree.github && `${worktree.github.owner}/${worktree.github.name}`;

/** An issue or pull request to open. Without `kind` (a #number of a text), the screen shows it as the kind it is. */
export interface ItemAt {
  repo: string;
  kind?: GitHubKind;
  number: number;
}

/** The params of the screen of `to`, in a worktree of `own` (owner/name). */
export function itemParams(to: ItemAt, own: string | undefined): Params {
  const kind: Params = to.kind ? { kind: to.kind } : {};
  return own && sameRepo(to.repo, own) ? { ...kind, number: String(to.number) } : { ...kind, ref: `${to.repo}#${to.number}` };
}

/** The repository and number of the param `ref`, or undefined when it is not owner/name#number. */
export function refParam(ref: string): { repo: string; number: number } | undefined {
  const m = /^([A-Za-z0-9_.-]{1,100}\/[A-Za-z0-9_.-]{1,100})#(\d{1,9})$/.exec(ref);
  const number = m ? Number(m[2]) : NaN;
  return m?.[1] && !m[1].startsWith("-") && number >= 1 ? { repo: m[1], number } : undefined;
}

/**
 * The link to the screen of `to`, for the parts of an item's screen: a click opens it in the worktree's screen, and a
 * click with ⌘, Ctrl or Shift goes to `href` as the browser does with any link (a new tab or window).
 */
export function useOpenItem(): (to: ItemAt) => { href: string; onClick: (e: MouseEvent) => void } {
  const { worktree } = useItem();
  const nav = useNavigation();
  return (to) => {
    const params = itemParams(to, worktreeRepo(worktree));
    return {
      href: nav.worktreeHref("item", params),
      onClick: (e) => {
        if (e.metaKey || e.ctrlKey || e.shiftKey || e.button !== 0) return;
        e.preventDefault();
        nav.openWorktreeView("item", params);
      },
    };
  };
}
