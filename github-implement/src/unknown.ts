// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

/**
 * The daemon part's message for a change whose gh was stopped before it ended: GitHub may have made it. The screen
 * tells such a change from a failed one by this very text, as a message is all that a daemon part's error gives it: the
 * daemon part has the same one (WRITE_UNKNOWN of src/daemon/gh.rs).
 */
export const WRITE_UNKNOWN = "GitHub からの応答が遅く、途中で止めました。GitHub で行われたか分かりません。";
