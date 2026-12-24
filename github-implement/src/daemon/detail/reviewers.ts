// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The reviewers of a pull request, as detail.rs reads them.

export interface GitHubReviewer {
  /** A login, or a team as org/slug (what gh's --add-reviewer and --remove-reviewer take). */
  name: string;
  team?: true;
  /** requested: asked and not reviewed since. */
  state: "requested" | "approved" | "changes_requested" | "commented" | "dismissed";
}
