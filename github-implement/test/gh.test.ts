// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import { test } from "node:test";
import checks from "../src/daemon/detail/checks.ts";
import comments from "../src/daemon/detail/comments.ts";
import commits from "../src/daemon/detail/commits.ts";
import pinned from "../src/daemon/detail/pinned.ts";
import type { DaemonContext, GitHubReadOptions } from "@gasho/plugin-sdk/daemon";
import { addDetailParts, askFresh, itemRead, KEEP_MAX_SECONDS, readAgain, readDetail, readItems, type Ctx } from "../src/daemon/core.ts";
import { branchArg, detailArgs, fitDetail, ghError, itemsQueryArgs, itemVersions, loginsArg, parseDetail, parseItems, repoArg } from "../src/daemon/gh.ts";
import { parseWorktreeList } from "../src/daemon/head.ts";
import { parseLocked } from "../src/daemon/ops/locked.ts";
import type { GitHubItemDetail } from "../src/types.ts";
import { commentArgs } from "../src/daemon/ops/comment.ts";
import edit, { editArgs } from "../src/daemon/ops/edit.ts";
import { bodyEditParams } from "../src/edit-was.ts";
import rerun from "../src/daemon/ops/rerun.ts";
import reviewers, { reviewersArg } from "../src/daemon/ops/reviewers.ts";
import { stateArgs } from "../src/daemon/ops/state.ts";
import { branchNumber, numberFrom } from "../src/number.ts";

test("a branch is named after the issue in its number", () => {
  assert.equal(branchNumber("feat/17-resume-outside"), 17);
  assert.equal(branchNumber("fix/16-plugin-css-override"), 16);
  assert.equal(branchNumber("main"), undefined);
  assert.equal(branchNumber("feat/plugins"), undefined);
  assert.equal(branchNumber(undefined), undefined);
});

