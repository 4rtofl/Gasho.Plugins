// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What an item's screen reads once it is open: the conversation, what is linked to it, its other tabs, and the lists
// its pickers offer.
import { execError } from "../../../test/daemon.ts";
import type { Scene, SceneAnswer, SceneCall, SceneRun } from "../../../test/samples.ts";
import { FAILURES, github, issueNode, notFound, NOW, pullNode, read, SECOND, sha, text, type Raw } from "./github.ts";

const start: { start: true } = { start: true };
/** The answer of one call. */
const gives = (op: string, params: Raw, answer: SceneAnswer | (SceneRun)): SceneCall =>
  read(op, { repo: "o/r", ...params }, { run: typeof answer === "function" ? answer : () => answer });
const graphql = (repository: unknown, more: Raw = {}) => text({ data: { ...more, repository } });
const refused = (op: string, valid: Raw, wrong: Record<string, unknown[]>): SceneCall[] =>
  Object.entries(wrong).flatMap(([key, values]) => values.map((v) => read(op, v === undefined ? Object.fromEntries(Object.entries(valid).filter(([k]) => k !== key)) : { ...valid, [key]: v })));
const valueOf = (args: string[], name: string) => args.find((a) => a.startsWith(`${name}=`))?.slice(name.length + 1);

const ITEM = { repo: "o/r", number: 7 };
const WRONG_ITEM = { repo: [undefined, "r", "--repo", "a/b/c"], number: [undefined, null, 0, 1.5, "x", 1e9 + 1] };

// ---- comments ----

const REACTIONS = ["THUMBS_UP", "THUMBS_DOWN", "LAUGH", "HOORAY", "CONFUSED", "HEART", "ROCKET", "EYES"];
const groups = (given: Record<string, [number, boolean, unknown[]?]> = {}, order = REACTIONS) =>
  order.map((content) => ({ content, viewerHasReacted: given[content]?.[1] ?? false, reactors: { totalCount: given[content]?.[0] ?? 0, nodes: given[content]?.[2] ?? [] } }));
const who = (login: string, more: Raw = {}) => ({ login, avatarUrl: `https://avatars.example.com/${login}?s=40`, ...more });
const comment = (n: number, over: Raw = {}) => ({
  id: `IC_${n}`,
  url: `https://github.com/o/r/issues/7#issuecomment-${n}`,
  author: who(`c${n}`, { __typename: "User" }),
  viewerDidAuthor: true,
  viewerCanUpdate: true,
  viewerCanDelete: true,
  reactionGroups: groups(),
  ...over,
});
const subject = (over: Raw = {}) =>
  graphql({ issueOrPullRequest: { id: "I_7", author: who("author", { __typename: "User" }), assignees: { nodes: [] }, reactionGroups: groups(), comments: { pageInfo: { hasPreviousPage: false, startCursor: null }, nodes: [] }, ...over } });
const page = (nodes: unknown[], before?: unknown) => ({ comments: { pageInfo: { hasPreviousPage: before !== undefined, startCursor: before ?? null }, nodes } });

const commentsScenes: Scene[] = [
  {
    name: "comments",
    about: "which comments bots wrote and gh's login may change, the reactions, the people's pictures, and older pages",
    now: NOW,
    calls: [
      start,
      gives(
        "comments",
        { number: 7, kind: "issues" },
        subject({
          author: who("app", { __typename: "Bot" }),
          assignees: { nodes: [who("assigned"), null, who("plain", { avatarUrl: "http://example.com/a.png" }), who("")] },
          reactionGroups: [...groups({ EYES: [1, false, [{ login: "hubot" }]], THUMBS_UP: [12, true, [{ login: "a" }, null, { login: 3 }, { login: "b" }]] }, [...REACTIONS].reverse()), { content: "ODD", reactors: { totalCount: 3 } }, null],
          ...page([
            comment(1, { reactionGroups: groups({ HEART: [2, true] }) }),
            comment(2, { author: who("bot", { __typename: "Bot" }), viewerDidAuthor: false }),
            comment(3, { viewerCanUpdate: false }),
            comment(4, { viewerCanDelete: false, author: null }),
            comment(5, { reactionGroups: null }),
            comment(6, { url: null }),
            comment(7, { id: "" }),
            null,
          ]),
        }),
      ),
      // No kind, or an issue's: no reviews are asked for. A pull request's, which "kind" says.
      gives("comments", { number: 7 }, subject({ author: null, assignees: null, reactionGroups: null, comments: null })),
      gives(
        "comments",
        { number: 7, kind: "pulls" },
        subject({
          reviewRequests: { nodes: [{ requestedReviewer: { combinedSlug: "o/core", avatarUrl: "https://avatars.example.com/t" } }, { requestedReviewer: who("asked") }, { requestedReviewer: null }, null] },
          reviews: {
            nodes: [
              { id: "PRR_1", url: "https://github.com/o/r/pull/7#pullrequestreview-1", author: who("reviewer"), comments: { totalCount: 3 }, reactionGroups: groups({ ROCKET: [1, false, [{ login: "a" }]] }) },
              { id: "PRR_2", url: null, author: null, comments: null, reactionGroups: null },
              { id: null, author: who("no-id") },
              null,
            ],
          },
        }),
      ),
      gives("comments", { number: 7, kind: "pulls" }, ({ args }) => {
        const before = valueOf(args, "before");
        const [nodes, cursor] = before === undefined ? [[201, 202], "c2"] : before === "c2" ? [[101], "c1"] : [[1, 2], undefined];
        return subject({ id: `at ${before}`, author: who("author", { avatarUrl: `https://avatars.example.com/${before}` }), ...page(nodes.map((n) => comment(n)), cursor), reviews: { nodes: [{ id: `PRR_${before}` }] } });
      }),
      // As many as the item's read keeps, and no older page.
      gives("comments", { number: 7 }, ({ args }) => {
        const from = valueOf(args, "before") === undefined ? 200 : 100;
        return subject(page(Array.from({ length: 100 }, (_, i) => ({ id: `IC_${from + i}`, url: `u${from + i}` })), `c${from}`));
      }),
      gives("comments", { number: 7 }, subject(page([], ""))),
      gives("comments", { number: 7 }, graphql({ issueOrPullRequest: null })),
      gives("comments", { number: 7 }, graphql({ issueOrPullRequest: { id: "" } })),
      gives("comments", { number: 7 }, notFound({ repository: { issueOrPullRequest: null } })),
      ...refused("comments", ITEM, { ...WRONG_ITEM, kind: [null, "", "issue"] }),
    ],
  },
];

