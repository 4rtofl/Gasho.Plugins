// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import fs from "node:fs/promises";
import { test } from "node:test";
import type { DaemonContext, GitHubReadOptions } from "@gasho/plugin-sdk/daemon";
import { textHash } from "../src/edit-was.ts";
import type { Ctx } from "../src/daemon/core.ts";
import { COMMENTS_MAX } from "../src/daemon/detail/comments.ts";
import commentEdit, { commentBodyArgs } from "../src/daemon/ops/comment-edit.ts";
import comment from "../src/daemon/ops/comment.ts";
import { parseComments, readComments } from "../src/daemon/ops/comments.ts";
import { diffTail, threadsOf } from "../src/daemon/threads.ts";

const groups = (given: Record<string, [number, boolean, string[]?]>) =>
  ["THUMBS_UP", "THUMBS_DOWN", "LAUGH", "HOORAY", "CONFUSED", "HEART", "ROCKET", "EYES"].map((content) => ({
    content,
    viewerHasReacted: given[content]?.[1] ?? false,
    reactors: { totalCount: given[content]?.[0] ?? 0, nodes: (given[content]?.[2] ?? []).map((login) => ({ login })) },
  }));

const named = Array.from({ length: 10 }, (_, i) => `u${i}`);

const avatar = (who: string) => `https://avatars.githubusercontent.com/u/${who}?s=40&v=4`;

const page = (ids: number[], before?: string) =>
  JSON.stringify({
    data: {
      repository: {
        issueOrPullRequest: {
          id: "I_kwDOxx",
          author: { login: "totosuki", avatarUrl: avatar("totosuki") },
          assignees: { nodes: [{ login: "4rna-y", avatarUrl: avatar("4rna-y") }] },
          reviewRequests: {
            nodes: [
              { requestedReviewer: { combinedSlug: "4rtofl/core", avatarUrl: avatar("core") } },
              // Only https: the screen loads it.
              { requestedReviewer: { login: "plain", avatarUrl: "http://example.com/plain.png" } },
            ],
          },
          reactionGroups: groups({ EYES: [1, false, ["hubot"]], THUMBS_UP: [12, true, named] }),
          comments: {
            pageInfo: { hasPreviousPage: before !== undefined, startCursor: before ?? null },
            nodes: ids.map((n) => ({
              id: `IC_${n}`,
              url: `https://github.com/o/r/issues/1#issuecomment-${n}`,
              author: { __typename: n === 2 ? "Bot" : "User", login: `c${n}`, avatarUrl: avatar(`c${n}`) },
              viewerDidAuthor: n === 1 || n === 3,
              viewerCanUpdate: n !== 3,
              viewerCanDelete: true,
              reactionGroups: groups({}),
            })),
          },
          reviews: {
            nodes: [{ id: "PRR_1", url: "https://github.com/o/r/pull/1#pullrequestreview-1", author: { login: "reviewer", avatarUrl: avatar("reviewer") }, comments: { totalCount: 3 }, reactionGroups: groups({ HEART: [1, false, ["4rna-y"]] }) }],
          },
        },
      },
    },
  });

test("the comments' read tells bots, gh's own comments it may change, and the reactions given and who gave them, in GitHub's order", () => {
  const read = parseComments(page([1, 2, 3]));
  assert.ok(read && !read.before);
  assert.deepEqual(read.meta.reactions, [
    // GitHub names the first 10 of the 12.
    { content: "THUMBS_UP", count: 12, users: named, mine: true },
    { content: "EYES", count: 1, users: ["hubot"], mine: false },
  ]);
  // gh reads no comments on lines of the code; the conversation says how many a review has and links to them.
  assert.deepEqual(read.meta.reviews, [
    { id: "PRR_1", reactions: [{ content: "HEART", count: 1, users: ["4rna-y"], mine: false }], lineComments: 3, threads: [], replies: [], url: "https://github.com/o/r/pull/1#pullrequestreview-1" },
  ]);
  assert.deepEqual(
    read.meta.comments.map((c) => [c.id, c.bot, c.editable, c.deletable, c.reactions.length]),
    [
      ["IC_1", false, true, true, 0],
      ["IC_2", true, false, false, 0],
      // Its own comment that GitHub does not let it change now (a locked conversation).
      ["IC_3", false, false, true, 0],
    ],
  );
  // The pictures of the people the screen names, by login (a team's by org/slug).
  assert.deepEqual(read.meta.avatars, {
    totosuki: avatar("totosuki"),
    "4rna-y": avatar("4rna-y"),
    "4rtofl/core": avatar("core"),
    c1: avatar("c1"),
    c2: avatar("c2"),
    c3: avatar("c3"),
    reviewer: avatar("reviewer"),
  });
  // An item a GitHub App opened: gh names its author app/<login>, the name the body shows.
  const app = JSON.parse(page([])) as { data: { repository: { issueOrPullRequest: Record<string, unknown> } } };
  app.data.repository.issueOrPullRequest.author = { __typename: "Bot", login: "gasho-triage", avatarUrl: avatar("triage") };
  const byApp = parseComments(JSON.stringify(app))?.meta.avatars;
  assert.equal(byApp?.["app/gasho-triage"], avatar("triage"));
  assert.equal(byApp?.["gasho-triage"], avatar("triage"));
});