test("one query reads the branch's pull requests and the number it is named after", () => {
  const args = itemsQueryArgs("4rtofl/Gasho", "feat/30-plugin-tabs", 30);
  const query = args[args.indexOf("-f") + 1] ?? "";
  assert.match(query, /\$branch: String!/);
  // Inside PullRequest nodes, a fragment on Issue is an error of the whole query.
  const pulls = /pullRequests\(headRefName: \$branch.*? n30:/.exec(query)?.[0] ?? "";
  assert.match(pulls, /\{ nodes \{ __typename number title state isDraft url updatedAt /);
  assert.doesNotMatch(pulls, /on Issue/);
  assert.match(query, /n30: issueOrPullRequest\(number: 30\)/);
  assert.ok(args.includes("branch=feat/30-plugin-tabs") && args.includes("owner=4rtofl") && args.includes("name=Gasho"));

  // Without a branch, the query has no $branch (GitHub refuses a variable it does not use) and still asks for a field.
  const bare = itemsQueryArgs("4rtofl/Gasho", undefined, undefined);
  const q = bare[bare.indexOf("-f") + 1] ?? "";
  assert.doesNotMatch(q, /\$branch/);
  assert.match(q, /repository\(owner: \$owner, name: \$name\) \{ __typename \}/);
  assert.ok(!bare.some((a) => a.startsWith("branch=")));
});

test("the answer becomes the worktree's items", () => {
  const json = JSON.stringify({
    data: {
      repository: {
        pulls: {
          nodes: [
            { __typename: "PullRequest", number: 36, title: "タブを足す", state: "OPEN", isDraft: true, url: "https://github.com/4rtofl/Gasho/pull/36" },
            { __typename: "PullRequest", number: 35, title: "elsewhere", state: "OPEN", url: "javascript:alert(1)" },
          ],
        },
        // The tab of an issue closed as not planned looks apart from one closed as done.
        n30: { __typename: "Issue", number: 30, title: "タブの仕組み", state: "CLOSED", stateReason: "NOT_PLANNED", url: "https://github.com/4rtofl/Gasho/issues/30" },
      },
    },
  });
  assert.deepEqual(parseItems(json, 30, 1000), {
    named: { kind: "issues", number: 30, title: "タブの仕組み", state: "closed", stateReason: "not_planned", url: "https://github.com/4rtofl/Gasho/issues/30" },
    pulls: [{ kind: "pulls", number: 36, title: "タブを足す", state: "open", draft: true, url: "https://github.com/4rtofl/Gasho/pull/36" }],
    at: 1000,
  });
});

test("a fork's pull request, and one merged before from a branch of the same name, are not the worktree's", () => {
  const head = "a".repeat(40);
  const node = (number: number, o: Record<string, unknown>) => ({ __typename: "PullRequest", number, title: `#${number}`, url: `https://github.com/o/r/pull/${number}`, isCrossRepository: false, ...o });
  const json = JSON.stringify({
    data: {
      repository: {
        pulls: {
          nodes: [
            node(9, { state: "OPEN", isCrossRepository: true, headRefOid: head }),
            node(8, { state: "MERGED", isCrossRepository: true, headRefOid: head }),
            node(7, { state: "OPEN", headRefOid: "c".repeat(40) }),
            node(6, { state: "MERGED", headRefOid: "b".repeat(40) }),
            node(5, { state: "MERGED", headRefOid: head.toUpperCase() }),
            node(4, { state: "CLOSED", headRefOid: "d".repeat(40) }),
          ],
        },
      },
    },
  });
  const pulls = (h?: string) => parseItems(json, undefined, 0, h).pulls.map((p) => p.number);
  // An open one is the branch's whatever the worktree's HEAD; a merged one only at its head commit.
  assert.deepEqual(pulls(head), [7, 5, 4]);
  // Without the worktree's HEAD, no merged one is the worktree's.
  assert.deepEqual(pulls(), [7, 4]);
  const query = itemsQueryArgs("o/r", "feat/5-x", undefined).find((a) => a.startsWith("query=")) ?? "";
  assert.match(query, /isCrossRepository/);

  // The worktree's HEAD, as `git worktree list --porcelain` gives it.
  const list = ["worktree /home/u/r", `HEAD ${"e".repeat(40)}`, "branch refs/heads/main", "", "worktree /home/u/r-feat", `HEAD ${head}`, "branch refs/heads/feat/5-x", "", "worktree /home/u/r-x", `HEAD ${"f".repeat(40)}`, "detached", ""].join("\n");
  assert.deepEqual(parseWorktreeList(list).get("/home/u/r-feat"), { head, branch: "feat/5-x" });
  assert.deepEqual(parseWorktreeList(list).get("/home/u/r-x"), { head: "f".repeat(40) });
  assert.equal(parseWorktreeList(list).size, 3);
});

test("a label, person or reviewer gh did not find is named; a repository it did not find is not taken for one", () => {
  const error = (stderr: string) => ghError({ stderr, message: "Command failed: gh …" });
  assert.equal(error("could not add label: 'won't fix' not found\n"), "ラベル「won't fix」が、このリポジトリで見つかりません。");
  assert.equal(error("could not assign user: 'nobody' not found\n"), "担当者「nobody」が、このリポジトリで見つかりません。");
  assert.equal(error("could not request reviewer: 'o/team' not found\n"), "レビュアー「o/team」が、このリポジトリで見つかりません。");
  // gh issue edit, gh pr edit: without what it was.
  assert.equal(error("failed to update https://github.com/o/r/issues/1: 'bug2' not found\nfailed to update 1 issue\n"), "「bug2」が、このリポジトリで見つかりません。");
  assert.equal(error("'nobody' not found\n"), "「nobody」が、このリポジトリで見つかりません。");
  assert.match(error("GraphQL: Could not resolve to a Repository with the name 'o/r'. (repository)\n"), /このリポジトリを読めませんでした/);
  assert.match(error("HTTP 404: Not Found (https://api.github.com/repos/o/r)\n"), /このリポジトリを読めませんでした/);
});

test("a failure in a repository named after authentication is told as it is, not as gh being logged out", () => {
  const failed = (stderr: string) => ghError({ message: `Command failed: gh pr view 7 --repo o/authentication-app\n${stderr}`, stderr });
  assert.match(failed("HTTP 502: Bad Gateway (https://api.github.com/graphql)"), /HTTP 502: Bad Gateway/);
  assert.match(failed("GraphQL: Could not resolve to a Repository with the name 'o/authentication-app'."), /リポジトリを読めませんでした/);
  assert.match(failed("error: authentication required"), /ログインしていません/);
  assert.match(failed("To get started with GitHub CLI, please run:  gh auth login"), /ログインしていません/);
});

test("an answer too large to read is told apart from one that took too long, as gasho-daemon says both killed gh", () => {
  const stopped = (why: string) => ghError({ killed: true, stderr: "", message: `Command failed: gh pr view 1 (${why})\n` });
  assert.match(stopped("output too large"), /大きすぎて/);
  assert.match(stopped("stopped (took too long or was aborted)"), /応答が遅く/);
});

test("the message of a failure is not cut inside an emoji", () => {
  assert.equal(ghError({ stderr: `${"x".repeat(199)}😀 rest` }), `GitHub での処理に失敗しました：${"x".repeat(199)}`);
  assert.equal(ghError({ stderr: `'${"x".repeat(99)}😀' not found` }), `「${"x".repeat(99)}」が、このリポジトリで見つかりません。`);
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
  const item = parseDetail(JSON.stringify({ number: 1, title: "t", url: "https://github.com/o/r/pull/1", state: "OPEN", statusCheckRollup }), "pulls", [checks]);
  assert.deepEqual(item?.checks, [
    { name: "CI / test", state: "success" },
    { name: "Release / test", state: "failure" },
    { name: "CI / lint", state: "pending" },
    { name: "deploy", state: "success" },
  ]);
});

test("what the browser sends never becomes a flag of gh", () => {
  assert.throws(() => repoArg("--repo"));
  assert.throws(() => repoArg("-R/x"));
  assert.throws(() => repoArg("a/b c"));
  assert.equal(repoArg("4rtofl/Gasho"), "4rtofl/Gasho");
  assert.throws(() => branchArg("--upload-pack=x"));
  assert.throws(() => branchArg("a..b"));
  assert.equal(branchArg("feat/4-github-almighty"), "feat/4-github-almighty");
  // Text that starts with "-" stays the value of its flag.
  assert.deepEqual(commentArgs("o/r", "issues", 3, "/tmp/c.md"), ["issue", "comment", "3", "--repo", "o/r", "--body-file=/tmp/c.md"]);
  assert.deepEqual(editArgs("o/r", "pulls", 3, { title: "-t", addAssignees: ["@me"], removeLabels: ["bug"] }), ["pr", "edit", "3", "--repo", "o/r", "--title=-t", "--add-assignee=@me", '--remove-label="bug"']);
  assert.deepEqual(stateArgs("o/r", "issues", 3, "close", "not_planned"), ["issue", "close", "3", "--repo", "o/r", "--reason=not planned"]);
  assert.deepEqual(stateArgs("o/r", "pulls", 3, "close", "not_planned"), ["pr", "close", "3", "--repo", "o/r"]);
});

/** A gh that writes nothing: the arguments of each write asked of it. */
function writer() {
  const writes: string[][] = [];
  const ctx = { github: { write: async (args: string[]) => (writes.push(args), { stdout: "", stderr: "" }) }, log() {} } as unknown as DaemonContext;
  return { ctx, writes };
}

test("a person of Enterprise Managed Users, whose login has an underscore, is assigned and asked for a review, and taken off", async () => {
  const { ctx, writes } = writer();
  await edit.run({ repo: "o/r", kind: "pulls", number: 3, addAssignees: ["mona-cat_octo"], removeAssignees: ["hubot_octo"] }, ctx);
  await reviewers.run({ repo: "o/r", number: 3, add: ["mona-cat_octo", "o/team_a"], remove: ["hubot_octo"] }, ctx);
  assert.deepEqual(writes, [
    ["pr", "edit", "3", "--repo", "o/r", "--add-assignee=mona-cat_octo", "--remove-assignee=hubot_octo"],
    ["pr", "edit", "3", "--repo", "o/r", "--add-reviewer=mona-cat_octo", "--add-reviewer=o/team_a", "--remove-reviewer=hubot_octo"],
  ]);
});

test("what is no login is refused as an assignee and as a reviewer", () => {
  for (const no of ["", "-x", "--repo", "_x", "a b", "a,b", "a@b", "a.b", "a".repeat(40), 7]) {
    assert.throws(() => loginsArg([no]), /担当者の指定/, String(no));
    assert.throws(() => reviewersArg([no]), /レビュアーの指定/, String(no));
  }
  // A team is a reviewer only, and an organization's name has no underscore.
  assert.throws(() => loginsArg(["o/team"]));
  for (const no of ["o/", "/team", "o/-team", "o/a/b", "o_x/team"]) assert.throws(() => reviewersArg([no]), /レビュアーの指定/, no);
  assert.deepEqual(reviewersArg(["o/team", "4rna-y"]), ["o/team", "4rna-y"]);
});

test("a label with a quote in its name goes to gh as one value of its CSV", async () => {
  const { ctx, writes } = writer();
  await edit.run({ repo: "o/r", kind: "issues", number: 3, addLabels: ['a"b', "good first issue"], removeLabels: ['"x"'] }, ctx);
  assert.deepEqual(writes, [["issue", "edit", "3", "--repo", "o/r", '--add-label="a""b"', '--add-label="good first issue"', '--remove-label="""x"""']]);
});

test("a number is taken from 17, #17, or a URL of the same repository only", () => {
  assert.equal(numberFrom(" #17 ", "4rtofl/Gasho"), 17);
  assert.equal(numberFrom("https://github.com/4rtofl/Gasho/pull/36/files", "4rtofl/Gasho"), 36);
  assert.equal(numberFrom("http://github.com/4rtofl/Gasho/issues/3", "4rtofl/Gasho"), 3);
  assert.equal(numberFrom("https://github.com/4rtofl/GashoPlugins/issues/4", "4rtofl/Gasho"), undefined);
  assert.equal(numberFrom("abc", "4rtofl/Gasho"), undefined);
});

test("a body comes whole, as the edit box starts from it and saves it back", () => {
  const body = `${"a".repeat(65_000)}\nend`;
  const json = JSON.stringify({ number: 1, title: "t", url: "https://github.com/o/r/issues/1", state: "OPEN", body, comments: [{ createdAt: "2026-11-15T00:00:00Z", body: "c".repeat(70_000) }] });
  const item = parseDetail(json, "issues", [comments]);
  assert.equal(item?.body, body);
  assert.ok((item?.comments?.[0]?.body.length ?? 0) < 70_000);
});

test("a long comment is cut before an emoji that the cut would fall inside of", () => {
  const json = JSON.stringify({ number: 1, title: "t", url: "https://github.com/o/r/issues/1", state: "OPEN", body: "", comments: [{ createdAt: "2026-11-15T00:00:00Z", body: `${"c".repeat(59_999)}👍🏽${"c".repeat(100)}` }] });
  assert.equal(parseDetail(json, "issues", [comments])?.comments?.[0]?.body, `${"c".repeat(59_999)}\n\n…（長いので、ここから先は GitHub で読んでください）`);
});

test("an edit that started from another title or body than GitHub's now is refused before anything is written", async () => {
  const github = { number: 3, url: "https://github.com/o/r/pull/3", state: "OPEN", title: "t", body: "b\r\n- [x] done" };
  const calls: { args: string[]; options?: GitHubReadOptions }[] = [];
  const writes: string[][] = [];
  const ctx = {
    github: {
      read: async (args: string[], options?: GitHubReadOptions) => (calls.push({ args, ...(options ? { options } : {}) }), { stdout: JSON.stringify(github), stderr: "" }),
      write: async (args: string[]) => (writes.push(args), { stdout: "", stderr: "" }),
    },
    log() {},
  } as unknown as DaemonContext;
  await edit.run({ repo: "o/r", kind: "pulls", number: 3, ...bodyEditParams("new", "b\r\n- [x] done") }, ctx);
  // GitHub's body is read anew, with the args of the screen's read: what gasho-daemon keeps for that read is renewed.
  assert.equal(calls.length, 1);
  assert.deepEqual(calls[0]?.args, detailArgs("o/r", "pulls", 3, []));
  assert.equal(calls[0]?.options?.maxAgeSeconds, 0);
  await assert.rejects(edit.run({ repo: "o/r", kind: "pulls", number: 3, ...bodyEditParams("new", "b\r\n- [ ] done") }, ctx), /本文が変わりました/);
  await assert.rejects(edit.run({ repo: "o/r", kind: "issues", number: 3, title: "u", was: { title: "s" } }, ctx), /題が変わりました/);
  // GitHub's title may be longer than a new one may be (an emoji is two UTF-16 units): it is compared, not refused.
  await assert.rejects(edit.run({ repo: "o/r", kind: "issues", number: 3, title: "u", was: { title: "😀".repeat(200) } }, ctx), /題が変わりました/);
  // Assignees and labels start from nothing typed: they are written without a read.
  await edit.run({ repo: "o/r", kind: "issues", number: 3, addLabels: ["bug"] }, ctx);
  // Each title edit reads #3 twice: its URL says it is a pull request, which readDetail reads again as one.
  assert.equal(calls.length, 6);
  assert.deepEqual(
    writes.map((w) => w.map((a) => (a.startsWith("--body-file=") ? "--body-file=…" : a))),
    [
      ["pr", "edit", "3", "--repo", "o/r", "--body-file=…"],
      ["issue", "edit", "3", "--repo", "o/r", '--add-label="bug"'],
    ],
  );
});

test("the screen's edit of a body of 60,000 characters fits in the params of a call (the Gasho server takes 64 KB of JSON)", () => {
  const body = Array.from({ length: 1600 }, (_, i) => `${"本文".repeat(19)}${i % 10}`).join("\n").slice(0, 60_000);
  const params = { op: "edit", repo: "4rtofl/GashoPlugins", kind: "pulls", number: 144, ...bodyEditParams(`${body}足す`, body) };
  assert.ok(JSON.stringify(params).length <= 64 * 1024);
});

test("the parts of detail/ add their fields only for the kinds they name", () => {
  const parts = [comments, commits];
  const fields = (kind: "issues" | "pulls") => (detailArgs("o/r", kind, 1, parts).at(-1) ?? "").split(",");
  // gh refuses `gh issue view --json commits`: a part for pull requests must stay out of an issue's read.
  assert.ok(fields("issues").includes("comments") && !fields("issues").includes("commits"));
  assert.ok(fields("pulls").includes("commits"));
  assert.equal(new Set(fields("pulls")).size, fields("pulls").length);
  const issue = parseDetail(JSON.stringify({ number: 1, title: "t", url: "https://github.com/o/r/issues/1", state: "OPEN", commits: [{ oid: "a".repeat(40) }] }), "issues", parts);
  assert.equal(issue?.commits, undefined);
});

test("an open pull request's version changes when a check ends or its base moves on; a closed one's only with updatedAt", () => {
  const checks = (running: number) => ({
    nodes: [{ commit: { statusCheckRollup: { contexts: { checkRunCountsByState: [{ state: "IN_PROGRESS", count: running }, { state: "SUCCESS", count: 2 - running }] } } } }],
  });
  const pull = (o: Record<string, unknown> = {}) => ({ __typename: "PullRequest", number: 36, state: "OPEN", updatedAt: "2026-11-15T00:00:00Z", headRefOid: "a", baseRefOid: "b", mergeable: "MERGEABLE", commits: checks(1), ...o });
  const version = (raw: Record<string, unknown>) => itemVersions(JSON.stringify({ data: { repository: { pulls: { nodes: [raw] } } } })).get(36);
  assert.notEqual(version(pull()), version(pull({ commits: checks(0) })));
  assert.notEqual(version(pull()), version(pull({ baseRefOid: "c" })));
  assert.equal(version(pull({ state: "MERGED" })), version(pull({ state: "MERGED", commits: checks(0), baseRefOid: "c" })));
  assert.notEqual(version(pull({ state: "MERGED" })), version(pull({ state: "MERGED", updatedAt: "2026-11-15T00:01:00Z" })));

  const both = itemVersions(JSON.stringify({ data: { repository: { pulls: { nodes: [pull()] }, n30: { __typename: "Issue", number: 30, state: "OPEN", updatedAt: "2026-11-15T00:02:00Z" }, n99: null } } }));
  assert.deepEqual([...both.keys()].sort(), [30, 36]);
  assert.equal(both.get(30), "2026-11-15T00:02:00Z");
});

test("the reads of an item use what gasho-daemon kept since its version was read, up to 10 minutes", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: 1_000_000 });
  const tick = (seconds: number) => t.mock.timers.tick(seconds * 1000);
  let updatedAt = "2026-11-15T00:00:00Z";
  let whileRead: (() => Promise<void>) | undefined;
  const maxAges: (number | undefined)[] = [];
  const ctx = {
    github: {
      read: async (args: string[], o: GitHubReadOptions = {}) => {
        if (args.some((a) => a.includes("issueOrPullRequest(number: 7)"))) {
          return { stdout: JSON.stringify({ data: { repository: { n7: { __typename: "Issue", number: 7, title: "t", state: "OPEN", url: "https://github.com/o/v/issues/7", updatedAt } } } }), stderr: "" };
        }
        maxAges.push(o.maxAgeSeconds);
        await whileRead?.();
        return { stdout: "{}", stderr: "" };
      },
    },
    log: () => undefined,
  } as unknown as Ctx;
  const maxAgeOfRead = async (params: Record<string, unknown> = {}) => {
    await itemRead(ctx, "o/v", 7, params)(["api", "graphql", "-f", "query=…"]);
    return maxAges.at(-1);
  };

  // In no worktree's tabs: as old as other reads (keepSeconds with the default interval of 60 seconds).
  assert.equal(await maxAgeOfRead(), 55);
  await readItems(ctx, "o/v", "feat/7-x", 55);
  tick(30);
  assert.equal(await maxAgeOfRead(), 30);
  // The version is read again first when it is older than keepSeconds; still the same, the kept answers stay good.
  tick(90);
  assert.equal(await maxAgeOfRead(), 120);
  tick(900);
  assert.equal(await maxAgeOfRead(), 600);
  assert.equal(await maxAgeOfRead({ fresh: true }), 0);

  // GitHub changed it: only what was read after the change shows.
  updatedAt = "2026-11-15T00:01:00Z";
  tick(60);
  assert.equal(await maxAgeOfRead(), 0);
  tick(20.5);
  assert.equal(await maxAgeOfRead(), 20.5);

  // Changed while a read ran, which may have read GitHub before: what that read left is not used either.
  whileRead = async () => {
    whileRead = undefined;
    updatedAt = "2026-11-15T00:02:00Z";
    await readItems(ctx, "o/v", "feat/7-x", 0);
    tick(5);
  };
  await maxAgeOfRead();
  tick(10);
  assert.equal(await maxAgeOfRead(), 10);
});