const HUNK = ["@@ -10,5 +10,6 @@ function f() {", " a", "-b", "+B", "+C", " d", " e", "", " f", "\\ No newline at end of file", ""].join("\n");
const at = (m: number) => `2026-12-01T10:${String(m).padStart(2, "0")}:00Z`;
const lineComment = (n: number, review: string | null, login: string, over: Raw = {}) => ({
  url: `https://github.com/o/r/pull/7#discussion_r${n}`,
  body: `指摘 ${n}`,
  isMinimized: false,
  createdAt: at(n),
  author: who(login),
  pullRequestReview: { id: review, state: "COMMENTED" },
  ...over,
});
const PENDING = { pullRequestReview: { id: "PRR_P", state: "PENDING" } };
const thread = (over: Raw, comments: unknown[], totalCount: unknown = comments.length) => ({
  isResolved: false,
  isOutdated: false,
  path: "src/a.ts",
  line: 14,
  startLine: null,
  originalLine: 12,
  originalStartLine: null,
  diffSide: "RIGHT",
  startDiffSide: null,
  hunk: { nodes: [{ diffHunk: HUNK }] },
  comments: { totalCount, nodes: comments },
  ...over,
});
const threads = (nodes: unknown[]) => subject({ reviews: { nodes: ["PRR_A", "PRR_B", "PRR_C"].map((id) => ({ id, comments: { totalCount: 1 }, reactionGroups: [] })) }, reviewThreads: { nodes } });
const hunk = (diffHunk: unknown, over: Raw = {}) => thread({ hunk: { nodes: [{ diffHunk }] }, ...over }, [lineComment(1, "PRR_A", "a")]);
const range = (originalStartLine: number, startDiffSide: string | null) => ({ originalStartLine, startDiffSide });
const added = ["@@ -0,0 +1,30 @@", ...Array.from({ length: 30 }, (_, i) => `+line ${i + 1}`)].join("\n");

commentsScenes.push({
  name: "comments-threads",
  about: "the comments on lines of the code: under which review, and the end of the diff they are on",
  now: NOW,
  calls: [
    gives(
      "comments",
      { number: 7, kind: "pulls" },
      threads([
        // Outdated and resolved: on no line now, so the lines it was written on.
        thread({ path: "src/b.ts", isResolved: true, isOutdated: true, line: null, originalLine: 30, originalStartLine: 28, startDiffSide: "RIGHT" }, [lineComment(2, "PRR_A", "reviewer")]),
        // A reply of a review not yet submitted is not shown; one more reply is on GitHub only.
        thread({}, [lineComment(1, "PRR_A", "reviewer"), lineComment(5, "PRR_B", "author"), lineComment(6, "PRR_B", "author"), lineComment(8, "PRR_P", "me", PENDING)], 5),
        // Started by a review not read: under the first read review that is in it. On a line the diff takes away.
        thread({ path: "src/c.ts", diffSide: "LEFT" }, [lineComment(3, "PRR_OLD", "x"), lineComment(7, "PRR_C", "y")]),
        thread({ path: "src/d.ts" }, [lineComment(4, "PRR_P", "me", PENDING)]),
        thread({ path: "src/e.ts" }, [lineComment(4, "PRR_OLD", "x"), lineComment(4, null, "x")]),
        // On the whole file, or by the lines of now.
        thread({ path: "src/f.ts", line: null, originalLine: null, hunk: null }, [lineComment(9, "PRR_B", "x", { isMinimized: true })], null),
        thread({ path: "src/g.ts", startLine: 11, originalLine: null, originalStartLine: 3 }, [lineComment(10, "PRR_B", "x", { author: null, body: null })], 1),
        thread({ path: "src/h.ts", originalStartLine: 12 }, [lineComment(11, "PRR_B", "x", { url: "http://github.com/x" }), lineComment(12, "PRR_B", "x", { createdAt: "" }), null, lineComment(13, "PRR_B", "")]),
        thread({ path: "" }, [lineComment(1, "PRR_A", "x")]),
        thread({ path: "src/i.ts", comments: null }, []),
        null,
      ]),
    ),
    gives(
      "comments",
      { number: 7, kind: "pulls" },
      threads([
        hunk(HUNK),
        hunk(HUNK, range(11, "RIGHT")),
        hunk(HUNK, range(11, "LEFT")),
        hunk(HUNK, range(99, null)),
        hunk(HUNK, range(14, "RIGHT")),
        hunk(added, range(1, "RIGHT")),
        hunk(added, range(15, null)),
        hunk(`@@ -0,0 +1 @@\n+${"x".repeat(499)}😀${"x".repeat(10)}`),
        hunk("@@ -3 +4 @@\n-a\n+b"),
        ...["", "a\n+b", "@@ -x +1 @@\n+a", "@@ -1,2 +1,2 @\n+a", "@@ -1,2 +1,2 @@", null].map((h) => hunk(h)),
      ]),
    ),
    gives("comments", { number: 7, kind: "pulls" }, subject({ reviews: null, reviewThreads: null })),
  ],
});

// ---- events ----