test("older pages are read until there are as many comments as the item's read keeps, oldest first; a pull request's reviews only with the first", async () => {
  const asked: [string | undefined, string | undefined, number | undefined][] = [];
  const pages = new Map<string | undefined, string>([
    [undefined, page([201, 202], "c2")],
    ["c2", page([101, 102], "c1")],
    ["c1", page([1, 2])],
  ]);
  const ctx = {
    github: {
      read: async (args: string[], options?: GitHubReadOptions) => {
        const before = args.find((a) => a.startsWith("before="))?.slice("before=".length);
        asked.push([before, args.find((a) => a.startsWith("reviews=")), options?.maxBuffer]);
        return { stdout: pages.get(before) ?? "", stderr: "" };
      },
    },
    log: () => undefined,
  } as unknown as Ctx;
  const meta = await readComments(ctx, "o/r", 1, {}, true);
  // The first page holds the threads of comments on lines too, which may come to more than gh keeps by default.
  assert.deepEqual(asked, [
    [undefined, "reviews=true", 32 * 1024 * 1024],
    ["c2", "reviews=false", undefined],
    ["c1", "reviews=false", undefined],
  ]);
  assert.deepEqual(
    meta.comments.map((c) => c.id),
    ["IC_1", "IC_2", "IC_101", "IC_102", "IC_201", "IC_202"],
  );
  assert.deepEqual(
    meta.reviews.map((r) => r.id),
    ["PRR_1"],
  );
  // The authors of the older pages' comments have their pictures too.
  assert.ok(["c1", "c101", "c201", "reviewer"].every((who) => meta.avatars[who] === avatar(who)));
  // An issue has no reviews, and asking for them would cost a point.
  asked.length = 0;
  await readComments(ctx, "o/r", 1, {});
  assert.ok(asked.every(([, reviews]) => reviews === "reviews=false"));

  // A page holds 100: the item's read keeps COMMENTS_MAX, so no more pages than that are read.
  const full = (from: number) => Array.from({ length: 100 }, (_, i) => from + i);
  let reads = 0;
  const many = {
    github: { read: async () => (reads++, { stdout: page(full(reads * 100), "more"), stderr: "" }) },
    log: () => undefined,
  } as unknown as Ctx;
  assert.equal((await readComments(many, "o/r", 1, {})).comments.length, COMMENTS_MAX);
  assert.equal(reads, COMMENTS_MAX / 100);
});

const HUNK = ["@@ -10,5 +10,6 @@ function f() {", " a", "-b", "+B", "+C", " d", " e", " f", "\\ No newline at end of file"].join("\n");

test("a thread's diff is the end of its hunk, numbered from the hunk's head: its range of lines, or the last 4", () => {
  const lines = (d: ReturnType<typeof diffTail>) => d.map((l) => `${l.kind} ${l.old ?? ""}/${l.new ?? ""} ${l.text}`);
  assert.deepEqual(lines(diffTail(HUNK)), ["add /12 C", "same 12/13 d", "same 13/14 e", "same 14/15 f"]);
  assert.deepEqual(lines(diffTail(HUNK, { line: 11, side: "RIGHT" })), ["add /11 B", "add /12 C", "same 12/13 d", "same 13/14 e", "same 14/15 f"]);
  // A range that starts on a line taken away counts the lines of the old side.
  assert.equal(diffTail(HUNK, { line: 11, side: "LEFT" })[0]?.text, "b");
  // A long range shows its last 20 lines.
  const added = ["@@ -0,0 +1,30 @@", ...Array.from({ length: 30 }, (_, i) => `+line ${i + 1}`)].join("\n");
  assert.deepEqual(
    diffTail(added, { line: 1, side: "RIGHT" }).map((l) => l.new),
    Array.from({ length: 20 }, (_, i) => i + 11),
  );
  assert.deepEqual(diffTail(""), []);
  // A long line is cut before an emoji that the cut would fall inside of.
  assert.equal(diffTail(`@@ -0,0 +1 @@\n+${"x".repeat(499)}😀${"x".repeat(10)}`)[0]?.text, "x".repeat(499));
});

