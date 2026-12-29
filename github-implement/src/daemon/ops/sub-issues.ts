// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the operation "sub-issues" (sub_issues.rs) answers.
import type { CloseReason } from "../../types.ts";

/** An issue that is the parent or a sub-issue of another; a sub-issue may be in another repository. */
export interface IssueRef {
  /** owner/name */
  repo: string;
  number: number;
  title: string;
  state: "open" | "closed";
  stateReason?: CloseReason;
  url: string;
}

export interface SubIssues {
  parent?: IssueRef;
  /** In GitHub's order. */
  children: IssueRef[];
}
