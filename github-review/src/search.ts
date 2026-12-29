// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The order of the search words of the review page, as GitHub's search reads them: the page puts the lists of several
// working servers in it. What the daemon part does with the words is in daemon/search.rs.

/** The words split as GitHub's search splits them: on spaces, but not inside double quotes (label:"good first issue"). */
export function splitWords(words: string): string[] {
  return words.match(/(?:[^\s"]+|"[^"]*"?)+/g) ?? [];
}

interface Qualifier {
  not: boolean;
  key: string;
  /** In lower case, without its quotes. */
  value: string;
}

function qualifier(token: string): Qualifier | undefined {
  const m = /^(-?)([A-Za-z-]+):(.+)$/.exec(token);
  return m ? { not: m[1] === "-", key: (m[2] ?? "").toLowerCase(), value: (m[3] ?? "").replace(/^"|"$/g, "").toLowerCase() } : undefined;
}

/** The order GitHub lists in, when the page can put lists from several searches in it too (by the time it gives). */
export interface Order {
  key: "createdAt" | "updatedAt";
  desc: boolean;
}

/** The order of `words` (the newest first without a sort:); undefined for one the page cannot follow (reactions…). */
export function orderOf(words: string): Order | undefined {
  const sort = splitWords(words)
    .map(qualifier)
    .find((q) => q && !q.not && q.key === "sort");
  if (!sort) return { key: "createdAt", desc: true };
  const m = /^(created|updated)(?:-(asc|desc))?$/.exec(sort.value);
  return m ? { key: m[1] === "updated" ? "updatedAt" : "createdAt", desc: m[2] !== "asc" } : undefined;
}

/**
 * Pull requests of several searches in the order of `words`; those from the same search keep their order, as do all
 * of them in an order the page cannot follow.
 */
export function inOrder<T extends { createdAt?: string; updatedAt?: string }>(prs: T[], words: string): T[] {
  const order = orderOf(words);
  if (!order) return prs;
  const at = (p: T): number => {
    const t = Date.parse(p[order.key] ?? "");
    return Number.isNaN(t) ? 0 : t;
  };
  return prs
    .map((p, i) => ({ p, i }))
    .sort((a, b) => (order.desc ? at(b.p) - at(a.p) : at(a.p) - at(b.p)) || a.i - b.i)
    .map((x) => x.p);
}
