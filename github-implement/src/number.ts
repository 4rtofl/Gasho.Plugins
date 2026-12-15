// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The number of an issue or pull request in a branch's name, which both parts read, and as a person types it into a
// box of an item's screen.

/** The issue or pull request a branch is named after: feat/17-… and fix/17-… are #17. */
export function branchNumber(branch: string | undefined): number | undefined {
  const m = /^[a-z]+\/(\d+)-/.exec(branch ?? "");
  const n = m ? Number(m[1]) : NaN;
  return Number.isInteger(n) && n >= 1 && n <= 1e9 ? n : undefined;
}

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