const at = (m: number) => `2026-12-01T10:${String(m).padStart(2, "0")}:00Z`;
const lineComment = (n: number, review: string, who: string, state = "COMMENTED") => ({
  url: `https://github.com/o/r/pull/1#discussion_r${n}`,
  body: `指摘 ${n}`,
  isMinimized: false,
  createdAt: at(n),
  author: { login: who, avatarUrl: avatar(who) },
  pullRequestReview: { id: review, state },
});
const thread = (over: Record<string, unknown>, comments: unknown[], totalCount = comments.length) => ({
  isResolved: false,
  isOutdated: false,
  path: "src/a.ts",
  line: 14,
  startLine: null,
  originalLine: 12,
  originalStartLine: null,
  startDiffSide: null,
  hunk: { nodes: [{ diffHunk: HUNK }] },
  comments: { totalCount, nodes: comments },
  ...over,
});
const withThreads = (threads: unknown[]) =>
  JSON.stringify({
    data: {
      repository: {
        issueOrPullRequest: {
          id: "PR_1",
          reactionGroups: [],
          comments: { pageInfo: { hasPreviousPage: false }, nodes: [] },
          reviews: { nodes: ["PRR_A", "PRR_B", "PRR_C"].map((id) => ({ id, comments: { totalCount: 1 }, reactionGroups: [] })) },
          reviewThreads: { nodes: threads },
        },
      },
    },
  });

test("a thread shows under the review of its first comment, with its replies oldest first; a review of replies only names their threads", () => {
  const meta = parseComments(
    withThreads([
      // Outdated and resolved: on no line now, so the lines it was written on.
      thread({ path: "src/b.ts", isResolved: true, isOutdated: true, line: null, originalLine: 30, originalStartLine: 28, startDiffSide: "RIGHT" }, [lineComment(2, "PRR_A", "reviewer")]),
      // A reply of gh's login's review not yet submitted is not shown; one more reply is on GitHub only.
      thread({}, [lineComment(1, "PRR_A", "reviewer"), lineComment(5, "PRR_B", "totosuki"), lineComment(8, "PRR_P", "totosuki", "PENDING")], 4),
      // Started by a review not read (older than the latest 100): under the oldest read review that is in it.
      // On a line the diff takes away, so numbered as the old file is.
      thread({ path: "src/c.ts", diffSide: "LEFT" }, [lineComment(3, "PRR_OLD", "x"), lineComment(7, "PRR_C", "4rna-y")]),
      thread({ path: "src/d.ts" }, [lineComment(4, "PRR_P", "totosuki", "PENDING")]),
    ]),
  )?.meta;
  assert.ok(meta);
  const [a, b, c] = meta.reviews;
  assert.deepEqual(
    a?.threads.map((t) => [t.path, t.startLine, t.line, t.resolved, t.outdated, t.more, t.comments.map((x) => `${x.author} ${x.body}`)]),
    [
      ["src/a.ts", undefined, 12, false, false, 1, ["reviewer 指摘 1", "totosuki 指摘 5"]],
      ["src/b.ts", 28, 30, true, true, 0, ["reviewer 指摘 2"]],
    ],
  );
  assert.equal(a?.threads[0]?.diff.length, 4);
  assert.deepEqual(a?.replies, []);
  assert.deepEqual([b?.threads, b?.replies], [[], [{ path: "src/a.ts", url: "https://github.com/o/r/pull/1#discussion_r5", review: "PRR_A" }]]);
  assert.deepEqual([c?.threads.map((t) => [t.path, t.old]), c?.replies], [[["src/c.ts", true]], []]);
  assert.equal(a?.threads[0]?.old, undefined);
  // The authors of the comments on lines have their pictures too.
  assert.equal(meta.avatars["4rna-y"], avatar("4rna-y"));

  // Past the size the threads may come to, the oldest are left out, with the replies in them.
  const long = (n: number, review: string) => ({ ...lineComment(n, review, "reviewer"), body: "あ".repeat(500) });
  const threads = [thread({ hunk: null }, [long(1, "PRR_A"), long(9, "PRR_B")]), thread({ path: "src/b.ts", hunk: null }, [long(2, "PRR_A")]), thread({ path: "src/c.ts", hunk: null }, [long(3, "PRR_A")])];
  const fit = threadsOf({ nodes: threads }, new Set(["PRR_A", "PRR_B"]), () => undefined, 5000);
  assert.deepEqual(
    fit.get("PRR_A")?.threads.map((t) => t.path),
    ["src/b.ts", "src/c.ts"],
  );
  assert.equal(fit.get("PRR_B"), undefined);
});

