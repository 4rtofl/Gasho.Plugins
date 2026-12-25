// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// A gh and a git for the scenes: GitHub as an object of what it has, which a scene changes from one call to the next.
import { execError } from "../../../test/daemon.ts";
import type { SceneAnswer, SceneCall, SceneRun } from "../../../test/samples.ts";

export type Raw = Record<string, unknown>;
export const NOW = Date.UTC(2026, 11, 24, 3);
export const SECOND = 1000;
export const MINUTE = 60 * SECOND;
export const HOUR = 60 * MINUTE;

export const text = (v: unknown): string => JSON.stringify(v);
export const sha = (c: string): string => c.repeat(40);

/** What GitHub has, by owner/name: the answers are made of it. */
export interface Has {
  /** The nodes of pullRequests(headRefName: <branch>), by branch. */
  pulls?: Record<string, unknown[]>;
  /** issueOrPullRequest(number: <n>) of the items' query, by number. */
  named?: Record<number, unknown>;
  /** What `gh issue view` and `gh pr view` print, by number. */
  issue?: Record<number, unknown>;
  pull?: Record<number, unknown>;
  /** commits { totalCount }, by number. */
  commits?: Record<number, unknown>;
  /** `git worktree list --porcelain`, by folder. */
  git?: Record<string, SceneAnswer>;
}

const variable = (args: string[], name: string) => args.find((a) => a.startsWith(`${name}=`))?.slice(name.length + 1);

/** gh's failure on a GraphQL read of what GitHub does not have: the rest of the answer is on stdout. */
export const notFound = (data: unknown, what = "Could not resolve to an issue or pull request with the number of 30.") =>
  execError({ stdout: text({ data, errors: [{ type: "NOT_FOUND", path: ["repository"], message: what }] }), stderr: `gh: ${what}\n` });

/** Answers the reads of a worktree's items, of one item, of how many commits it has, and git's list of worktrees. */
export const github =
  (has: Has): SceneRun =>
  ({ command, args }) => {
    if (command === "git") return has.git?.[args[1] ?? ""] ?? execError({ code: 128, stderr: "fatal: not a git repository (or any of the parent directories): .git\n" });
    if (args[0] === "issue" || args[0] === "pr") {
      const what = (args[0] === "issue" ? has.issue : has.pull)?.[Number(args[2])];
      if (what instanceof Error || typeof what === "string") return what;
      return what === undefined ? execError({ stderr: `GraphQL: Could not resolve to a${args[0] === "issue" ? "n issue or pull request" : " PullRequest"} with the number of ${args[2]}. (repository.pullRequest)\n` }) : text(what);
    }
    const query = variable(args, "query") ?? "";
    if (query.includes("commits { totalCount }")) return text({ data: { repository: { pullRequest: { commits: { totalCount: has.commits?.[Number(variable(args, "number"))] } } } } });
    const branch = variable(args, "branch");
    const n = /n(\d+): issueOrPullRequest/.exec(query)?.[1];
    const repository: Raw = {};
    if (branch !== undefined) repository.pulls = { nodes: has.pulls?.[branch] ?? [] };
    if (n !== undefined) repository[`n${n}`] = has.named?.[Number(n)] ?? null;
    if (branch === undefined && n === undefined) repository.__typename = "Repository";
    return n !== undefined && has.named?.[Number(n)] === undefined ? notFound({ repository }) : text({ data: { repository } });
  };

export const issueNode = (number: number, over: Raw = {}): Raw => ({ __typename: "Issue", number, title: `issue ${number}`, state: "OPEN", stateReason: null, url: `https://github.com/o/r/issues/${number}`, updatedAt: "2026-12-20T00:00:00Z", ...over });
export const pullNode = (number: number, over: Raw = {}): Raw => ({
  __typename: "PullRequest",
  number,
  title: `pull ${number}`,
  state: "OPEN",
  isDraft: false,
  url: `https://github.com/o/r/pull/${number}`,
  updatedAt: "2026-12-20T00:00:00Z",
  headRefOid: sha("a"),
  baseRefOid: sha("b"),
  mergeable: "MERGEABLE",
  commits: null,
  isCrossRepository: false,
  ...over,
});

export const read = (op: string, params: Raw = {}, over: Partial<SceneCall> = {}): SceneCall => ({ method: "read", params: { op, ...params }, ...over });
export const write = (op: string, params: Raw = {}, over: Partial<SceneCall> = {}): SceneCall => ({ method: "write", params: { op, ...params }, ...over });

/** Each failure of gh that has words of its own, and some that have not. */
export const FAILURES: Error[] = [
  { code: "ENOENT" },
  { code: 4, stderr: "To get started with GitHub CLI, please run:  gh auth login\n" },
  { stderr: "error: authentication required\n" },
  { stderr: "HTTP 401: Bad credentials (https://api.github.com/graphql)\n" },
  { killed: true },
  { tooLarge: true },
  { stderr: "gh: Not Found (HTTP 404)\n" },
  { stderr: "GraphQL: Could not resolve to a Repository with the name 'o/r'. (repository)\n" },
  { stderr: "GraphQL: Could not resolve to an Issue with the number of 9. (repository.issue)\n" },
  { stderr: "could not add label: 'won't fix' not found\n" },
  { stderr: "could not assign user: 'nobody' not found\n" },
  { stderr: "could not request reviewer: 'o/team' not found\n" },
  { stderr: "failed to update https://github.com/o/r/issues/1: 'bug2' not found\nfailed to update 1 issue\n" },
  { stderr: `'${"x".repeat(99)}😀' not found\n` },
  { stderr: "HTTP 502: Bad Gateway (https://api.github.com/graphql)\nmore\n" },
  { stdout: '{"message":"Server Error"}', stderr: "\n gh: Server Error (HTTP 500)\n" },
  { stderr: "" },
  { stderr: `${"x".repeat(199)}👍🏽 and more\n` },
].map((o) => execError(o));