test("an item opened while the merged worktrees are looked for with answers of up to 10 minutes ago is read as it is now", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: 9_000_000 });
  const tick = (seconds: number) => t.mock.timers.tick(seconds * 1000);
  let title = "before";
  let versionReads = 0;
  // As gasho-daemon does: an answer is given again while it is not older than maxAgeSeconds.
  const kept = new Map<string, { at: number; stdout: string }>();
  const ctx = {
    github: {
      read: async (args: string[], o: GitHubReadOptions = {}) => {
        const items = args[0] === "api";
        if (items) versionReads++;
        const key = args.join(" ");
        const old = kept.get(key);
        if (old && Date.now() - old.at <= (o.maxAgeSeconds ?? 0) * 1000) return { stdout: old.stdout, stderr: "" };
        const issue = { number: 7, title, state: "OPEN", url: "https://github.com/o/stale/issues/7", updatedAt: title };
        const stdout = JSON.stringify(items ? { data: { repository: { n7: { __typename: "Issue", ...issue } } } } : issue);
        kept.set(key, { at: Date.now(), stdout });
        return { stdout, stderr: "" };
      },
    },
    log: () => undefined,
  } as unknown as Ctx;
  const lookForMerged = () => readItems(ctx, "o/stale", "feat/7-x", KEEP_MAX_SECONDS);
  const open = async () => (await readDetail(ctx, "o/stale", "issues", 7)).title;

  await readItems(ctx, "o/stale", "feat/7-x", 55);
  assert.equal(await open(), "before");
  title = "after";
  for (let m = 1; m <= 9; m++) {
    tick(60);
    await lookForMerged();
  }
  assert.equal(await open(), "after");

  // The version is of now: looking for the merged ones does not make the next open read it again.
  tick(10);
  await lookForMerged();
  versionReads = 0;
  assert.equal(await open(), "after");
  assert.equal(versionReads, 0);
});