const event = (__typename: string, createdAt: unknown, more: Raw = {}) => ({ __typename, createdAt, actor: { login: "a" }, ...more });
const timeline = (nodes: unknown) => graphql({ issueOrPullRequest: { timelineItems: { nodes } } });
const events: Scene = {
  name: "events",
  about: "the changes between the comments, and a merge that hides the close it comes with",
  now: NOW,
  calls: [
    gives(
      "events",
      { number: 7 },
      timeline([
        event("LabeledEvent", at(1), { label: { name: "bug", color: "d73a4a" } }),
        event("UnlabeledEvent", at(2), { label: { name: "色", color: "red" } }),
        event("LabeledEvent", at(3), { label: null }),
        event("LabeledEvent", at(3), { label: { name: "" } }),
        event("AssignedEvent", at(4), { assignee: { login: "b" } }),
        event("UnassignedEvent", at(5), { assignee: null, actor: null }),
        event("AssignedEvent", at(6), { assignee: {} }),
        event("ClosedEvent", at(7), { stateReason: "NOT_PLANNED" }),
        event("ReopenedEvent", at(8), { stateReason: "COMPLETED" }),
        event("ClosedEvent", at(9), { stateReason: "DUPLICATE" }),
        event("ClosedEvent", at(10), { stateReason: "ODD" }),
        event("OtherEvent", at(11)),
        event("ClosedEvent", null),
        null,
      ]),
    ),
    ...[
      [event("ClosedEvent", "2026-11-14T10:00:00Z"), event("ReopenedEvent", "2026-11-14T10:05:00Z"), event("ClosedEvent", "2026-11-14T18:20:41Z"), event("MergedEvent", "2026-11-14T18:20:42Z")],
      [event("MergedEvent", "2026-11-14T18:20:42Z"), event("ClosedEvent", "2026-11-14T18:21:42Z")],
      [event("MergedEvent", "2026-11-14T18:20:42Z"), event("ClosedEvent", "2026-11-14T18:21:43Z")],
      [event("ClosedEvent", "2026-11-14T18:20:42Z"), event("MergedEvent", "2026-11-14T18:20:42Z"), event("ReopenedEvent", "2026-11-14T18:20:43Z")],
      [event("ClosedEvent", "soon"), event("MergedEvent", "soon")],
    ].map((nodes) => gives("events", { number: 7 }, timeline(nodes))),
    gives("events", { number: 7 }, timeline(null)),
    gives("events", { number: 7 }, graphql({ issueOrPullRequest: null })),
    gives("events", { number: 7 }, notFound({ repository: { issueOrPullRequest: null } })),
    ...refused("events", ITEM, WRONG_ITEM),
  ],
};

// ---- what is linked to it ----

const linked = (number: number, over: Raw = {}, repo = "o/r") => ({ number, title: `t${number}`, state: "OPEN", stateReason: null, url: `https://github.com/${repo}/issues/${number}`, repository: { nameWithOwner: repo }, ...over });
const links: Scene = {
  name: "links",
  about: "what a pull request closes, linked by hand or by its words, and what closes an issue",
  now: NOW,
  calls: [
    gives(
      "links",
      { kind: "pulls", number: 7 },
      graphql({
        issueOrPullRequest: {
          manual: { nodes: [linked(12), linked(2, { state: "CLOSED", stateReason: "COMPLETED" }), linked(5, {}, "z/r"), null, linked(1, { url: "https://example.com/1" }), linked(1, { title: null })] },
          keyword: { nodes: [linked(2, { title: "other" }), linked(3, { repository: null }), linked(4, {}, "x/y"), linked(3, { stateReason: "NOT_PLANNED" }, "X/y"), linked(6, {}, "O/R")] },
        },
        open: { nodes: [{ number: 9, title: "nine" }, { number: 10 }, { title: "x" }, null, { number: 8, title: "" }] },
      }),
    ),
    gives("links", { kind: "pulls", number: 7 }, graphql({ issueOrPullRequest: { manual: null, keyword: {} }, open: null })),
    gives(
      "links",
      { kind: "issues", number: 7 },
      graphql({ issueOrPullRequest: { closedByPullRequestsReferences: { nodes: [linked(1, { isDraft: true }, "O/R"), linked(2, { state: "MERGED" }, "x/y"), linked(3, { state: "CLOSED" }), linked(4, { state: null, isDraft: false }), linked(5, { url: null }), null] } } }),
    ),
    gives("links", { kind: "issues", number: 7 }, graphql({ issueOrPullRequest: null })),
    gives("links", { kind: "issues", number: 7 }, graphql(null)),
    gives("links", { kind: "pulls", number: 7 }, graphql(null)),
    ...refused("links", { ...ITEM, kind: "pulls" }, { ...WRONG_ITEM, kind: [undefined, "pull"] }),
  ],
};

const sub = (number: number, over: Raw = {}) => ({ number, title: `t${number}`, state: "OPEN", stateReason: null, url: `https://github.com/o/r/issues/${number}`, repository: { nameWithOwner: "o/r" }, ...over });
const subIssues: Scene = {
  name: "sub-issues",
  now: NOW,
  calls: [
    gives(
      "sub-issues",
      { number: 7 },
      graphql({
        issue: {
          parent: sub(12, { repository: { nameWithOwner: "x/y" } }),
          subIssues: {
            nodes: [
              sub(13, { state: "CLOSED", stateReason: "NOT_PLANNED" }),
              sub(14, { state: "CLOSED" }),
              sub(15, { stateReason: "COMPLETED" }),
              sub(16, { state: "closed", stateReason: "DUPLICATE" }),
              sub(17, { url: "javascript:alert(1)" }),
              sub(18, { repository: null }),
              sub(19, { title: null }),
              sub(20, { number: null }),
              null,
            ],
          },
        },
      }),
    ),
    gives("sub-issues", { number: 7 }, graphql({ issue: { parent: null, subIssues: { nodes: [] } } })),
    gives("sub-issues", { number: 7 }, graphql({ issue: { parent: sub(1, { url: null }), subIssues: null } })),
    gives("sub-issues", { number: 7 }, graphql({ issue: null })),
    gives("sub-issues", { number: 7 }, notFound({ repository: { issue: null } }, "Could not resolve to an Issue with the number of 7.")),
    ...refused("sub-issues", ITEM, WRONG_ITEM),
  ],
};

