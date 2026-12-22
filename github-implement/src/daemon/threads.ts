// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// A pull request's threads of comments on lines of the code, as GitHub's Conversation tab shows them under the review
// whose comment starts them: the file and the line, the end of the diff the first comment was written on, and the
// first comment with its replies. The conversation's first page reads them with the reviews (ops/comments.ts).
import { clip, cut, httpsUrl, login, num, str } from "./gh.ts";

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

const THREADS = 100;
const THREAD_COMMENTS = 50;
/** Lines of the diff above a comment on one line, as GitHub shows them. */
export const DIFF_CONTEXT = 4;
/** A range longer than this shows its last lines only. */
const DIFF_MAX = 20;
const DIFF_LINE_MAX = 500;
/** What the threads may come to as JSON: past it the oldest are left out (the review still links to GitHub). */
export const THREADS_MAX_BYTES = 4 * 1024 * 1024;

/** The latest threads, each with its first comments, for the query of the conversation's first page. */
export function threadsQuery(avatar: string): string {
  const comment = `url body isMinimized createdAt author { login ${avatar} } pullRequestReview { id state }`;
  // The hunk of the first comment only: every comment of a thread has the same one, which may be hundreds of lines.
  return `reviewThreads(last: ${THREADS}) @include(if: $reviews) { nodes { isResolved isOutdated path line startLine originalLine originalStartLine diffSide startDiffSide hunk: comments(first: 1) { nodes { diffHunk } } comments(first: ${THREAD_COMMENTS}) { totalCount nodes { ${comment} } } } }`;
}

const HUNK_HEAD = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/;

/**
 * The end of a comment's diff hunk, which GitHub ends at the line commented on: the last DIFF_CONTEXT lines, or the
 * range from `start` (at most DIFF_MAX lines).
 */
export function diffTail(hunk: string, start?: { line: number; side: "LEFT" | "RIGHT" }): DiffLine[] {
  const [head, ...rest] = hunk.split("\n");
  const m = HUNK_HEAD.exec(head ?? "");
  if (!m) return [];
  let old = Number(m[1]);
  let now = Number(m[2]);
  const lines: DiffLine[] = [];
  rest.forEach((l, i) => {
    const text = cut(l.slice(1), DIFF_LINE_MAX);
    if (l.startsWith("+")) lines.push({ kind: "add", new: now++, text });
    else if (l.startsWith("-")) lines.push({ kind: "del", old: old++, text });
    // An empty line is an empty line of both sides that lost its space, unless it ends the hunk.
    else if (l.startsWith(" ") || (l === "" && i < rest.length - 1)) lines.push({ kind: "same", old: old++, new: now++, text });
    // "\ No newline at end of file" is no line.
  });
  const at = start ? lines.findIndex((l) => (start.side === "LEFT" ? l.old : l.new) === start.line) : -1;
  const from = Math.min(at >= 0 ? at : lines.length, lines.length - DIFF_CONTEXT);
  return lines.slice(Math.max(0, from, lines.length - DIFF_MAX));
}

const nodesOf = (v: unknown): unknown[] => {
  const nodes = (v as { nodes?: unknown } | null | undefined)?.nodes;
  return Array.isArray(nodes) ? nodes : [];
};

const bytes = (v: unknown): number => Buffer.byteLength(JSON.stringify(v));

/**
 * The threads of `threadsQuery`, by the review that shows each: the one of its first comment, or, when that review is
 * not among `reviews` (the ones read), the oldest of those that a comment of it is in. `see` takes each author, for the
 * pictures. The comments of gh's login's review not yet submitted are left out, as the review is not shown.
 */
export function threadsOf(raw: unknown, reviews: ReadonlySet<string>, see: (who: unknown) => void, max = THREADS_MAX_BYTES): Map<string, ReviewThreads> {
  const found = nodesOf(raw).flatMap((node) => {
    const t = (node ?? {}) as Record<string, unknown>;
    const path = str(t.path);
    if (!path) return [];
    const page = (t.comments ?? {}) as { totalCount?: unknown; nodes?: unknown };
    const read = nodesOf(page);
    const comments = read.flatMap((rawComment) => {
      const c = (rawComment ?? {}) as Record<string, unknown>;
      const review = (c.pullRequestReview ?? {}) as Record<string, unknown>;
      const url = httpsUrl(c.url);
      const createdAt = str(c.createdAt);
      if (!url || !createdAt || review.state === "PENDING") return [];
      see(c.author);
      const author = login(c.author);
      const minimized = c.isMinimized === true;
      const comment: LineComment = { url, ...(author ? { author } : {}), createdAt, body: minimized ? "" : clip(str(c.body) ?? ""), ...(minimized ? { minimized: true as const } : {}) };
      return [{ review: str(review.id), comment }];
    });
    const owner = comments.find((c) => c.review !== undefined && reviews.has(c.review))?.review;
    if (!owner) return [];
    const original = num(t.originalLine);
    const line = original ?? num(t.line);
    const startLine = original !== undefined ? num(t.originalStartLine) : num(t.startLine);
    const side = t.startDiffSide === "LEFT" ? "LEFT" : "RIGHT";
    const hunk = str((nodesOf(t.hunk)[0] as { diffHunk?: unknown } | undefined)?.diffHunk) ?? "";
    const thread: ReviewThread = {
      path,
      ...(line !== undefined ? { line } : {}),
      ...(startLine !== undefined && startLine !== line ? { startLine } : {}),
      ...(t.diffSide === "LEFT" ? { old: true as const } : {}),
      resolved: t.isResolved === true,
      outdated: t.isOutdated === true,
      diff: diffTail(hunk, startLine !== undefined ? { line: startLine, side } : undefined),
      comments: comments.map((c) => c.comment),
      more: Math.max(0, (num(page.totalCount) ?? 0) - read.length),
    };
    const replies = comments.flatMap((c) => (c.review !== undefined && c.review !== owner && reviews.has(c.review) ? [{ review: c.review, url: c.comment.url }] : []));
    return [{ owner, replies, thread }];
  });
  found.sort((a, b) => (a.thread.comments[0]?.createdAt ?? "").localeCompare(b.thread.comments[0]?.createdAt ?? ""));
  // Past `max`, the oldest are left out, with their replies.
  let over = bytes(found.map((f) => f.thread)) - max;
  while (over > 0 && found.length > 0) over -= bytes(found.shift()!.thread) + 1;
  const byReview = new Map<string, ReviewThreads>();
  const of = (review: string) => byReview.get(review) ?? byReview.set(review, { threads: [], replies: [] }).get(review)!;
  for (const { owner, replies, thread } of found) {
    of(owner).threads.push(thread);
    for (const r of replies) of(r.review).replies.push({ path: thread.path, url: r.url, review: owner });
  }
  return byReview;
}
