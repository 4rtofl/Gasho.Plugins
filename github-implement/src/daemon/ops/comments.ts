// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the operation "comments" (comments.rs) answers.
import type { ReviewThreads } from "../threads.ts";

/** GitHub's reactions, in the order GitHub shows them. */
export type ReactionContent = "THUMBS_UP" | "THUMBS_DOWN" | "LAUGH" | "HOORAY" | "CONFUSED" | "HEART" | "ROCKET" | "EYES";

/** A reaction someone gave: how many gave it, the first of them, and whether gh's login is one of them. */
export interface Reaction {
  content: ReactionContent;
  count: number;
  /** Logins, at most 10. */
  users: string[];
  mine: boolean;
}

export interface CommentMeta {
  /** As GitHubComment's url: what the screen finds the comment by. */
  url: string;
  /** The node id the changes name it by. */
  id: string;
  bot: boolean;
  /** gh's login wrote it, and GitHub lets it change or delete it now (not when the conversation is locked, …). */
  editable: boolean;
  deletable: boolean;
  reactions: Reaction[];
}

export interface ReviewMeta extends ReviewThreads {
  /** As GitHubReview's id. */
  id: string;
  reactions: Reaction[];
  /** Its comments on lines of the code, also those of threads not read. */
  lineComments: number;
  url?: string;
}

export interface ConversationMeta {
  /** The issue's or pull request's node id: what the body's reactions are given to. */
  id: string;
  /** The body's reactions. */
  reactions: Reaction[];
  /** Oldest first. */
  comments: CommentMeta[];
  /** A pull request's latest reviews; none for an issue. */
  reviews: ReviewMeta[];
  /**
   * The pictures of the people the item's screen names, by login (a team's by org/slug): its author, its assignees, the
   * reviewers asked, and the authors of the comments and reviews read. GitHub serves them to anyone, also those of a
   * private repository's people, so the screen loads them itself.
   */
  avatars: Record<string, string>;
}
