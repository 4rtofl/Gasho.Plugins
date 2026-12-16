// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The points of GitHub's hourly limit the settings screen says the background reads take (src/web/settings.tsx): the
// worktrees shown in the last hour every round, the others of the last day every 10 minutes.
import { describe, expect, it } from "vitest";
import { pointsPerHour, worktreesFor } from "../src/web/settings.tsx";

describe("pointsPerHour", () => {
  it("counts a worktree of the last hour as before, and one shown before that read every 10 minutes", () => {
    // Its tabs every 60 seconds (60) and the rest every 10 minutes (18).
    expect(pointsPerHour(1, 0, 60)).toBe(78);
    // All of it every 10 minutes: 6 × (1 + 3).
    expect(pointsPerHour(0, 1, 60)).toBe(24);
    expect(pointsPerHour(3, 23, 60)).toBe(786);
    expect(pointsPerHour(26, 0, 60)).toBe(2028);
  });

  it("reads the older worktrees every 10 minutes whatever the interval up to it, and every round past it", () => {
    for (const s of [30, 60, 120, 300, 600]) expect(pointsPerHour(0, 1, s)).toBe(24);
    expect(pointsPerHour(1, 0, 30)).toBe(138);
    expect(pointsPerHour(0, 1, 900)).toBe(pointsPerHour(1, 0, 900));
  });

  it("takes nothing when the background does not read", () => {
    expect(pointsPerHour(3, 23, 0)).toBe(0);
  });
});

it("worktreesFor tells how many fit in half of the limit, all of the last hour or all shown before it", () => {
  expect(worktreesFor(60)).toEqual({ recent: 32, older: 104 });
  expect(worktreesFor(600)).toEqual({ recent: 104, older: 104 });
});
