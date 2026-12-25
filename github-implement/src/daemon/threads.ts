// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// A pull request's threads of comments on lines of the code, as threads.rs reads them.

/** A line of a diff, with its numbers on the sides it is on. */
export interface DiffLine {
  kind: "add" | "del" | "same";
  old?: number;
  new?: number;
  text: string;
}

export interface LineComment {
  url: string;
  author?: string;
  /** ISO 8601 */
  createdAt: string;
  /** Empty when hidden on GitHub. */
  body: string;
  minimized?: true;
}

export interface ReviewThread {
  path: string;
  /**
   * The line the first comment was written on, as the diff numbers it (GitHub's line now may be another, and an outdated
   * thread has none); none for a comment on the whole file.
   */
  line?: number;
  /** The first line of a range of lines. */
  startLine?: number;
  /** On the lines the diff takes away: the numbers are the old file's. */
  old?: true;
  resolved: boolean;
  outdated: boolean;
  /** The end of the diff the first comment was written on, down to its line. */
  diff: DiffLine[];
  /** The first comment and its replies, oldest first. */
  comments: LineComment[];
  /** Replies past those read, which GitHub has. */
  more: number;
}

/** A comment of a review in a thread that another review shows. */
export interface ThreadReply {
  /** The thread's file. */
  path: string;
  /** The comment on GitHub. */
  url: string;
  /** The review the thread is under. */
  review: string;
}

/** What a review of the conversation shows of the threads. */
export interface ReviewThreads {
  /** Those its comments start, oldest first. */
  threads: ReviewThread[];
  /** Its comments in threads under other reviews, one per comment. */
  replies: ThreadReply[];
}
