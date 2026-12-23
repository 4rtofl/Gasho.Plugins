// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import { test } from "node:test";
import { checkState, COMMITS_LISTED, ghError, listGitHub, parseGhItemDetail, parseGhItems, viewGitHub } from "../src/daemon/gh.ts";

test("gh's issue and pull request lists are read, and anything odd is left out", () => {
  const json = JSON.stringify([
    {
      number: 12,
      title: "ブランチグラフが崩れる",
      url: "https://github.com/4rtofl/Gasho/pull/12",
      author: { login: "ama", is_bot: false },
      createdAt: "2026-11-01T10:00:00Z",
      updatedAt: "2026-11-02T10:00:00Z",
      labels: [{ id: "x", name: "bug", color: "d73a4a" }, { name: "odd", color: "red;" }, null],
      isDraft: true,
      headRefName: "fix/graph",
      baseRefName: "main",
      reviewDecision: "CHANGES_REQUESTED",
    },
    { number: 13, title: "no url" },
    { number: 14, title: "elsewhere", url: "javascript:alert(1)" },
    { number: 15, title: "plain", url: "https://github.com/4rtofl/Gasho/issues/15", author: null, labels: null, reviewDecision: "" },
  ]);
  assert.deepEqual(parseGhItems(json, "pulls"), [
    {
      number: 12,
      title: "ブランチグラフが崩れる",
      url: "https://github.com/4rtofl/Gasho/pull/12",
      author: "ama",
      createdAt: "2026-11-01T10:00:00Z",
      updatedAt: "2026-11-02T10:00:00Z",
      labels: [{ name: "bug", color: "d73a4a" }, { name: "odd" }],
      draft: true,
      head: "fix/graph",
      base: "main",
      review: "changes_requested",
    },
    { number: 15, title: "plain", url: "https://github.com/4rtofl/Gasho/issues/15", createdAt: "", updatedAt: "", labels: [] },
  ]);
  // Issues carry no pull request fields.
  assert.equal(parseGhItems(json, "issues")[0]?.draft, undefined);
  assert.deepEqual(parseGhItems("{}", "issues"), []);
});

test("a failure in a repository named after authentication is told as it is, not as gh being logged out", () => {
  const failed = (stderr: string) => ghError({ message: `Command failed: gh pr list --repo o/authentication-app\n${stderr}`, stderr });
  assert.match(failed("HTTP 502: Bad Gateway (https://api.github.com/graphql)"), /HTTP 502: Bad Gateway/);
  assert.match(failed("GraphQL: Could not resolve to a Repository with the name 'o/authentication-app'."), /権限がないか/);
  assert.match(failed("error: authentication required"), /ログインしていません/);
});

test("a failed gh call is explained", () => {
  assert.match(ghError(Object.assign(new Error("spawn gh ENOENT"), { code: "ENOENT" })), /GitHub CLI（gh）がありません/);
  assert.match(ghError({ stderr: "To get started with GitHub CLI, please run:  gh auth login" }), /ログインしていません/);
  assert.match(ghError({ stderr: "GraphQL: Could not resolve to a Repository with the name 'x/y'." }), /権限がないか/);
  assert.match(ghError({ killed: true }), /応答が遅く/);
  // gasho-daemon stopped gh for its output, not for its time.
  assert.match(ghError({ killed: true, stderr: "", message: "Command failed: gh pr view 1 (output too large)\n" }), /大きすぎて/);
  assert.match(ghError({ stderr: "GraphQL: Could not resolve to an issue or pull request with the number of 1. (repository.issue)" }), /この番号の/);
  assert.match(ghError({ stderr: "GraphQL: Could not resolve to a PullRequest with the number of 1. (repository.pullRequest)" }), /この番号の/);
  assert.match(ghError({ message: "Command failed: gh issue list\nsomething else happened" }), /something else happened/);
});

