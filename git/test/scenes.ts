// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the samples of test/samples/ are recorded from (npm run samples -- git; test/samples.ts).
import { execError } from "../../test/daemon.ts";
import type { Scene } from "../../test/samples.ts";

/** An issue or a pull request as gh lists and shows it, with `over` on top. */
const made = (kind: "issues" | "pull", number: number, over: Record<string, unknown> = {}) => ({
  number,
  title: "t",
  url: `https://github.com/o/app/${kind}/${number}`,
  state: "OPEN",
  createdAt: "2026-11-01T10:00:00Z",
  updatedAt: "2026-11-02T10:00:00Z",
  ...over,
});
const answers = (v: unknown) => () => JSON.stringify(v);
const fails = (o: Parameters<typeof execError>[0]) => () => execError(o);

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
  {
    name: "list-odd",
    about: "Pull requests with every state of review, and what is odd in them; the fields of a pull request are not in the list of issues; an answer that is no list; more than are sent.",
    session,
    calls: [
      ...(["pulls", "issues"] as const).map((kind) => ({
        method: "list",
        params: { kind },
        run: answers([
          made("pull", 12, { author: { login: "ama" }, labels: [{ name: "bug", color: "D73A4A" }, { name: "odd", color: "red;" }, { name: "" }, { color: "d73a4a" }, null], isDraft: true, headRefName: "fix/graph", baseRefName: "main", reviewDecision: "CHANGES_REQUESTED" }),
          { number: 13, title: "no url" },
          { number: 14, title: "elsewhere", url: "javascript:alert(1)" },
          { number: 15, title: "plain", url: "https://github.com/o/app/issues/15", author: null, labels: null, reviewDecision: "" },
          { number: "16", title: "number as text", url: "https://github.com/o/app/pull/16" },
          { number: 17, title: null, url: "https://github.com/o/app/pull/17" },
          made("pull", 18, { author: { login: "" }, createdAt: 5, updatedAt: null, isDraft: "true", headRefName: "", baseRefName: 3, reviewDecision: "APPROVED" }),
          made("pull", 19, { author: "ama", isDraft: false, reviewDecision: "REVIEW_REQUIRED" }),
          made("pull", 20, { reviewDecision: "approved" }),
          null,
          "text",
          21,
          [made("pull", 22)],
        ]),
      })),
      { method: "list", params: { kind: "issues" }, run: () => "{}" },
      { method: "list", params: { kind: "issues" }, run: () => "null" },
      { method: "list", params: { kind: "issues" }, run: () => "[]" },
      { method: "list", params: { kind: "issues" }, run: answers(Array.from({ length: 50 }, (_, i) => made("issues", i + 1))) },
      { method: "list", params: { kind: "issues" }, run: answers(Array.from({ length: 51 }, (_, i) => made("issues", i + 1))) },
      // One of the 51 is left out: 50 are not more than are sent.
      { method: "list", params: { kind: "issues" }, run: answers([{ number: 0 }, ...Array.from({ length: 50 }, (_, i) => made("issues", i + 1))]) },
    ],
  },
  {
    name: "list-repo",
    about: "The repository inside the session's folder that `repo` names, and what is no such repository; a session whose folder is not of GitHub.",
    session: { cwd: "/w", repos: [{ path: "app", github: { owner: "o", name: "app" }, branch: "main" }, { path: "a/b", github: { owner: "o", name: "lib" } }, { path: "local" }] },
    run: () => "[]",
    calls: [
      { method: "list", params: { kind: "issues", repo: "app" } },
      { method: "list", params: { kind: "pulls", repo: "a/b", fresh: true } },
      { method: "item", params: { kind: "issues", number: 3, repo: "a/b" }, run: answers(made("issues", 3)) },
      { method: "list", params: { kind: "issues", repo: "local" } },
      { method: "list", params: { kind: "issues", repo: "none" } },
      { method: "item", params: { kind: "issues", number: 3, repo: "../app" } },
      { method: "list", params: { kind: "issues", repo: "APP" } },
      { method: "list", params: { kind: "issues", repo: "" } },
      { method: "list", params: { kind: "issues" } },
      { method: "list", params: { kind: "issues", repo: null } },
      { method: "list", params: { kind: "issues", repo: 1 } },
      { method: "list", params: { kind: "issues", repo: "x".repeat(501) } },
      { method: "list", params: { kind: "issues", repo: "x".repeat(500) } },
      // 251 emoji: 502 characters.
      { method: "list", params: { kind: "issues", repo: "👍".repeat(251) } },
      { method: "list", params: { kind: "issues", repo: "" }, session },
      { method: "list", params: { repo: 1 } },
      { method: "list", params: { kind: "issues", repo: 1 }, session: null },
      { method: "list", params: null },
      { method: "list", params: ["issues"] },
      { method: "list", params: "issues" },
      ...[0, "", false, null, "0", 1, {}, []].map((fresh) => ({ method: "list", params: { kind: "issues", fresh }, session })),
    ],
  },
  {
    name: "failures",
    about: "The words for each failure of gh: its login, a repository or a number that is not there, one in a repository named after authentication, its output or its time, and any other by its first line.",
    session: { ...session, github: { owner: "o", name: "authentication-app" } },
    calls: [
      ...[
        { stderr: "HTTP 502: Bad Gateway (https://api.github.com/graphql)\n" },
        { stderr: "GraphQL: Could not resolve to a Repository with the name 'o/authentication-app'. (repository)\n" },
        { stderr: "error: authentication required\n" },
        { code: 4, stderr: "To get started with GitHub CLI, please run:  gh auth login\nAlternatively, populate the GH_TOKEN environment variable with a GitHub API authentication token.\n" },
        { stderr: "You are not logged in to any GitHub hosts. Run gh auth login to authenticate.\n" },
        { stderr: "HTTP 401: Bad credentials (https://api.github.com/graphql)\nTry authenticating with:  gh auth login\n" },
        { stderr: "HTTP 401: Bad credentials\n" },
        { stderr: "HTTP 404: Not Found (https://api.github.com/repos/o/r)\n" },
        { stderr: "GraphQL: API rate limit exceeded for user ID 1.\n" },
        { stderr: "GraphQL: Could not resolve to an issue or pull request with the number of 1. (repository.issue)\n" },
        { stderr: "GraphQL: Could not resolve to a PullRequest with the number of 1. (repository.pullRequest)\n" },
        { stderr: "\n  \n  something else happened  \nmore\n" },
        { stderr: `${"x".repeat(199)}👍🏽 and more\n` },
        { stderr: `${"x".repeat(196)}👍🏽 and more\n` },
        { stderr: "" },
        { stdout: "something on stdout\n", stderr: "" },
        { tooLarge: true },
        { killed: true },
        { killed: true, stderr: "something else happened\n" },
        { code: "ENOENT" },
      ].flatMap((o) => [
        { method: "list", params: { kind: "pulls" }, run: fails(o) },
        { method: "item", params: { kind: "pulls", number: 1 }, run: fails(o) },
      ]),
      { method: "item", params: { kind: "issues", number: 1 }, run: fails({ tooLarge: true }) },
    ],
  },
  {
    name: "disabled-issues",
    about: "A repository whose issues are turned off has an empty list of them, and says so; its pull requests and an issue of it fail.",
    session,
    run: fails({ stderr: "the 'o/app' repository has disabled issues\n" }),
    calls: [
      { method: "list", params: { kind: "issues" } },
      { method: "list", params: { kind: "issues", repo: "lib" }, run: fails({ stderr: "The 'o/lib' Repository Has Disabled Issues\n" }) },
      { method: "list", params: { kind: "pulls" } },
      { method: "item", params: { kind: "issues", number: 3 } },
      { method: "list", params: { kind: "issues" }, run: fails({ stdout: "the 'o/app' repository has disabled issues\n" }) },
    ],
  },
  {
    name: "item-pull",
    about: "A pull request with its reviews, changes and checks; one with what is odd in them; one that says little.",
    session,
    calls: [
      {
        method: "item",
        params: { kind: "pulls", number: 7 },
        run: answers(
          made("pull", 7, {
            title: "Use REST",
            state: "MERGED",
            author: { login: "ama" },
            closedAt: "2026-11-02T10:00:00Z",
            mergedAt: "2026-11-02T10:00:00Z",
            labels: [],
            assignees: [{ login: "kyota" }, { name: "no login" }],
            body: "本文 **太字**",
            isDraft: false,
            headRefName: "feat/x",
            baseRefName: "main",
            reviewDecision: "APPROVED",
            additions: 19,
            deletions: 16,
            changedFiles: 2,
            files: [{ path: "a.ts", additions: 7, deletions: 7, changeType: "MODIFIED" }, { additions: 1 }],
            commits: [{ oid: "1" }, { oid: "2" }],
            comments: [
              { author: { login: "bot" }, body: "spam", createdAt: "2026-11-01T11:00:00Z", isMinimized: true, url: "https://github.com/o/app/pull/7#c1" },
              { author: { login: "ama" }, body: "試しました", createdAt: "2026-11-01T12:00:00Z", url: "javascript:alert(1)" },
            ],
            reviews: [
              { author: { login: "kyota" }, body: "LGTM", state: "APPROVED", submittedAt: "2026-11-02T09:00:00Z" },
              { author: { login: "kyota" }, body: "", state: "COMMENTED", submittedAt: "2026-11-02T09:30:00Z" },
            ],
            statusCheckRollup: [
              { __typename: "CheckRun", name: "build", workflowName: "CI", status: "COMPLETED", conclusion: "SUCCESS", detailsUrl: "https://github.com/o/app/actions/runs/1" },
              { __typename: "CheckRun", name: "lint", workflowName: "lint", status: "IN_PROGRESS", conclusion: "" },
              { __typename: "StatusContext", context: "deploy", state: "ERROR", targetUrl: "http://example.com" },
            ],
          }),
        ),
      },
      {
        method: "item",
        params: { kind: "pulls", number: 8, fresh: true },
        run: answers(
          made("pull", 8, {
            state: "closed",
            stateReason: "COMPLETED",
            closedAt: "",
            mergedAt: null,
            assignees: [{ login: "" }, null, { login: "ama" }, "ama"],
            body: null,
            additions: "19",
            deletions: 0,
            changedFiles: null,
            files: [{ path: "" }, { path: "b.ts" }, { path: "c.ts", additions: "1", deletions: 2.5 }, null, ...Array.from({ length: 300 }, (_, i) => ({ path: `f${i}`, additions: i, deletions: 0 }))],
            commits: {},
            comments: [null, { body: "no time" }, { createdAt: "", body: "x" }, { createdAt: "2026-11-01T11:00:00Z", author: { login: "" }, body: 3, isMinimized: "true", url: "https://example.com/c" }],
            reviews: [
              null,
              { state: "APPROVED", body: "no time" },
              { state: "commented", submittedAt: "2026-11-02T09:00:00Z", body: " \u3000\ufeff\n" },
              { state: "commented", submittedAt: "2026-11-02T09:01:00Z", body: "書いた" },
              { state: "CHANGES_REQUESTED", submittedAt: "2026-11-02T09:02:00Z", author: null },
              { state: "DISMISSED", submittedAt: "2026-11-02T09:03:00Z", author: { login: "" }, body: "" },
              { state: "PENDING", submittedAt: "2026-11-02T09:04:00Z", body: "" },
              { state: "OTHER", submittedAt: "2026-11-02T09:05:00Z", body: "x" },
            ],
            statusCheckRollup: [null, {}, { name: "", context: "c", state: "SUCCESS" }, { name: 3, context: "status", state: "success", detailsUrl: "http://example.com", targetUrl: "https://example.com/t" }, { name: "a", workflowName: "", status: "completed", conclusion: "success" }],
          }),
        ),
      },
      { method: "item", params: { kind: "pulls", number: 9 }, run: answers(made("pull", 9, { state: undefined, comments: {}, reviews: "x", files: null, statusCheckRollup: null, assignees: {} })) },
    ],
  },
  {
    name: "item-checks",
    about: "A pull request's checks: only the last run of each, told by its name and workflow, each by its result.",
    session,
    calls: [
      {
        method: "item",
        params: { kind: "pulls", number: 1 },
        run: () => {
          const run = (over: Record<string, unknown>) => ({ __typename: "CheckRun", name: "test", workflowName: "CI", status: "COMPLETED", conclusion: "SUCCESS", startedAt: "2026-12-22T16:47:39Z", ...over });
          return JSON.stringify(
            made("pull", 1, {
              statusCheckRollup: [
                run({ conclusion: "CANCELLED", startedAt: "2026-12-22T16:32:59Z" }),
                run({}),
                run({ workflowName: "Release", conclusion: "FAILURE", startedAt: "2026-12-22T16:00:00Z" }),
                // Not started yet: gh gives the zero time.
                run({ name: "lint", status: "QUEUED", conclusion: "", startedAt: "0001-01-01T00:00:00Z" }),
                run({ name: "lint", conclusion: "FAILURE" }),
                { __typename: "StatusContext", context: "deploy", state: "SUCCESS", startedAt: "2026-12-22T16:31:03Z" },
              ],
            }),
          );
        },
      },
      {
        method: "item",
        params: { kind: "pulls", number: 2 },
        run: answers(
          made("pull", 2, {
            statusCheckRollup: [
              ...["SUCCESS", "FAILURE", "TIMED_OUT", "SKIPPED", "CANCELLED", "NEUTRAL", "STALE", "ACTION_REQUIRED", "STARTUP_FAILURE", "", null, "other"].map((conclusion) => ({ name: `run ${conclusion}`, status: "COMPLETED", conclusion })),
              ...["QUEUED", "IN_PROGRESS", "WAITING", null].map((status) => ({ name: `run ${status}`, status, conclusion: "SUCCESS" })),
              ...["SUCCESS", "FAILURE", "ERROR", "PENDING", "EXPECTED", "other"].map((state) => ({ context: `status ${state}`, state })),
            ],
          }),
        ),
      },
    ],
  },
  {
    name: "item-issue",
    about: "An issue that is open, and closed ones that say how; what is not the issue.",
    session,
    calls: [
      { method: "item", params: { kind: "issues", number: 3 }, run: answers(made("issues", 3, { author: { login: "ama" }, labels: [{ name: "bug", color: "d73a4a" }], assignees: [{ login: "kyota" }], body: "落ちる", comments: [], stateReason: "" })) },
      ...["COMPLETED", "NOT_PLANNED", "DUPLICATE", "", null].map((stateReason) => ({ method: "item", params: { kind: "issues", number: 3 }, run: answers(made("issues", 3, { state: "CLOSED", stateReason, closedAt: "2026-11-03T10:00:00Z" })) })),
      { method: "item", params: { kind: "issues", number: 3 }, run: answers(made("issues", 3, { state: "OPEN", stateReason: "REOPENED" })) },
      // gh gives the pull request of the number too.
      { method: "item", params: { kind: "issues", number: 3 }, run: answers(made("pull", 3, { state: "MERGED", isDraft: true, headRefName: "x", files: [{ path: "a" }], commits: [{}] })) },
      { method: "item", params: { kind: "issues", number: 3 }, run: () => "null" },
      { method: "item", params: { kind: "pulls", number: 3 }, run: () => "[]" },
      { method: "item", params: { kind: "issues", number: 3 }, run: answers({ number: 1, title: "t", url: "https://evil.example/x" }) },
    ],
  },
  {
    name: "item-long",
    about: "Long text is cut between characters, and only the latest comments are kept.",
    session,
    calls: [
      {
        method: "item",
        params: { kind: "issues", number: 3 },
        run: answers(
          made("issues", 3, {
            // The emoji is 4 characters, from the 60,000th on.
            body: `${"x".repeat(59_999)}👍🏽${"x".repeat(100)}`,
            comments: Array.from({ length: 205 }, (_, i) => ({ author: { login: "u" }, body: `c${i}`, createdAt: `2026-11-01T00:00:${String(i % 60).padStart(2, "0")}Z` })),
          }),
        ),
      },
      {
        method: "item",
        params: { kind: "pulls", number: 4 },
        run: answers(
          made("pull", 4, {
            comments: [{ createdAt: "2026-11-01T00:00:00Z", body: "x".repeat(60_001) }],
            reviews: [{ state: "COMMENTED", submittedAt: "2026-11-01T00:00:00Z", body: `${"y".repeat(59_998)}👍z` }],
          }),
        ),
      },
    ],
  },
  {
    name: "item-commits",
    about: "A pull request of as many commits as gh lists is counted with the REST API, in the time that is left; when that cannot be read, it has those gh listed.",
    session,
    calls: (
      [
        // nodejs/node#67273: gh pr view gives 100 of its 240 commits.
        [100, JSON.stringify({ number: 67273, commits: 240 })],
        [99, undefined],
        [101, JSON.stringify({ commits: 101 })],
        [100, execError({ stderr: "gh: Bad Gateway (HTTP 502)\n" })],
        [100, execError({ killed: true })],
        [100, "not json"],
        [100, "null"],
        [100, JSON.stringify({ commits: "240" })],
        [100, JSON.stringify({ commits: 240 }), 5_000],
        [100, JSON.stringify({ commits: 240 }), 22_000],
        [100, undefined, 22_001],
      ] as [number, string | Error | undefined, number?][]
    ).map(([commits, pull, tookMs]) => ({
      method: "item",
      params: { kind: "pulls", number: 67273 },
      run: ({ args }) =>
        args[0] === "api"
          ? (pull ?? new Error("the commits are not to be counted"))
          : { stdout: JSON.stringify(made("pull", 67273, { commits: Array.from({ length: commits }, (_, i) => ({ oid: String(i) })) })), tookMs },
    })),
  },
  {
    name: "item-old-gh",
    about: "An issue is read on a gh that does not know stateReason, without why it was closed; once told, gh is not asked for it again.",
    session,
    run: ({ args }) =>
      args.at(-1)?.includes("stateReason")
        ? execError({ stderr: 'Unknown JSON field: "stateReason"\nAvailable fields:\n  assignees\n  author\n' })
        : JSON.stringify(made("issues", 3, { state: "CLOSED" })),
    calls: [
      { method: "item", params: { kind: "issues", number: 3 }, run: answers(made("issues", 3, { state: "CLOSED", stateReason: "NOT_PLANNED" })) },
      { method: "item", params: { kind: "issues", number: 3 }, run: fails({ stderr: "HTTP 502: Bad Gateway\n" }) },
      { method: "item", params: { kind: "pulls", number: 3 }, run: fails({ stderr: 'Unknown JSON field: "stateReason"\n' }) },
      { method: "item", params: { kind: "issues", number: 3 }, run: fails({ stderr: 'Unknown JSON field: "closedAt"\n' }) },
      { method: "item", params: { kind: "issues", number: 3, fresh: true } },
      { method: "item", params: { kind: "issues", number: 3 } },
      { method: "item", params: { kind: "issues", number: 3 }, run: fails({ stderr: 'Unknown JSON field: "stateReason"\n' }) },
    ],
  },
  {
    name: "item-old-gh-fails",
    about: "The second read, without stateReason, fails: its failure is told, and gh is not asked for the field again.",
    session,
    run: ({ args }) => execError({ stderr: args.at(-1)?.includes("stateReason") ? 'Unknown JSON field: "stateReason"\n' : "HTTP 502: Bad Gateway\n" }),
    calls: [
      { method: "item", params: { kind: "issues", number: 3 } },
      { method: "item", params: { kind: "issues", number: 3 } },
    ],
  },
  {
    name: "item-refused",
    about: "Params of an item that are not right, and in which order that is told.",
    session,
    run: ({ args }) => JSON.stringify(made("issues", Number(args[2]))),
    calls: [
      ...[0, -1, 1.5, 1e9 + 1, "3", null, true, [3], undefined].map((number) => ({ method: "item", params: { kind: "issues", number } })),
      { method: "item", params: { kind: "issues", number: 1e9 } },
      { method: "item", params: { kind: "x", number: 0 } },
      { method: "item", params: { number: 3 } },
      { method: "item", params: { kind: "issues", number: 0 }, session: null },
      { method: "item", params: { kind: "issues", number: 0, repo: "none" } },
      { method: "item", params: null },
    ],
  },
] satisfies Scene[];
