// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The number of an issue or pull request as a person types it into a box of an item's screen.

/**
 * "17", "#17", or a GitHub URL of an issue or pull request of `repo` (http:// too, which GitHub sends to https://);
 * full-width "１７" and "＃１７" as well.
 */
export function numberFrom(text: string, repo: string): number | undefined {
  const t = text.normalize("NFKC").trim();
  const m = /^#?(\d{1,9})$/.exec(t) ?? new RegExp(`^https?://github\\.com/${repo.replace(/[.]/g, "\\.")}/(?:issues|pull)/(\\d{1,9})(?:[/?#].*)?$`, "i").exec(t);
  const n = m ? Number(m[1]) : NaN;
  return Number.isInteger(n) && n >= 1 ? n : undefined;
}