test("an item asked for as the wrong kind is read as the kind it is", async () => {
  const asked: string[] = [];
  const ctx = {
    github: {
      read: async (args: string[]) => {
        const [cmd, , n] = args;
        asked.push(`${cmd} ${n}`);
        // gh issue view gives a pull request for its number; gh pr view fails on an issue's.
        if (cmd === "pr" && n === "5") throw Object.assign(new Error("Command failed"), { stderr: "GraphQL: Could not resolve to a PullRequest with the number of 5. (repository.pullRequest)" });
        const url = n === "5" ? "https://github.com/o/k/issues/5" : "https://github.com/o/k/pull/6";
        return { stdout: JSON.stringify({ number: Number(n), title: "t", url, state: n === "5" ? "OPEN" : "MERGED", headRefName: "feat/6-x" }), stderr: "" };
      },
    },
    log: () => undefined,
  } as unknown as Ctx;
  const pull = await readDetail(ctx, "o/k", "issues", 6);
  assert.deepEqual([pull.kind, pull.state, pull.head], ["pulls", "merged", "feat/6-x"]);
  assert.equal((await readDetail(ctx, "o/k", "pulls", 5)).kind, "issues");
  assert.deepEqual(asked, ["issue 6", "pr 6", "pr 5", "issue 5"]);
});

