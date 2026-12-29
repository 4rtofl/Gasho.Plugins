// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the operation "links" (links.rs) answers.
import type { CloseReason } from "../../types.ts";

export interface LinkedIssue {
  number: number;
  title: string;
  state: "open" | "closed";
  stateReason?: CloseReason;
  url: string;
  /** owner/name, when it is of another repository. */
  repo?: string;
  /** Linked by hand: it can be taken off (link-issue). */
  manual: boolean;
  /** Linked by the body or a commit ("Closes #12"): it comes off only by changing them. */
  keyword: boolean;
}

export interface LinkedPull {
  number: number;
  title: string;
  state: "open" | "closed" | "merged";
  draft?: boolean;
  url: string;
  repo?: string;
}

export interface ItemLinks {
  /** Pull requests: the issues it closes. */
  closes?: LinkedIssue[];
  /** Issues: the pull requests that close it, closed ones too. */
  closedBy?: LinkedPull[];
  /** Pull requests: the repository's open issues, the latest updated first, to link. */
  open?: { number: number; title: string }[];
}
