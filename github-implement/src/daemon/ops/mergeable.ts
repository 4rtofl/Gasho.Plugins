// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the operation "mergeable" (mergeable.rs) answers.

export type MergeMethod = "merge" | "squash" | "rebase";

/** What keeps a pull request from being merged now. */
export type MergeBlocker =
  | { kind: "draft" }
  | { kind: "conflict" }
  /** Required checks that failed, and those that have not finished. */
  | { kind: "checks"; failing: string[]; pending: string[] }
  | { kind: "review"; decision: "changes_requested" | "review_required" }
  /** The base branch requires the head to be up to date with it. */
  | { kind: "behind" }
  /** GitHub has not worked out yet whether it merges cleanly. */
  | { kind: "unknown" }
  /** A rule of the base branch that is none of the above (signed commits, resolved conversations, …). */
  | { kind: "rule" };

export interface PullMerge {
  /** The methods the repository allows, in GitHub's order. */
  methods: MergeMethod[];
  /** The one GitHub offers this login first (the last one it used). */
  preferred?: MergeMethod;
  /** False when the commits cannot be rebased onto the base (rebase is then not offered). */
  rebaseable: boolean;
  /** The repository deletes the head branch once a pull request is merged. */
  deletesBranch: boolean;
  /** The head branch, when it is in this repository and still there: what a merge can delete. */
  head?: string;
  /** The head commit as read: a merge only happens if the head is still this one. */
  headOid?: string;
  base?: string;
  /** The base branch merges through a merge queue: a merge puts the pull request in it, and deletes no branch. */
  queue: boolean;
  /** It is in the merge queue now. */
  queued: boolean;
  blockers: MergeBlocker[];
  /** Checks that did not pass but are not required: a merge is still allowed. */
  unstable: string[];
  auto: {
    /** The repository allows auto-merge. */
    allowed: boolean;
    canEnable: boolean;
    canDisable: boolean;
    on?: { method: MergeMethod; by?: string; at?: string };
  };
}
