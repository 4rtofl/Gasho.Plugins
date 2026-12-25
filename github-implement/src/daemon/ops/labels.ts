// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the operation "labels" (lists.rs) answers.

export interface FoundLabels {
  /** By name. */
  labels: { name: string; color?: string }[];
  /** GitHub found more than these. */
  more: boolean;
}
