// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the operation "log" (log.rs) answers.

export interface LogLine {
  text: string;
  /** ##[error] and ##[warning] are GitHub's annotations; ##[group] starts a step ("Run npm test") or a part of it. */
  level?: "error" | "warning" | "group";
}

export interface JobLog {
  lines: LogLine[];
  /** Lines before these were left out. */
  cut: boolean;
}