// ---- stack ----

const OPENED = "2026-12-01T00:00:00Z";
const MERGED = "2026-12-10T00:00:00Z";
const LATER = "2026-12-20T00:00:00Z";
const oid = (branch: string) => `commit-of-${branch}`;
/** Its head commit is where branch() says its branch is, unless `more` says another. */
const pr = (number: number, head: string, base: string, state = "OPEN", more: Raw = {}) => ({
  number,
  title: `t${number}`,
  state,
  isDraft: false,
  url: `https://github.com/o/r/pull/${number}`,
  headRefName: head,
  baseRefName: base,
  isCrossRepository: false,
  createdAt: OPENED,
  mergedAt: state === "MERGED" ? MERGED : null,
  headRefOid: oid(head),
  ...more,
});
/** A parent's base branch, with the pull requests whose head it is. */
const branch = (name: string, ...pulls: unknown[]) => ({ baseRef: { name, target: { oid: oid(name) }, associatedPullRequests: { nodes: pulls } } });
const baseRef = (name: string, behindBy: unknown = 0) => ({ name, target: { oid: oid(name) }, compare: { behindBy } });
const stackOf = (number: number, base: string, repository: Raw) => gives("stack", { number, head: "c", base }, graphql({ defaultBranchRef: { name: "main" }, pullRequest: { isCrossRepository: false, createdAt: OPENED }, children: { nodes: [] }, parent: { nodes: [] }, ...repository }));
const release = (more: Raw = {}) => pr(90, "develop", "main", "MERGED", { ...branch("main"), ...more });
const stack: Scene = {
  name: "stack",
  about: "the parents from the default branch, the children, and where a merged parent went",
  now: NOW,
  calls: [
    // b had a merged pull request before the open one; a fork's branch of the same name is not a parent.
    stackOf(3, "b", {
      baseRef: baseRef("b", 2),
      parent: {
        nodes: [
          pr(9, "b", "x", "OPEN", { isCrossRepository: true, ...branch("x") }),
          pr(5, "b", "a", "MERGED", branch("a")),
          null,
          pr(2, "b", "a", "OPEN", { isDraft: true, ...branch("a", pr(1, "a", "main", "OPEN", branch("main"))) }),
          pr(6, "b", "a", "CLOSED", branch("a")),
        ],
      },
      children: { nodes: [pr(4, "c", "c2"), pr(7, "c", "c3", "CLOSED"), pr(8, "c", "c3", "OPEN", { url: "http://github.com/x" }), pr(8, "", "c3"), pr(8, "c", "c3", "OPEN", { title: null }), null] },
    }),
    // Merged, its branch deleted: it went into the head of the one still open, or into the root when none is.
    stackOf(3, "b", { baseRef: null, parent: { nodes: [pr(2, "b", "a", "MERGED", branch("a", pr(1, "a", "main", "OPEN", branch("main"))))] } }),
    ...[{ name: "x", associatedPullRequests: { nodes: [] } }, null].map((root) =>
      stackOf(3, "b", { baseRef: null, parent: { nodes: [pr(2, "b", "a", "MERGED", branch("a", pr(1, "a", "x", "MERGED", { baseRef: root })))] } }),
    ),
    // A long-lived base merged into the default branch and used since, by a commit or by a pull request into it.
    ...[
      [OPENED, release({ headRefOid: "before" })],
      [LATER, release()],
      [OPENED, release()],
      ["", release({ mergedAt: null })],
    ].map(([createdAt, parent]) => stackOf(95, "develop", { pullRequest: { isCrossRepository: false, createdAt }, baseRef: baseRef("develop"), parent: { nodes: [parent] } })),
    ...[OPENED, LATER].map((createdAt) =>
      stackOf(95, "b", { baseRef: baseRef("b"), parent: { nodes: [pr(94, "b", "develop", "OPEN", { createdAt, ...branch("develop", release({ headRefOid: createdAt === OPENED ? "before" : oid("develop") })) })] } }),
    ),
    // Deleted: its commits are in main, whenever this one was made.
    stackOf(3, "b", { pullRequest: { isCrossRepository: false, createdAt: LATER }, baseRef: null, parent: { nodes: [pr(2, "b", "main", "MERGED", branch("main"))] } }),
    // Based on each other, or on itself.
    stackOf(1, "b", { baseRef: baseRef("b"), parent: { nodes: [pr(2, "b", "a", "OPEN", branch("a", pr(1, "a", "b", "OPEN", branch("b"))))] } }),
    // Past the parents read: no pull requests of the branch.
    stackOf(3, "b", { baseRef: baseRef("b"), parent: { nodes: [pr(2, "b", "a", "OPEN", { baseRef: { name: "a", target: { oid: oid("a") } } })] } }),
    // From a fork: not compared, and its head is no branch here.
    stackOf(3, "main", { pullRequest: { isCrossRepository: true }, baseRef: baseRef("main", 40), children: { nodes: [pr(4, "x", "c")] } }),
    stackOf(3, "main", { defaultBranchRef: null, pullRequest: null, baseRef: baseRef("main", null), children: null, parent: null }),
    // A head that GitHub cannot compare is NOT_FOUND; a repository that cannot be read is a failure.
    gives("stack", { number: 3, head: "c", base: "main" }, notFound({ repository: { defaultBranchRef: { name: "main" }, pullRequest: { isCrossRepository: false }, baseRef: { name: "main", compare: null }, parent: { nodes: [] } } }, "Could not resolve head ref c.")),
    gives("stack", { number: 3, head: "c", base: "main" }, notFound({ repository: null }, "Could not resolve to a Repository with the name 'o/r'.")),
    gives("stack", { number: 3, head: 'c"}}', base: "日本/語" }, graphql({})),
    ...refused("stack", { ...ITEM, head: "c", base: "main" }, { ...WRONG_ITEM, head: [undefined, null, "", "a b", "-x"], base: [undefined, "", "a..b", 3] }),
  ],
};