/** gh failing as it does on a GraphQL read with errors: the answer on stdout, the message on stderr. */
const ghFailure = (data: unknown, errors: unknown[], message: string) => Object.assign(new Error("Command failed: gh api graphql"), { code: 1, stdout: JSON.stringify({ data, errors }), stderr: `gh: ${message}` });

test("a repository this login cannot read fails the read of its items, and shows them again once it can", async () => {
  let readable = false;
  const ctx = {
    github: {
      read: async () => {
        if (!readable) throw ghFailure({ repository: null }, [{ type: "NOT_FOUND", path: ["repository"] }], "Could not resolve to a Repository with the name 'o/private'.");
        return { stdout: JSON.stringify({ data: { repository: { pulls: { nodes: [] }, n7: { __typename: "Issue", number: 7, title: "t", state: "OPEN", url: "https://github.com/o/private/issues/7" } } } }), stderr: "" };
      },
    },
    log: () => undefined,
  } as unknown as Ctx;
  // Not as a number GitHub does not have: the branch's number stays asked for.
  await assert.rejects(readItems(ctx, "o/private", "feat/7-x", 0), (e: { stderr?: string }) => /Could not resolve to a Repository/.test(e.stderr ?? ""));
  readable = true;
  const items = await readItems(ctx, "o/private", "feat/7-x", 0);
  assert.equal(items.named?.number, 7);
});

