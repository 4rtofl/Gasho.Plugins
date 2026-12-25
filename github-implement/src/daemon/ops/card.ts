// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the operation "card" (card.rs) answers.
import type { ItemSummary } from "../../types.ts";

export interface ItemCard extends ItemSummary {
  /** ISO 8601 */
  createdAt: string;
  /** The start of the body as plain text on one line; "" when it has none. */
  excerpt: string;
  labels: { name: string; color?: string }[];
  /** How gh's login is related to it: an assignee, its author, or the author of one of its latest 100 comments. */
  assigned: boolean;
  authored: boolean;
  commented: boolean;
}
