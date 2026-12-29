// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the operation "stack" (stack.rs) answers.

/** A pull request of the stack. */
export interface StackPull {
  number: number;
  title: string;
  state: "open" | "closed" | "merged";
  draft?: boolean;
  url: string;
  head: string;
  base: string;
}

export interface PullStack {
  defaultBranch?: string;
  /** Where the parents start: the default branch, or a branch with no pull request of its own (or past the parents read). */
  root: { name: string; gone?: boolean };
  /** From the root's side: each one's head is the base of the next, and the last one's head is this one's base. */
  parents: StackPull[];
  /** The open pull requests whose base is this one's head. */
  children: StackPull[];
  /**
   * This one's base. gone: the branch was deleted. behindBy: the commits of the base its head does not have; absent for
   * a head in a fork, which the query cannot compare with (compare(headRef:) finds a branch of this repository).
   */
  base: { name: string; gone?: boolean; behindBy?: number };
  /** When the parent was merged: the branch its commits went into, where this one's base belongs now (when it is there). */
  mergedInto?: string;
}