test("an issue closed as a duplicate is told apart from one closed as done", () => {
  const raw = { __typename: "Issue", number: 5, title: "t", state: "CLOSED", stateReason: "DUPLICATE", url: "https://github.com/o/r/issues/5" };
  assert.equal(parseItems(JSON.stringify({ data: { repository: { n5: raw } } }), 5, 0).named?.stateReason, "duplicate");
  assert.equal(parseDetail(JSON.stringify(raw), "issues", [])?.stateReason, "duplicate");
});

test("a read too large for one message leaves out the oldest comments and reviews", () => {
  const at = (minute: number) => `2026-11-18T00:${String(minute).padStart(2, "0")}:00Z`;
  const item: GitHubItemDetail = {
    kind: "pulls",
    number: 1,
    title: "t",
    url: "https://github.com/o/r/pull/1",
    createdAt: at(0),
    updatedAt: at(9),
    labels: [],
    state: "open",
    assignees: [],
    body: "",
    comments: [1, 3, 5, 7].map((m) => ({ createdAt: at(m), body: "あ".repeat(100) })),
    commentsLeftOut: 2,
    reviews: [2, 6].map((m) => ({ submittedAt: at(m), state: "commented" as const, body: "い".repeat(100) })),
  };
  assert.equal(fitDetail(item, 1_000_000), item);
  const max = Buffer.byteLength(JSON.stringify(item)) - 900;
  const fit = fitDetail(item, max);
  assert.ok(Buffer.byteLength(JSON.stringify(fit)) <= max);
  // 1, 2 and 3 are the oldest: 2 comments and 1 review, on top of the comments already left out.
  assert.deepEqual(fit.comments?.map((c) => c.createdAt), [at(5), at(7)]);
  assert.deepEqual(fit.reviews?.map((r) => r.submittedAt), [at(6)]);
  assert.equal(fit.commentsLeftOut, 4);
  assert.equal(fit.reviewsLeftOut, 1);
});