// ---- projects ----

const ref = (id: string, more: Raw = {}) => ({ id, number: 1, title: id, url: `https://github.com/orgs/o/projects/${id}`, closed: false, viewerCanUpdate: true, ...more });
const field = (id: string, dataType: string, more: Raw = {}) => ({ id, name: `${id} の名前`, dataType, ...more });
const value = (kind: string, id: string | null, more: Raw) => ({ __typename: `ProjectV2ItemField${kind}Value`, field: { id }, ...more });
const lacksScope = (scope: string) =>
  execError({ stderr: `gh: Your token has not been granted the required scopes to execute this query. The 'projectItems' field requires one of the following scopes: ['${scope}'], but your token has only been granted the: ['gist', 'read:org', 'repo'] scopes.\n` });
const projects: Scene = {
  name: "projects",
  about: "the projects it is in with their fields' values, and those it can be put in",
  now: NOW,
  calls: [
    gives(
      "projects",
      { number: 7 },
      graphql(
        {
          issueOrPullRequest: {
            id: "I_1",
            projectItems: {
              nodes: [
                {
                  id: "PVTI_1",
                  project: {
                    ...ref("in", { viewerCanUpdate: false, closed: true }),
                    fields: {
                      nodes: [
                        field("F_title", "TITLE"),
                        field("F_status", "SINGLE_SELECT", { options: [{ id: "o1", name: "Todo", color: "GREEN" }, { id: "o2" }, { id: "" }, null] }),
                        field("F_none", "SINGLE_SELECT"),
                        field("F_due", "DATE"),
                        field("F_size", "NUMBER"),
                        field("F_whole", "NUMBER"),
                        field("F_memo", "TEXT", { name: null }),
                        field("F_sprint", "ITERATION"),
                        field("F_unset", "TEXT"),
                        field("", "TEXT"),
                        null,
                      ],
                    },
                  },
                  fieldValues: {
                    nodes: [
                      value("Text", "F_title", { text: "題" }),
                      value("SingleSelect", "F_status", { optionId: "o1", name: "Todo" }),
                      value("SingleSelect", "F_none", { optionId: "o9" }),
                      value("Date", "F_due", { date: "2026-11-20T00:00:00Z" }),
                      value("Number", "F_size", { number: 3.5 }),
                      value("Number", "F_whole", { number: 1 }),
                      value("Number", "F_whole", { number: 0 }),
                      value("Text", "F_memo", { text: "" }),
                      value("Iteration", "F_sprint", { iterationId: "i1", title: "Sprint 1" }),
                      value("Date", "F_unset", { date: null }),
                      value("Text", null, { text: "x" }),
                      value("Label", "F_unset", { text: "x" }),
                      null,
                    ],
                  },
                },
                { id: "PVTI_2", project: ref("bare") },
                { id: "PVTI_3", project: ref("bad", { url: "http://example.com" }) },
                { id: null, project: ref("bad") },
                null,
              ],
            },
          },
          owner: { projectsV2: { nodes: [ref("mine"), ref("closed", { closed: true }), ref("read-only", { viewerCanUpdate: false }), ref("untitled", { title: null }), null] } },
          projectsV2: { nodes: [ref("linked"), ref("bare")] },
        },
        { viewer: { projectsV2: { nodes: [ref("mine"), ref("in")] } } },
      ),
    ),
    gives("projects", { number: 7 }, graphql({ issueOrPullRequest: { id: "I_1", projectItems: null }, owner: null, projectsV2: null }, { viewer: null })),
    gives("projects", { number: 7 }, graphql({ issueOrPullRequest: {} })),
    ...["read:project", "project", "read:org"].map((scope) => gives("projects", { number: 7 }, lacksScope(scope))),
    ...refused("projects", ITEM, WRONG_ITEM),
  ],
};

// ---- mergeable ----

const pullOf = (pull: Raw, repo: Raw = {}) =>
  graphql({
    mergeCommitAllowed: true,
    squashMergeAllowed: true,
    rebaseMergeAllowed: false,
    autoMergeAllowed: true,
    deleteBranchOnMerge: false,
    viewerDefaultMergeMethod: "SQUASH",
    ...repo,
    pullRequest: { isDraft: false, mergeable: "MERGEABLE", mergeStateStatus: "CLEAN", reviewDecision: null, canBeRebased: true, isCrossRepository: false, headRefOid: sha("a"), baseRefName: "main", headRef: { name: "feat/25-merge" }, ...pull },
  });
