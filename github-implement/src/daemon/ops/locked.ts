// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the operation "locked" (lock.rs) answers.
import type { LockReason } from "./lock.ts";

export interface LockState {
  locked: boolean;
  reason?: LockReason;
}
