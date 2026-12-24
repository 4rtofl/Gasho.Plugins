// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the samples of test/samples/ are recorded from (npm run samples -- git; test/samples.ts).
import { execError } from "../../test/daemon.ts";
import type { Scene } from "../../test/samples.ts";

const session = { cwd: "/w/app", github: { owner: "o", name: "app" }, gitBranch: "main", repos: [{ path: "lib", github: { owner: "o", name: "lib" } }] };

export default [
  {
    name: "list-issues",
    about: "The open issues, with what is odd in gh's answer left out; those of a repository inside the folder, read again.",
    session,
    run: () =>
      JSON.stringify([
        {
          number: 12,
          title: "ブランチグラフが崩れる",
          url: "https://github.com/o/app/issues/12",
          author: { login: "ama", is_bot: false },
          createdAt: "2026-11-01T10:00:00Z",
          updatedAt: "2026-11-02T10:00:00Z",
          labels: [{ id: "x", name: "bug", color: "d73a4a" }, { name: "odd", color: "red;" }, null],
        },
        { number: 13, title: "no url" },
        { number: 14, title: "elsewhere", url: "https://example.com/14" },
        { number: 15, title: "plain", url: "https://github.com/o/app/issues/15", author: null, labels: null },
      ]),
    calls: [
      { method: "list", params: { kind: "issues" } },
      { method: "list", params: { kind: "issues", repo: "lib", fresh: true } },
    ],
  },
  {
    name: "list-pulls",
    about: "The open pull requests: a draft, its branches and the review's state.",
    session,
    run: () =>
      JSON.stringify([
        {
          number: 20,
          title: "Use REST",
          url: "https://github.com/o/app/pull/20",
          author: { login: "kyota" },
          createdAt: "2026-11-01T10:00:00Z",
          updatedAt: "2026-11-02T10:00:00Z",
          labels: [],
          isDraft: true,
          headRefName: "feat/x",
          baseRefName: "main",
          reviewDecision: "CHANGES_REQUESTED",
        },
      ]),
    calls: [{ method: "list", params: { kind: "pulls" } }],
  },
  {
    name: "list-refused",
    about: "Why there is no list: params that are not right, no session, no such repository, issues turned off, gh not logged in, not there and too slow.",
    session,
    run: () => execError({ stderr: "the 'o/app' repository has disabled issues\n" }),
    calls: [
      { method: "list", params: { kind: "x" } },
      { method: "list", params: { kind: "issues" }, session: null },
      { method: "list", params: { kind: "issues", repo: "none" } },
      { method: "list", params: { kind: "issues" } },
      { method: "list", params: { kind: "pulls" }, run: () => execError({ code: 4, stderr: "To get started with GitHub CLI, please run:  gh auth login\n" }) },
      { method: "list", params: { kind: "pulls" }, run: () => execError({ code: "ENOENT" }) },
      { method: "list", params: { kind: "pulls" }, run: () => execError({ killed: true }) },
    ],
  },
] satisfies Scene[];