test("after the reload button, the reads of the repository use only what gh read since the press", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: 5_000_000 });
  const maxAges: (number | undefined)[] = [];
  const ctx = {
    github: {
      read: async (_args: string[], o: GitHubReadOptions = {}) => {
        maxAges.push(o.maxAgeSeconds);
        return { stdout: JSON.stringify({ data: { repository: { pulls: { nodes: [] } } } }), stderr: "" };
      },
    },
    log: () => undefined,
  } as unknown as Ctx;
  await readItems(ctx, "o/fresh", "main", 55);
  await itemRead(ctx, "o/fresh", 3)(["api", "graphql", "-f", "query=…"]);
  assert.deepEqual(maxAges.splice(0), [55, 55]);
  askFresh("O/Fresh");
  t.mock.timers.tick(2000);
  await readItems(ctx, "o/fresh", "main", 55);
  await itemRead(ctx, "o/fresh", 3)(["api", "graphql", "-f", "query=…"]);
  assert.deepEqual(maxAges.splice(0), [2, 2]);
  // Other repositories, and the same one once the interval has passed, read as before.
  await readItems(ctx, "o/other", "main", 55);
  t.mock.timers.tick(60_000);
  await readItems(ctx, "o/fresh", "main", 55);
  assert.deepEqual(maxAges, [55, 55]);
});

test("once failed jobs run again, the checks are read as they are then, not as something read them while GitHub was still to show it", async () => {
  // It waits a second before it looks at the jobs: both at once.
  const rerunWhile = async (jobs: "queued" | "unreadable") => {
    let started = false;
    // As gasho-daemon does: an answer is kept with when gh gave it, and a write drops those of its repository.
    const kept = new Map<string, { at: number; stdout: string }>();
    const ctx = {
      github: {
        read: async (args: string[], o: GitHubReadOptions = {}) => {
          const key = args.join(" ");
          if (key.includes("/actions/runs/11/jobs")) {
            started = true;
            if (jobs === "unreadable") throw new Error("HTTP 502");
            return { stdout: JSON.stringify({ jobs: [{ status: "queued" }] }), stderr: "" };
          }
          const hit = kept.get(key);
          if (hit && Date.now() - hit.at < (o.maxAgeSeconds ?? 30) * 1000) return { stdout: hit.stdout, stderr: "" };
          const stdout = started ? "queued" : "failed";
          kept.set(key, { at: Date.now(), stdout });
          return { stdout, stderr: "" };
        },
        write: async () => (kept.clear(), { stdout: "", stderr: "" }),
      },
      log: () => undefined,
    } as unknown as DaemonContext;
    const checksNow = async () => (await itemRead(ctx, `o/${jobs}`, 7)(["pr", "view", "7"])).stdout;
    const done = rerun.run({ repo: `o/${jobs}`, run: 11 }, ctx);
    await new Promise(setImmediate);
    assert.equal(await checksNow(), "failed");
    await done;
    assert.equal(await checksNow(), "queued", jobs);
  };
  await Promise.all([rerunWhile("queued"), rerunWhile("unreadable")]);
});

test("the background reads the rest of a worktree when one of its items cannot be read", async () => {
  const pull = (number: number) => ({ __typename: "PullRequest", number, title: `p${number}`, state: "OPEN", isDraft: false, url: `https://github.com/o/again/pull/${number}` });
  const read: string[] = [];
  const logged: unknown[][] = [];
  const ctx = {
    github: {
      read: async (args: string[]) => {
        if (args[0] === "api") return { stdout: JSON.stringify({ data: { repository: { pulls: { nodes: [pull(8), pull(9)] }, n7: { __typename: "Issue", number: 7, title: "i", state: "OPEN", url: "https://github.com/o/again/issues/7" } } } }), stderr: "" };
        read.push(args[2] ?? "");
        if (args[2] === "8") throw new Error("gh: HTTP 502");
        return { stdout: JSON.stringify({ number: Number(args[2]), title: "t", url: `https://github.com/o/again/${args[0] === "issue" ? "issues" : "pull"}/${args[2]}`, state: "OPEN" }), stderr: "" };
      },
    },
    log: (...a: unknown[]) => void logged.push(a),
  } as unknown as Ctx;
  await readAgain(ctx, { repo: "o/again", branch: "feat/7-x" }, () => false);
  assert.deepEqual(read, ["7", "8", "9"]);
  assert.equal(logged.length, 1);
});

