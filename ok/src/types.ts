// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

/** What the daemon part's predict answers. */
export interface Prediction {
  /** The prompts, the likeliest first. Empty when nothing came. */
  prompts: string[];
}

/** What the daemon part's history and clearHistory answer: the examples kept on the working server. */
export interface HistoryInfo {
  count: number;
  /** The most kept: a newer one removes the oldest. */
  max: number;
}