const contexts = (...nodes: unknown[]) => ({ commits: { nodes: [{ commit: { statusCheckRollup: { contexts: { nodes } } } }] } });
const check = (name: string, conclusion: string | null, more: Raw = {}) => ({ __typename: "CheckRun", name, status: "COMPLETED", conclusion, isRequired: true, ...more });
const run = (more: Raw = {}, workflow = "CI", on = "pull_request") => check("test", "SUCCESS", { startedAt: "2026-12-22T16:47:39Z", checkSuite: { workflowRun: { event: on, workflow: { name: workflow } } }, ...more });
const cancelled = run({ conclusion: "CANCELLED", startedAt: "2026-12-22T16:32:59Z" });
const merges = (pull: Raw, repo: Raw = {}) => gives("mergeable", { number: 7 }, pullOf(pull, repo));
const mergeable: Scene = {
  name: "mergeable",
  about: "what keeps a pull request from being merged, and how it can be",
  now: NOW,
  calls: [
    merges({}),
    merges({ isCrossRepository: true, canBeRebased: false, headRefOid: "abc", baseRefName: "", isMergeQueueEnabled: true, isInMergeQueue: true }, { viewerDefaultMergeMethod: "REBASE", deleteBranchOnMerge: true, autoMergeAllowed: false }),
    merges({ headRef: null }, { rebaseMergeAllowed: true, mergeCommitAllowed: false, viewerDefaultMergeMethod: null }),
    merges({
      mergeStateStatus: "BLOCKED",
      ...contexts(
        check("build", "FAILURE"),
        check("skipped", "SKIPPED"),
        check("neutral", "NEUTRAL"),
        check("stale", "STALE"),
        check("running", null, { status: "IN_PROGRESS" }),
        { __typename: "StatusContext", context: "ci/deploy", state: "PENDING", isRequired: true },
        { __typename: "StatusContext", context: "ci/ok", state: "SUCCESS", isRequired: true },
        { __typename: "StatusContext", context: "ci/error", state: "ERROR", isRequired: true },
        { __typename: "StatusContext", context: "ci/other", state: "FAILURE", isRequired: false },
        check("lint", "FAILURE", { isRequired: false }),
        check("slow", null, { status: "QUEUED", isRequired: false }),
        check("", "FAILURE"),
        null,
      ),
    }),
    ...[
      [cancelled, run()],
      [run(), cancelled],
      [cancelled, run({ conclusion: "FAILURE" })],
      [cancelled, run({ status: "IN_PROGRESS", conclusion: null })],
      [run(), run({ status: "QUEUED", conclusion: null, startedAt: null })],
      [cancelled, run({}, "CI", "push")],
      [cancelled, run({}, "Release")],
      [{ ...cancelled, isRequired: false }, run({ isRequired: false })],
    ].map((nodes) => merges(contexts(...nodes))),
    merges({ isDraft: true }),
    merges({ mergeable: "CONFLICTING", mergeStateStatus: "UNKNOWN" }),
    merges({ mergeStateStatus: "DIRTY", isDraft: true }),
    merges({ mergeStateStatus: "BLOCKED", reviewDecision: "CHANGES_REQUESTED" }),
    merges({ mergeStateStatus: "BLOCKED", reviewDecision: "REVIEW_REQUIRED" }),
    merges({ mergeStateStatus: "BLOCKED", reviewDecision: "APPROVED" }),
    merges({ reviewDecision: "CHANGES_REQUESTED" }),
    merges({ mergeStateStatus: "BEHIND" }),
    merges({ mergeStateStatus: "BLOCKED" }),
    merges({ viewerCanEnableAutoMerge: true, commits: { nodes: [] } }),
    merges({ viewerCanDisableAutoMerge: true, autoMergeRequest: { mergeMethod: "SQUASH", enabledAt: "2026-11-15T00:00:00Z", enabledBy: { login: "a" } } }),
    merges({ autoMergeRequest: { mergeMethod: "MERGE", enabledAt: null, enabledBy: null } }),
    merges({ autoMergeRequest: { mergeMethod: "ODD" } }),
    gives("mergeable", { number: 7 }, graphql({ pullRequest: null })),
    gives("mergeable", { number: 7 }, graphql(null)),
    ...refused("mergeable", ITEM, WRONG_ITEM),
  ],
};

// ---- files and log ----

const file = (filename: unknown, more: Raw = {}) => ({ filename, status: "modified", additions: 1, deletions: 2, ...more });
/** Pages of so many files, by the page asked for. */
const pages =
  (...lengths: number[]) =>
  ({ args }: Parameters<SceneRun>[0]) => {
    const n = Number(/&page=(\d+)$/.exec(args[1] ?? "")?.[1]);
    return text(Array.from({ length: lengths[n - 1] ?? 0 }, (_, i) => ({ filename: `${n}/${i}` })));
  };
const files: Scene = {
  name: "files",
  now: NOW,
  calls: [
    gives(
      "files",
      { number: 7 },
      text([
        file("README.md"),
        file("新しい.ts", { status: "added", previous_filename: "x" }),
        file("a/copy.ts", { status: "copied", previous_filename: "a/new.ts" }),
        file("a/gone.ts", { status: "removed" }),
        file("b/moved.ts", { status: "renamed", previous_filename: "a/moved.ts" }),
        file("b/moved2.ts", { status: "renamed", previous_filename: "" }),
        file("run.sh", { status: "changed", additions: null, deletions: "3" }),
        file("x", { status: null }),
        file(""),
        file(3),
        null,
      ]),
    ),
    gives("files", { number: 7 }, "{}"),
    // As many as 3 pages, and no page after one that is not full.
    gives("files", { number: 7 }, pages(100, 3)),
    gives("files", { number: 7 }, ({ args }) => (args[1]?.endsWith("&page=1") ? text(Array.from({ length: 100 }, (_, i) => file(i ? `${i}` : ""))) : "[]")),
    gives("files", { number: 7 }, ({ args }) => (args[1]?.endsWith("&page=1") ? pages(100)({ args } as Parameters<SceneRun>[0]) : execError({ stderr: "gh: Server Error (HTTP 502)\n" }))),
    ...refused("files", ITEM, WRONG_ITEM),
  ],
};
const filesFull: Scene = { name: "files-full", about: "300 files, and no fourth page", now: NOW, calls: [gives("files", { number: 7 }, pages(100, 100, 100))] };