test("one pull request is read with its reviews, changes and checks", () => {
  const json = JSON.stringify({
    number: 7,
    title: "Use REST",
    url: "https://github.com/o/r/pull/7",
    state: "MERGED",
    author: { login: "ama" },
    createdAt: "2026-11-01T10:00:00Z",
    updatedAt: "2026-11-02T10:00:00Z",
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
      { author: { login: "bot" }, body: "spam", createdAt: "2026-11-01T11:00:00Z", isMinimized: true, url: "https://github.com/o/r/pull/7#c1" },
      { author: { login: "ama" }, body: "試しました", createdAt: "2026-11-01T12:00:00Z", url: "javascript:alert(1)" },
    ],
    reviews: [
      { author: { login: "kyota" }, body: "LGTM", state: "APPROVED", submittedAt: "2026-11-02T09:00:00Z" },
      { author: { login: "kyota" }, body: "", state: "COMMENTED", submittedAt: "2026-11-02T09:30:00Z" },
    ],
    statusCheckRollup: [
      { __typename: "CheckRun", name: "build", workflowName: "CI", status: "COMPLETED", conclusion: "SUCCESS", detailsUrl: "https://github.com/o/r/actions/runs/1" },
      { __typename: "CheckRun", name: "lint", workflowName: "lint", status: "IN_PROGRESS", conclusion: "" },
      { __typename: "StatusContext", context: "deploy", state: "ERROR", targetUrl: "http://example.com" },
    ],
  });
  const item = parseGhItemDetail(json, "pulls");
  assert.ok(item);
  assert.equal(item.state, "merged");
  assert.equal(item.review, "approved");
  assert.deepEqual(item.assignees, ["kyota"]);
  assert.deepEqual(item.comments, [
    { author: "bot", createdAt: "2026-11-01T11:00:00Z", body: "", url: "https://github.com/o/r/pull/7#c1", minimized: true },
    { author: "ama", createdAt: "2026-11-01T12:00:00Z", body: "試しました" },
  ]);
  assert.deepEqual(item.reviews, [{ author: "kyota", submittedAt: "2026-11-02T09:00:00Z", state: "approved", body: "LGTM" }]);
  assert.deepEqual(item.files, [{ path: "a.ts", additions: 7, deletions: 7 }]);
  assert.equal(item.commits, 2);
  assert.deepEqual([item.additions, item.deletions, item.changedFiles], [19, 16, 2]);
  assert.deepEqual(item.checks, [
    { name: "CI / build", state: "success", url: "https://github.com/o/r/actions/runs/1" },
    { name: "lint", state: "pending" },
    { name: "deploy", state: "failure" },
  ]);
});

test("a pull request's checks list only the last run of each, told by its name and workflow", () => {
  const run = (over: Record<string, unknown>) => ({ __typename: "CheckRun", name: "test", workflowName: "CI", status: "COMPLETED", conclusion: "SUCCESS", startedAt: "2026-12-22T16:47:39Z", ...over });
  const statusCheckRollup = [
    run({ conclusion: "CANCELLED", startedAt: "2026-12-22T16:32:59Z" }),
    run({}),
    run({ workflowName: "Release", conclusion: "FAILURE", startedAt: "2026-12-22T16:00:00Z" }),
    // Not started yet: gh gives the zero time.
    run({ name: "lint", status: "QUEUED", conclusion: "", startedAt: "0001-01-01T00:00:00Z" }),
    run({ name: "lint", conclusion: "FAILURE" }),
    { __typename: "StatusContext", context: "deploy", state: "SUCCESS", startedAt: "2026-12-22T16:31:03Z" },
  ];
  const item = parseGhItemDetail(JSON.stringify({ number: 1, title: "t", url: "https://github.com/o/r/pull/1", state: "OPEN", statusCheckRollup }), "pulls");
  assert.deepEqual(item?.checks, [
    { name: "CI / test", state: "success" },
    { name: "Release / test", state: "failure" },
    { name: "CI / lint", state: "pending" },
    { name: "deploy", state: "success" },
  ]);
});

test("one issue is read; a closed one says how, long text is cut, and only the latest comments are kept", () => {
  const comments = Array.from({ length: 205 }, (_, i) => ({ author: { login: "u" }, body: `c${i}`, createdAt: `2026-11-01T00:00:${String(i % 60).padStart(2, "0")}Z` }));
  const json = JSON.stringify({
    number: 3,
    title: "落ちる",
    url: "https://github.com/o/r/issues/3",
    state: "CLOSED",
    stateReason: "NOT_PLANNED",
    createdAt: "2026-11-01T00:00:00Z",
    updatedAt: "2026-11-01T00:00:00Z",
    labels: [{ name: "bug", color: "d73a4a" }],
    assignees: [],
    body: `${"x".repeat(59_999)}👍🏽${"x".repeat(10_000)}`,
    comments,
  });
  const item = parseGhItemDetail(json, "issues");
  assert.ok(item);
  assert.equal(item.state, "closed");
  assert.equal(item.stateReason, "not_planned");
  assert.ok(item.body.length < 61_000 && item.body.includes("GitHub で読んでください"));
  // Not inside the emoji (which would leave half of it, shown as "�").
  assert.ok(item.body.startsWith(`${"x".repeat(59_999)}\n`));
  assert.equal(item.comments.length, 200);
  assert.equal(item.comments[0]?.body, "c5");
  assert.equal(item.commentsLeftOut, 5);
  assert.equal(item.reviews, undefined);
  assert.equal(parseGhItemDetail("null", "issues"), undefined);
  assert.equal(parseGhItemDetail(JSON.stringify({ number: 1, title: "t", url: "https://evil.example/x" }), "issues"), undefined);
});

