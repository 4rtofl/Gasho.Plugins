// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The milestone of an item, as detail.rs reads it.

export interface GitHubMilestone {
  number: number;
  title: string;
  /** ISO 8601 */
  dueOn?: string;
}
