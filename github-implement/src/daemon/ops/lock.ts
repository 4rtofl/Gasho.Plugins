// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Why a conversation is locked, as the operation "lock" (change.rs) takes it.

export type LockReason = "off_topic" | "too_heated" | "resolved" | "spam";