test("a long comment reaches gh in a file of its own, which goes after: Linux takes 128 KiB at most per argument", async () => {
  // 3 bytes a character: past 128 KiB. A text that starts with "@" is only what the file holds.
  const body = `@/etc/passwd\n${"あ".repeat(50_000)}`;
  const sent: { args: string[]; text: string }[] = [];
  const ctx = {
    github: {
      write: async (args: string[]) => {
        const file = args.find((a) => a.startsWith("--body-file="))?.slice("--body-file=".length) ?? args.find((a) => a.startsWith("body=@"))?.slice("body=@".length) ?? "";
        sent.push({ args, text: await fs.readFile(file, "utf8") });
        return { stdout: "", stderr: "" };
      },
    },
    log: () => undefined,
  } as unknown as DaemonContext;
  await comment.run({ repo: "o/r", kind: "issues", number: 3, body }, ctx);
  await commentEdit.run({ repo: "o/r", id: "IC_1", body }, ctx);
  assert.deepEqual(
    sent.map((s) => s.text === body),
    [true, true],
  );
  assert.ok(sent.every((s) => s.args.every((a) => Buffer.byteLength(a) < 1024)));
  // gh api reads the file of a -F value that starts with "@"; the id stays a raw field.
  const edit = sent[1]?.args ?? [];
  assert.equal(edit[edit.findIndex((a) => a.startsWith("body=@")) - 1], "-F");
  assert.equal(edit[edit.indexOf("id=IC_1") - 1], "-f");
  for (const s of sent) {
    const file = (s.args.find((a) => a.startsWith("--body-file=")) ?? s.args.find((a) => a.startsWith("body=@")) ?? "").replace(/^--body-file=|^body=@/, "");
    await assert.rejects(fs.stat(file));
  }
});

test("a change of a comment that started from another text than GitHub's now is refused before anything is written", async () => {
  let now: string | null = "- [ ] 前\r\n- [x] 後";
  const reads: string[][] = [];
  const writes: string[][] = [];
  const ctx = {
    github: {
      read: async (args: string[], options?: GitHubReadOptions) => {
        reads.push(args);
        if (args[0] === "api") {
          assert.equal(options?.maxAgeSeconds, 0);
          return { stdout: JSON.stringify({ data: { node: now === null ? null : { body: now } } }), stderr: "" };
        }
        return { stdout: JSON.stringify({ number: 3, url: "https://github.com/o/r/issues/3", state: "OPEN", title: "t", body: "" }), stderr: "" };
      },
      write: async (args: string[]) => (writes.push(args), { stdout: "", stderr: "" }),
    },
    log: () => undefined,
  } as unknown as DaemonContext;
  const change = { repo: "o/r", kind: "issues", number: 3, id: "IC_1", body: "- [x] 前\r\n- [x] 後" };
  await commentEdit.run({ ...change, was: { bodyHash: textHash("- [ ] 前\r\n- [x] 後") } }, ctx);
  assert.deepEqual(reads, [commentBodyArgs("IC_1")]);
  assert.equal(writes.length, 1);

  // Edited elsewhere since: nothing is written, and the item is read anew, so that the screen's read after shows it.
  now = "- [ ] 前\r\n- [x] 後\r\n- [ ] 足した";
  await assert.rejects(commentEdit.run({ ...change, was: { bodyHash: textHash("- [ ] 前\r\n- [x] 後") } }, ctx), /画面に読み込んだあとに、GitHub でコメントが変わりました/);
  assert.equal(writes.length, 1);
  assert.deepEqual(reads.at(-1)?.slice(0, 3), ["issue", "view", "3"]);
  now = null;
  await assert.rejects(commentEdit.run({ ...change, was: { bodyHash: textHash("- [ ] 前\r\n- [x] 後") } }, ctx), /コメントが見つかりませんでした/);
  assert.equal(writes.length, 1);
});