const stamped = (...lines: string[]) => lines.map((l, i) => `2026-11-15T01:00:${String(i % 60).padStart(2, "0")}.1234567Z ${l}`);
const FAILED = stamped(
  "Current runner version: '2.338.2'",
  "##[group]Run npm ci",
  "npm ci",
  "##[endgroup]",
  "added 120 packages",
  "##[group]Run npm test",
  "npm test",
  "##[endgroup]",
  "\u001b[31mnot ok 1 - adds\u001b[0m",
  "##[group]Details",
  "##[warning]slow",
  "##[debug]x",
  "##[error]Process completed with exit code 1.",
  "Post job cleanup.",
  "##[group]Run after",
);
const logs = (answer: SceneAnswer | (SceneRun), job: unknown = 132549714426) => gives("log", { job }, answer);
const log: Scene = {
  name: "log",
  about: "the end of a job's log, up to its last error",
  now: NOW,
  calls: [
    logs(`\uFEFF${FAILED.join("\n")}\n`),
    logs(FAILED.join("\r\n")),
    logs(stamped("one", "two", "three", "", "  ", "\u3000").join("\n")),
    logs(["2026-11-15T01:00:00Z a", "2026-11-15T01:00:00Z  b", "2026-11-15T01:00:00.Z c", "2026-11-15 01:00:00Z d", "x 2026-11-15T01:00:00Z e", "2026-11-15T01:00:00Zf", "g\r", "\u001b[1;31m##[error]h\u001b[K", "\u001b[?25li\u001b]0;j\u0007", "##[Error]k", "##[error", "##[]l"].join("\n")),
    logs(""),
    logs("\n\n"),
    // Cut to 100 lines, whose first is not a step's.
    logs(stamped("##[group]Run long", ...Array.from({ length: 120 }, (_, i) => `line ${i}`), "##[error]end").join("\n")),
    logs(stamped("##[group]Run long", ...Array.from({ length: 98 }, (_, i) => `line ${i}`), "##[error]end").join("\n")),
    // A long line is cut between characters as shown.
    logs(stamped(`##[error]${"x".repeat(999)}😀 rest`, `${"x".repeat(1000)}`, `${"x".repeat(998)}e\u0301\u0301 rest`, `${"x".repeat(995)}👨‍👩‍👧 rest`, `${"あ".repeat(1001)}`).join("\n")),
    logs(stamped(`${"x".repeat(1000)}`, `${"x".repeat(998)}e\u0301\u0301 rest`, `${"x".repeat(995)}👨‍👩‍👧 rest`, `${"あ".repeat(1001)}`).join("\n")),
    // An older gh does not know the flag.
    logs(({ args }) => (args.includes("--allow-escape-sequences") ? execError({ stderr: "Unknown flag: --allow-escape-sequences\n\nUsage:  gh api <endpoint> [flags]\n" }) : FAILED.join("\n"))),
    logs(({ args }) => (args.includes("--allow-escape-sequences") ? execError({ stderr: "unknown flag: --allow-escape-sequences\n" }) : execError({ stderr: "gh: Not Found (HTTP 404)\n" }))),
    ...[{ stderr: "gh: Not Found (HTTP 404)\n" }, { stderr: "gh: Gone (HTTP 410)\n" }, { stderr: "gh: Server Error (HTTP 500)\n" }, { tooLarge: true }, { killed: true }].map((o) => logs(execError(o))),
    ...refused("log", { repo: "o/r", job: 5 }, { repo: WRONG_ITEM.repo, job: [undefined, null, 0, -1, 1.5, "5", 2 ** 53] }),
  ],
};

// ---- the lists of the pickers ----

const NAMES = { nodes: [{ name: "bug", color: "d73a4a" }, { name: "色", color: "red" }, { name: "" }, { color: "ffffff" }, null, { name: "z" }] };
const lists: Scene = {
  name: "lists",
  about: "branches, people, labels and milestones to pick from",
  now: NOW,
  calls: [
    gives("branches", {}, graphql({ refs: { nodes: [{ name: "a" }, { name: "" }, { name: 3 }, null, { name: "b/日本" }], pageInfo: { hasNextPage: true } } })),
    gives("branches", { query: "  feat/\u3000" }, graphql({ refs: { nodes: [], pageInfo: { hasNextPage: false } } })),
    gives("branches", { query: "x".repeat(250) }, graphql({ refs: null })),
    gives("branches", {}, graphql(null)),
    ...refused("branches", { repo: "o/r", query: "" }, { repo: WRONG_ITEM.repo, query: [null, 3, "x".repeat(251)] }),
    gives("assignable", { query: " a " }, graphql({ assignableUsers: { totalCount: 4, nodes: [{ login: "a" }, { login: "" }, null, {}, { login: "b" }] } })),
    gives("assignable", { query: "" }, graphql({ assignableUsers: { totalCount: 2, nodes: [{ login: "a" }, { login: "b" }] } })),
    gives("assignable", { query: "a" }, graphql({ assignableUsers: { totalCount: null, nodes: null } })),
    gives("assignable", { query: "a" }, graphql({})),
    ...refused("assignable", { repo: "o/r", query: "" }, { repo: ["r"], query: [undefined, null, "あ".repeat(101)] }),
    gives("labels", { query: "b" }, graphql({ labels: { totalCount: 4, ...NAMES } })),
    gives("labels", { query: "b" }, graphql({ labels: { totalCount: 3, ...NAMES } })),
    gives("labels", { query: "" }, graphql({ labels: null })),
    ...refused("labels", { repo: "o/r", query: "" }, { repo: ["r"], query: [undefined, 3, "x".repeat(101)] }),
    gives(
      "milestones",
      {},
      text([
        { number: 1, title: "none", due_on: null },
        { number: 2, title: "near", due_on: "2026-12-25T08:00:00Z" },
        { number: 3, title: "empty", due_on: "" },
        { number: 4, title: "far", due_on: "2027-12-25T08:00:00Z" },
        { number: 5, title: "" },
        { number: null, title: "x" },
        null,
      ]),
    ),
    gives("milestones", { fresh: true }, "[]"),
    { ...gives("milestones", {}, "[]"), settings: { refreshSeconds: 120 } },
    { ...gives("labels", { query: "b" }, graphql({})), settings: { refreshSeconds: 0 } },
    ...refused("milestones", { repo: "o/r" }, { repo: WRONG_ITEM.repo }),
  ],
};

