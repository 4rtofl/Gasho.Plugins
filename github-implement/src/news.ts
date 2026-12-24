// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// An item's news: the latest comment, review and finished check its screen showed while its tab was open (the marks), and
// what came after them, which the item's worktree tab counts.
// The daemon part keeps the marks and counts the news (src/daemon/news.rs, seen.rs).
import type { GitHubItemDetail } from "./types.ts";

/** The latest comment, review and finished check of an item that its screen showed (ISO 8601 each); absent: none. */
export interface SeenMarks {
  comment?: string;
  review?: string;
  check?: string;
}

/** What came after the marks. */
export interface ItemNews {
  comments: number;
  reviews: number;
  checks: number;
}

type Read = Pick<GitHubItemDetail, "comments" | "reviews" | "checksFinishedAt">;

const KEYS = ["comment", "review", "check"] as const;

const time = (s: string | undefined): number => Date.parse(s ?? "");

function latest(times: (string | undefined)[]): string | undefined {
  let best: string | undefined;
  for (const t of times) if (!Number.isNaN(time(t)) && (best === undefined || time(t) > time(best))) best = t;
  return best;
}

export function marksOf(item: Read): SeenMarks {
  const marks: SeenMarks = {
    comment: latest((item.comments ?? []).map((c) => c.createdAt)),
    review: latest((item.reviews ?? []).map((r) => r.submittedAt)),
    check: latest(item.checksFinishedAt ?? []),
  };
  for (const k of KEYS) if (marks[k] === undefined) delete marks[k];
  return marks;
}

export const newsCount = (n: ItemNews): number => n.comments + n.reviews + n.checks;