test("the reason a conversation was locked for, as GitHub's REST API names it, is the one gh locks it with again", () => {
  const reason = (r: string) => parseLocked(JSON.stringify({ locked: true, reason: r })).reason;
  assert.equal(reason("off-topic"), "off_topic");
  assert.equal(reason("too heated"), "too_heated");
  assert.equal(reason("resolved"), "resolved");
  assert.equal(reason("constructor"), undefined);
});

// Leaves readDetail without stateReason and isPinned for the rest of this file, as it stays on a gh that does not know them.
test("an issue is read on a gh that knows neither stateReason nor isPinned, without why it was closed and that it is pinned", async () => {
  addDetailParts([pinned]);
  let unknown: string[] = [];
  const asked: string[][] = [];
  const logged: unknown[][] = [];
  const ctx = {
    github: {
      read: async (args: string[]) => {
        asked.push(args);
        const fields = args.at(-1)?.split(",") ?? [];
        // gh names only the first field it does not know.
        const first = fields.find((f) => unknown.includes(f));
        if (first) throw Object.assign(new Error("Command failed: gh issue view 9"), { stderr: `Unknown JSON field: "${first}"\nAvailable fields:\n  assignees\n` });
        return { stdout: JSON.stringify({ number: 9, title: "t", url: "https://github.com/o/k/issues/9", state: "CLOSED", ...(fields.includes("stateReason") ? { stateReason: "NOT_PLANNED" } : {}), ...(fields.includes("isPinned") ? { isPinned: true } : {}) }), stderr: "" };
      },
    },
    log: (...args: unknown[]) => logged.push(args),
  } as unknown as Ctx;
  // A gh that knows them is asked for both.
  const now = await readDetail(ctx, "o/k", "issues", 9);
  assert.deepEqual([now.stateReason, now.pinned], ["not_planned", true]);
  assert.equal(asked.length, 1);
  // A field the screen cannot do without is not left out.
  unknown = ["title"];
  asked.length = 0;
  await assert.rejects(readDetail(ctx, "o/k", "issues", 9), (e: { stderr?: string }) => /Unknown JSON field: "title"/.test(e.stderr ?? ""));
  assert.equal(asked.length, 1);
  assert.deepEqual(logged, []);
  unknown = ["stateReason", "isPinned"];
  asked.length = 0;
  const item = await readDetail(ctx, "o/k", "issues", 9);
  assert.deepEqual([item.state, item.stateReason, item.pinned], ["closed", undefined, undefined]);
  assert.equal(asked.length, 3);
  assert.deepEqual(logged.map((l) => /field (\S+)/.exec(String(l[0]))?.[1]), ["stateReason", "isPinned"]);
  // Once told, gh is not asked for the fields again.
  asked.length = 0;
  await readDetail(ctx, "o/k", "issues", 9);
  assert.equal(asked.length, 1);
  assert.ok(!asked[0]?.at(-1)?.split(",").some((f) => unknown.includes(f)));
  // Any other failure is still the read's.
  const failing = { github: { read: async () => Promise.reject(Object.assign(new Error("Command failed"), { stderr: "HTTP 502: Bad Gateway" })) }, log: () => undefined } as unknown as Ctx;
  await assert.rejects(readDetail(failing, "o/k", "issues", 9), /Command failed/);
});

// Last: the part of the commits stays in readDetail's parts for the rest of this file.
test("a pull request of which gh gave its 100 oldest commits is told how many it has", async () => {
  addDetailParts([commits]);
  const asked: string[] = [];
  const ctx = {
    github: {
      read: async (args: string[]) => {
        if (args[0] === "api") {
          asked.push("count");
          return { stdout: JSON.stringify({ data: { repository: { pullRequest: { commits: { totalCount: 456 } } } } }), stderr: "" };
        }
        const n = Number(args[2]);
        asked.push(`pr ${n}`);
        const oids = Array.from({ length: n === 8 ? 100 : 99 }, (_, i) => ({ oid: i.toString(16).padStart(40, "0") }));
        return { stdout: JSON.stringify({ number: n, title: "t", url: `https://github.com/o/k/pull/${n}`, state: "OPEN", commits: oids }), stderr: "" };
      },
    },
    log: () => undefined,
  } as unknown as Ctx;
  const many = await readDetail(ctx, "o/k", "pulls", 8);
  assert.deepEqual([many.commits?.length, many.commitsTotal], [100, 456]);
  assert.equal((await readDetail(ctx, "o/k", "pulls", 9)).commitsTotal, undefined);
  assert.deepEqual(asked, ["pr 8", "count", "pr 9"]);
});