const meta =
  (labels: SceneAnswer, assignees: SceneAnswer, me: SceneAnswer) =>
  ({ args }: Parameters<SceneRun>[0]) =>
    args[0] === "label" ? labels : args[1] === "user" ? me : assignees;
const people = (n: number) => text(Array.from({ length: n }, (_, i) => ({ login: `u${i}` })));
const picks: Scene = {
  name: "meta",
  about: "a repository's labels and people, gh's own login, and where an issue can move to",
  now: NOW,
  calls: [
    gives("meta", {}, meta(text(NAMES.nodes), text([{ login: "a" }, { login: "" }, null, { login: "b" }]), text({ login: "me" }))),
    gives("meta", {}, meta("[]", "[]", "{}")),
    gives("meta", {}, meta("[]", "[]", execError({ stderr: "gh: Not Found (HTTP 404)\n" }))),
    gives("meta", {}, meta(text(Array.from({ length: 200 }, (_, i) => ({ name: `l${i}` }))), people(100), "")),
    gives("meta", {}, meta(text(Array.from({ length: 199 }, (_, i) => ({ name: `l${i}` }))), people(99), "null")),
    gives("meta", {}, meta(execError({ stderr: "gh: Not Found (HTTP 404)\n" }), "[]", "{}")),
    gives("meta", {}, meta("[]", execError({ stderr: "gh: Forbidden (HTTP 403)\n" }), "{}")),
    ...refused("meta", { repo: "o/r" }, { repo: WRONG_ITEM.repo }),
  ],
};
const repo = (nameWithOwner: unknown, more: Raw = {}) => ({ nameWithOwner, hasIssuesEnabled: true, isArchived: false, viewerPermission: "WRITE", visibility: "PUBLIC", ...more });
const OTHERS = [
  repo("o/zeta"),
  repo("o/Alpha", { viewerPermission: "ADMIN" }),
  repo("o/alpha-2", { viewerPermission: "maintain", visibility: "PRIVATE" }),
  repo("o/Beta_x", { visibility: "INTERNAL" }),
  repo("o/beta.x", { visibility: null }),
  repo("o/archived", { isArchived: true }),
  repo("o/no-issues", { hasIssuesEnabled: false }),
  repo("o/read", { viewerPermission: "READ" }),
  repo("o/triage", { viewerPermission: "TRIAGE" }),
  repo("o/none", { viewerPermission: null }),
  repo(null),
  null,
];
picks.calls.push(
  gives("transfer-targets", {}, text([repo("O/R"), ...OTHERS])),
  gives("transfer-targets", {}, text([...OTHERS, repo("o/r", { visibility: "PRIVATE" })])),
  gives("transfer-targets", {}, text(OTHERS)),
  gives("transfer-targets", {}, "[]"),
  ...refused("transfer-targets", { repo: "o/r" }, { repo: WRONG_ITEM.repo }),
  ...[{ locked: true, reason: "off-topic" }, { locked: true, reason: "too heated" }, { locked: true, reason: "resolved" }, { locked: true, reason: "spam" }, { locked: true, reason: "odd" }, { locked: true, reason: null }, { locked: false, reason: "spam" }, {}, null].map((r) =>
    gives("locked", { number: 7 }, text(r)),
  ),
  ...refused("locked", ITEM, WRONG_ITEM),
);

// ---- how old an answer may be, and failures ----

const EACH: [string, Raw][] = [
  ["comments", { number: 7 }],
  ["events", { number: 7 }],
  ["links", { number: 7, kind: "pulls" }],
  ["sub-issues", { number: 7 }],
  ["stack", { number: 7, head: "c", base: "main" }],
  ["projects", { number: 7 }],
  ["mergeable", { number: 7 }],
  ["files", { number: 7 }],
  ["locked", { number: 7 }],
  ["log", { job: 5 }],
  ["branches", {}],
  ["assignable", { query: "a" }],
  ["labels", { query: "a" }],
  ["milestones", {}],
  ["meta", {}],
  ["transfer-targets", {}],
];
const failing = () => execError({ stderr: "HTTP 502: Bad Gateway (https://api.github.com/graphql)\n" });
const reads: Scene = {
  name: "reads-age",
  about: "the parts of an item read again only when the item changed, and what each says when gh fails",
  now: NOW,
  calls: [
    start,
    ...EACH.map(([op, p]) => gives(op, p, failing)),
    ...EACH.map(([op, p]) => gives(op, { ...p, fresh: true }, failing)),
    // Known since the read of the worktree's items.
    read("items", { repo: "o/r", worktree: "/w", branch: "feat/7-x" }, { now: NOW + SECOND, run: github({ pulls: { "feat/7-x": [pullNode(8)] }, named: { 7: issueNode(7) } }) }),
    ...EACH.map(([op, p], i) => ({ ...gives(op, p, failing), now: NOW + (21 + i) * SECOND })),
    { ...read("fresh", { repo: "o/r" }), now: NOW + 40 * SECOND },
    ...EACH.map(([op, p]) => ({ ...gives(op, p, failing), now: NOW + 43 * SECOND })),
  ],
};
const failures: Scene = {
  name: "reads-failures",
  about: "gh's failures in the words for the person",
  now: NOW,
  calls: FAILURES.flatMap((e) => [gives("events", { number: 7 }, e), gives("log", { job: 5 }, e), gives("projects", { number: 7 }, e)]),
};

export default [...commentsScenes, events, links, subIssues, stack, projects, mergeable, files, filesFull, log, lists, picks, reads, failures] satisfies Scene[];
