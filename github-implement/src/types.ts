// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What github-implement reads with gh and shows beside a worktree's sessions: the issue its branch is named after, the
// pull requests of its branch, and one of them with its conversation. The daemon part (src/daemon) makes them, the web
// part (src/web) shows them and asks the daemon part to change them on GitHub.
import type { GitHubRepo } from "@gasho/plugin-sdk";

export type { GitHubRepo };

/** An issue or a pull request. */
export type GitHubKind = "issues" | "pulls";

/** How an issue was closed: as done, as not planned, or as a duplicate of another. */
export type CloseReason = "completed" | "not_planned" | "duplicate";

/** An issue or pull request, as a worktree's tab names it. */
export interface ItemSummary {
  kind: GitHubKind;
  number: number;
  title: string;
  state: "open" | "closed" | "merged";
  /** Pull requests: still a draft. */
  draft?: boolean;
  /** Issues closed: how. */
  stateReason?: CloseReason;
  url: string;
}

/** A worktree's issues and pull requests, as gasho-daemon last read them. */
export interface WorktreeItems {
  /** The one the branch is named after (feat/17-… is #17); absent when the branch has no number or there is none. */
  named?: ItemSummary;
  /** The pull requests whose head is the branch, newest first. */
  pulls: ItemSummary[];
  /** When gh read them (ms since the epoch). */
  at: number;
  /** Why removing it without asking ("removeMergedMinutes") did not, as the working server keeps it. */
  notRemoved?: NotRemoved;
}

/** Why a merged worktree was not removed without asking, and when (ms since the epoch, the working server's clock). */
export interface NotRemoved {
  problem: string;
  at: number;
}

/**
 * A worktree shown in the last day whose branch's pull request is merged, at the pull request's head commit (the
 * operation "merged"): what the screen needs to remove it without asking once it is not used for "removeMergedMinutes".
 */
export interface MergedWorktree {
  /** Its top folder. */
  path: string;
  /** The folder of its repository's main worktree. */
  repoDir: string;
  branch: string;
  /** owner/name on GitHub. */
  repo: string;
  /** The merged pull request. */
  number: number;
  /** Its head commit, which the worktree has checked out: what counts as pushed. */
  head: string;
  /** When Gasho last showed the worktree (ms since the epoch, the working server's clock). */
  seenAt: number;
  notRemoved?: NotRemoved;
}

/** A repository's labels and the people its issues can be assigned to, for the pickers of an item's screen. */
export interface RepoMeta {
  labels: { name: string; color?: string }[];
  /** The repository may have more labels than these: the pickers find the rest by name (the operation "labels"). */
  labelsMore?: boolean;
  assignable: string[];
  /** The same of the people (the operation "assignable"). */
  assignableMore?: boolean;
  /** The login of gh on the working server. */
  me?: string;
}

/** A comment on an issue or pull request. Bodies are GitHub Markdown. */
export interface GitHubComment {
  author?: string;
  /** ISO 8601 */
  createdAt: string;
  body: string;
  url?: string;
  /** Hidden on GitHub (spam, off-topic, …); its body is not sent. */
  minimized?: boolean;
}

/** A review of a pull request. */
export interface GitHubReview {
  /** The node id: what the conversation finds its reactions by (ops/comments.ts). */
  id?: string;
  author?: string;
  /** ISO 8601 */
  submittedAt: string;
  state: "approved" | "changes_requested" | "commented" | "dismissed" | "pending";
  body: string;
}

/** A check or status of a pull request's latest commit (CI). */
export interface GitHubCheck {
  name: string;
  state: "success" | "failure" | "pending" | "skipped" | "neutral" | "cancelled";
  url?: string;
  /** A job of GitHub Actions: its workflow run and the job, whose log the screen reads and whose run it runs again. */
  run?: number;
  job?: number;
}

/** A commit of a pull request. */
export interface GitHubCommit {
  oid: string;
  /** The first line of its message. */
  headline: string;
  author?: string;
  /** ISO 8601 */
  committedAt: string;
}

/** A file a pull request changes (the operation "files"). */
export interface GitHubFile {
  path: string;
  /** GitHub's "copied" is added, and a change of only the file's mode is modified. */
  status: "added" | "modified" | "removed" | "renamed";
  /** renamed: the path it had. */
  previousPath?: string;
  additions: number;
  deletions: number;
  /** Its diff's id on the pull request's page of files: diff-<SHA-256 of the path>. */
  anchor: string;
}

/** A change of an issue or pull request, shown between its comments (GraphQL timelineItems). */
export interface GitHubEvent {
  type: "labeled" | "unlabeled" | "assigned" | "unassigned" | "closed" | "reopened" | "merged";
  /** ISO 8601 */
  at: string;
  actor?: string;
  /** labeled, unlabeled */
  label?: { name: string; color?: string };
  /** assigned, unassigned */
  assignee?: string;
  /** closed (issues): how. */
  stateReason?: CloseReason;
}

/** A milestone. */
export interface GitHubMilestone {
  number: number;
  title: string;
  /** ISO 8601 */
  dueOn?: string;
}

/** A reviewer of a pull request and where they stand. */
export interface GitHubReviewer {
  /** A login, or a team as org/slug (what gh's --add-reviewer and --remove-reviewer take). */
  name: string;
  team?: true;
  /** requested: asked and not reviewed since. */
  state: "requested" | "approved" | "changes_requested" | "commented" | "dismissed";
}

/** One issue or pull request with its text and conversation, as gasho-daemon read it with `gh`. */
export interface GitHubItemDetail {
  kind: GitHubKind;
  number: number;
  title: string;
  url: string;
  author?: string;
  /** ISO 8601 */
  createdAt: string;
  updatedAt: string;
  labels: { name: string; color?: string }[];
  state: "open" | "closed" | "merged";
  /** Issues closed: how. */
  stateReason?: CloseReason;
  closedAt?: string;
  mergedAt?: string;
  assignees: string[];
  body: string;
  /** Oldest first; when there are many or the read is too large, the latest ones (`commentsLeftOut` says how many older ones were left out). */
  comments?: GitHubComment[];
  commentsLeftOut?: number;
  /** Pull requests only. */
  draft?: boolean;
  head?: string;
  base?: string;
  review?: "approved" | "changes_requested" | "review_required";
  /** Oldest first; when the read is too large, the latest ones (`reviewsLeftOut` says how many older ones were left out). */
  reviews?: GitHubReview[];
  reviewsLeftOut?: number;
  additions?: number;
  deletions?: number;
  changedFiles?: number;
  checks?: GitHubCheck[];
  /** ISO 8601, one per check or status that has finished. */
  checksFinishedAt?: string[];
  commits?: GitHubCommit[];
  /** How many commits it has, read only when gh gave as many as it reads (100). */
  commitsTotal?: number;
  /** The SHA of the head commit as GitHub has it. */
  headOid?: string;
  reviewers?: GitHubReviewer[];
  /** Issues only. */
  pinned?: boolean;
  milestone?: GitHubMilestone;
}