test("a repository whose issues are turned off has no list of them, and says so", async () => {
  const repo = { owner: "o", name: "fork", url: "https://github.com/o/fork" };
  const ctx = { github: { read: async () => Promise.reject(Object.assign(new Error("Command failed: gh issue list"), { stderr: "the 'o/fork' repository has disabled issues\n" })) } };
  assert.deepEqual(await listGitHub(ctx as never, repo, "issues", 30), { repo, kind: "issues", items: [], truncated: false, disabled: true });
  await assert.rejects(listGitHub(ctx as never, repo, "pulls", 30));
});

test("a pull request of more commits than gh lists is counted with the REST API", async () => {
  // nodejs/node#67273: gh pr view gives 100 of its 240 commits.
  const repo = { owner: "nodejs", name: "node", url: "https://github.com/nodejs/node" };
  const pull = (commits: number) => JSON.stringify({ number: 67273, title: "t", url: "https://github.com/nodejs/node/pull/67273", state: "CLOSED", commits: Array.from({ length: commits }, (_, i) => ({ oid: String(i) })) });
  const asked: string[][] = [];
  const ctx = (commits: number) => ({
    github: {
      read: async (args: string[]) => {
        asked.push(args);
        return { stdout: args[0] === "api" ? JSON.stringify({ number: 67273, commits: 240 }) : pull(commits), stderr: "" };
      },
    },
  });
  assert.equal((await viewGitHub(ctx(COMMITS_LISTED) as never, repo, "pulls", 67273, 15)).commits, 240);
  assert.deepEqual(asked.at(-1), ["api", "repos/nodejs/node/pulls/67273"]);
  asked.length = 0;
  assert.equal((await viewGitHub(ctx(99) as never, repo, "pulls", 67273, 15)).commits, 99);
  assert.equal(asked.length, 1);
  // When the REST API cannot be read, the pull request is still shown, with the commits gh listed.
  const failing = {
    github: {
      read: async (args: string[]) =>
        args[0] === "api" ? Promise.reject(Object.assign(new Error("Command failed: gh api"), { stderr: "HTTP 502: Bad Gateway" })) : { stdout: pull(COMMITS_LISTED), stderr: "" },
    },
  };
  assert.equal((await viewGitHub(failing as never, repo, "pulls", 67273, 15)).commits, COMMITS_LISTED);
});

test("an issue is read on a gh that does not know stateReason, without why it was closed", async () => {
  const repo = { owner: "o", name: "r", url: "https://github.com/o/r" };
  let old = false;
  const asked: string[][] = [];
  const ctx = {
    github: {
      read: async (args: string[]) => {
        asked.push(args);
        const fields = args.at(-1)?.split(",") ?? [];
        if (old && fields.includes("stateReason")) throw Object.assign(new Error("Command failed: gh issue view 3"), { stderr: 'Unknown JSON field: "stateReason"\nAvailable fields:\n  assignees\n' });
        return { stdout: JSON.stringify({ number: 3, title: "t", url: "https://github.com/o/r/issues/3", state: "CLOSED", ...(fields.includes("stateReason") ? { stateReason: "NOT_PLANNED" } : {}) }), stderr: "" };
      },
    },
  };
  assert.equal((await viewGitHub(ctx as never, repo, "issues", 3, 15)).stateReason, "not_planned");
  old = true;
  asked.length = 0;
  const item = await viewGitHub(ctx as never, repo, "issues", 3, 15);
  assert.deepEqual([item.state, item.stateReason], ["closed", undefined]);
  assert.equal(asked.length, 2);
  // Once told, gh is not asked for the field again.
  asked.length = 0;
  await viewGitHub(ctx as never, repo, "issues", 3, 15);
  assert.equal(asked.length, 1);
  // Any other failure is still the read's.
  const failing = { github: { read: async () => Promise.reject(Object.assign(new Error("Command failed"), { stderr: "HTTP 502: Bad Gateway" })) } };
  await assert.rejects(viewGitHub(failing as never, repo, "issues", 3, 15), /Command failed/);
});

test("checks are summed up by their result", () => {
  assert.equal(checkState({ status: "COMPLETED", conclusion: "TIMED_OUT" }), "failure");
  assert.equal(checkState({ status: "COMPLETED", conclusion: "SKIPPED" }), "skipped");
  assert.equal(checkState({ status: "COMPLETED", conclusion: "CANCELLED" }), "cancelled");
  assert.equal(checkState({ status: "QUEUED" }), "pending");
  assert.equal(checkState({ state: "SUCCESS" }), "success");
  assert.equal(checkState({ state: "EXPECTED" }), "pending");
});
