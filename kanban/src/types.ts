// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the kanban's daemon part reads on a working server and sends to the web part: the repositories that can be
// watched, and the worktrees and my pull requests of the watched ones, with what their board plugins fetched. The web
// part turns them into cards with the sessions of the moment (src/cards.ts), so the daemon part never needs the sessions.
import type { FetchRepo } from "../plugins/types.ts";

export type { ClosedPr, OpenPr } from "../plugins/types.ts";

/** A repository that can be watched: one in the folders Gasho can start sessions in, by its primary checkout. */
export interface RepoOption {
  /** Its primary checkout. */
  path: string;
  /** OWNER/REPO on GitHub; absent when its origin is not on GitHub (it cannot be watched). */
  github?: string;
}

/** The pull request a review worktree (review-<REPO>-<number> or review-<number>, made by github-review) is for, whoever opened it. */
export interface ReviewPr {
  /** The review worktree. */
  path: string;
  number: number;
  title: string;
  url: string;
  state: "open" | "merged" | "closed";
  isDraft?: boolean;
  /** ISO 8601 */
  updatedAt?: string;
}

/** A watched repository as last read. Paths are real paths, to match the sessions' folders. */
export interface RepoMaterial extends FetchRepo {
  /** The review worktrees, with the pull request each is for. */
  reviews?: ReviewPr[];
  /** The board plugin chosen for it in "表示するリポジトリ" (a folder of the board plugins' folder). */
  plugin?: string;
  /** What that board plugin's `fetch` gave for it last (JSON); its `state` gets it. */
  fetched?: unknown;
}

/**
 * The card a Blocked record is for: a worktree's, or an open pull request's without a worktree (and then every card
 * that shows the pull request, should it get a worktree).
 */
export interface BlockTarget {
  /** The primary checkout of its repository, as the board has it (a real path). */
  primary: string;
  /** The worktree (a real path). */
  path?: string;
  /** The pull request, for a card without a worktree. */
  pr?: number;
}

/**
 * A card put in "Blocked" by hand, while it waits for someone's answer or decision. Kept in the kanban's folder of the
 * working server, so every browser shows it; gone once its pull request is merged or closed, or its worktree is gone.
 */
export interface BlockedRecord extends BlockTarget {
  /** Whom it waits for, and for what, as the person wrote it: may be empty. */
  note: string;
  /** When it was put there (ms since the epoch). */
  at: number;
}

/** What the daemon part read for the kanban. A repository that could not be read keeps its material as last read. */
export interface Board {
  /** The primary checkouts watched, as chosen. */
  watched: string[];
  /** The board plugin chosen for each of them that has one, by primary checkout. */
  plugins?: Record<string, string>;
  repos: RepoMaterial[];
  /** `repo` is OWNER/REPO, or the folder's name when it is not known. */
  errors: { path: string; repo: string; error: string }[];
  /** When a repository was last read (ms since the epoch). */
  updatedAt?: number;
  /** Reading the repositories now. */
  checking?: boolean;
  /** The board plugins' `fetch` waits until then (ms since the epoch): few of GitHub's GraphQL points are left. */
  fetchPausedUntil?: number;
  /** The version of the board plugins in the working server's folder (PluginSet.version): the web part loads them again when it changes. */
  pluginsVersion?: string;
  /** The cards put in "Blocked" by hand, of the repositories read. */
  blocked?: BlockedRecord[];
}

/** The longest note a Blocked card takes. */
export const BLOCKED_NOTE_MAX = 200;

/** Repositories one working server can watch. */
export const MAX_REPOS = 30;
