// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the head of an item's screen reads, and the tabs: items, item, fresh, status, news, seen, merged, card, images.
import { execError } from "../../../test/daemon.ts";
import type { Scene, SceneCall } from "../../../test/samples.ts";
import { FAILURES, github, HOUR, issueNode, MINUTE, notFound, NOW, pullNode, read, SECOND, sha, text, write, type Has, type Raw } from "./github.ts";

const start: { start: true } = { start: true };
const at = (ms: number) => ({ now: NOW + ms });
const items = (params: Raw = {}, over: Partial<SceneCall> = {}) => read("items", { repo: "o/r", worktree: "/w", ...params }, over);
const item = (kind: string, number: unknown, params: Raw = {}, over: Partial<SceneCall> = {}) => read("item", { repo: "o/r", kind, number, ...params }, over);
const refused = (op: string, valid: Raw, wrong: Record<string, unknown[]>): SceneCall[] => Object.entries(wrong).flatMap(([key, values]) => values.map((v) => read(op, v === undefined ? Object.fromEntries(Object.entries(valid).filter(([k]) => k !== key)) : { ...valid, [key]: v })));

const REPOS = [undefined, null, 3, "", "r", "--repo", "-R/x", "a/b c", "a/b/c", `${"a".repeat(101)}/b`, "é/b"];
const NUMBERS = [undefined, null, 0, -1, 1.5, 1e9 + 1, "", "x", "1.5", true, [3]];

// ---- items ----

const listing = (path: string, head: string, branch?: string) => [`worktree ${path}`, `HEAD ${head}`, branch ? `branch refs/heads/${branch}` : "detached", ""];
const odd = [
  null,
  "text",
  pullNode(35, { url: "javascript:alert(1)" }),
  pullNode(34, { title: null }),
  pullNode(33, { number: "33" }),
  pullNode(32, { isDraft: true, state: "open" }),
  pullNode(31, { state: "CLOSED", stateReason: "COMPLETED" }),
  pullNode(29, { state: "ODD" }),
];

const itemsScenes: Scene[] = [
  {
    name: "items",
    about: "the pull requests of a branch and the number it is named after, as GitHub has them",
    now: NOW,
    run: github({
      pulls: { "feat/30-tabs": [pullNode(36, { isDraft: true, title: "タブを足す" }), ...odd], main: [], "a/b": [pullNode(1)] },
      named: {
        30: issueNode(30, { state: "CLOSED", stateReason: "NOT_PLANNED" }),
        31: issueNode(31, { state: "CLOSED", stateReason: "DUPLICATE" }),
        32: issueNode(32, { state: "CLOSED", stateReason: "COMPLETED" }),
        33: issueNode(33, { stateReason: "REOPENED" }),
        34: pullNode(34, { state: "MERGED" }),
        35: issueNode(35, { url: "http://github.com/o/r/issues/35" }),
      },
    }),
    calls: [
      start,
      items({ branch: "feat/30-tabs" }),
      items({ branch: "main" }),
      items({ branch: "a/b" }),
      items(),
      items({ branch: "" }),
      items({ branch: null }),
      ...[31, 32, 33, 34, 35].map((n) => items({ branch: `fix/${n}-x` })),
      // No number: another shape of name, or one past the largest.
      ...["feat/30", "Feat/30-x", "a1/30-x", "feat/x30-x", "feat/0-x", "feat/1000000001-x", "feat/30-"].map((branch) => items({ branch })),
      items({ branch: "main", fresh: true }),
      items({ branch: "main", fresh: "yes" }),
    ],
  },
  {
    name: "items-refused",
    now: NOW,
    calls: [
      start,
      ...refused("items", { repo: "o/r", worktree: "/w", branch: "main" }, { repo: REPOS, worktree: [undefined, null, 3, "", "w", `/${"w".repeat(1000)}`], branch: [3, "--upload-pack=x", "a..b", "a b", "a~b", "a^b", "a:b", "a?b", "a*b", "a[b", "a\\b", "a@{b", "a\u3000b", "a\0b", "x".repeat(251)] }),
    ],
  },
  { name: "items-failures", now: NOW, calls: [start, ...FAILURES.map((e) => items({ branch: "main" }, { run: () => e }))] },
  {
    name: "items-not-there",
    about: "a number GitHub does not have is left out of the query for 10 minutes; a repository it cannot read fails",
    now: NOW,
    calls: [
      start,
      items({ branch: "feat/30-x" }, { run: github({}) }),
      items({ branch: "feat/30-x" }, { ...at(9 * MINUTE), run: github({ pulls: { "feat/30-x": [pullNode(31)] } }) }),
      items({ repo: "o/other", branch: "feat/30-x" }, { run: github({ named: { 30: issueNode(30) } }) }),
      items({ branch: "feat/30-x" }, { ...at(10 * MINUTE), run: github({ named: { 30: issueNode(30) } }) }),
      items({ repo: "o/private", branch: "feat/7-x" }, { run: () => notFound({ repository: null }, "Could not resolve to a Repository with the name 'o/private'.") }),
      items({ repo: "o/private", branch: "feat/7-x" }, { run: github({ named: { 7: issueNode(7) } }) }),
      // Failures whose output is no answer.
      items({ branch: "main" }, { run: () => execError({ stdout: '{"data": "NOT_FOUND"', stderr: "gh: odd\n" }) }),
      items({ branch: "main" }, { run: () => execError({ stdout: '{"data":{"repository":{}},"errors":[]}', stderr: "gh: odd\n" }) }),
      items({ branch: "main" }, { run: () => execError({ stdout: '{"data":{"repository":{}},"errors":[{"type":"NOT_FOUND"}]}', stderr: "gh: odd\n" }) }),
    ],
  },
  {
    name: "items-head",
    about: "a merged pull request is the worktree's only at its HEAD, which git tells in a folder of Gasho's; a fork's never is",
    now: NOW,
    folders: ["/r/", "/w-own", "/elsewhere", "/broken", "/odd"],
    run: github({
      pulls: {
        "feat/5-x": [
          pullNode(9, { isCrossRepository: true }),
          pullNode(8, { state: "MERGED", isCrossRepository: true }),
          pullNode(7, { headRefOid: sha("c") }),
          pullNode(6, { state: "MERGED", headRefOid: sha("b") }),
          pullNode(5, { state: "MERGED", headRefOid: sha("a").toUpperCase() }),
          pullNode(4, { state: "CLOSED", headRefOid: sha("d") }),
          pullNode(3, { state: "merged", headRefOid: null }),
        ],
      },
      named: { 5: issueNode(5) },
      git: {
        "/r": [...listing("/r", sha("e"), "main"), ...listing("/r-feat/", sha("a"), "feat/5-x"), ...listing("/r-x", sha("b")), "worktree /r-odd", "HEAD abc", "branch refs/heads/feat/5-x", ""].join("\n"),
        "/w-own": listing("/w-own", sha("b"), "feat/5-x").join("\n"),
        "/odd": "",
      },
    }),
    calls: [
      start,
      items({ branch: "feat/5-x", worktree: "/r-feat", repoDir: "/r" }),
      items({ branch: "feat/5-x", worktree: "/r-feat//", repoDir: "/r//" }),
      items({ branch: "feat/5-x", worktree: "/r-x", repoDir: "/r" }),
      items({ branch: "feat/5-x", worktree: "/r-odd", repoDir: "/r" }),
      items({ branch: "feat/5-x", worktree: "/r-gone", repoDir: "/r" }),
      items({ branch: "feat/5-x", worktree: "/w-own" }),
      items({ branch: "feat/5-x", worktree: "/w-own", repoDir: "/r" }),
      items({ branch: "feat/5-x", worktree: "/w-own", repoDir: "/broken" }),
      items({ branch: "feat/5-x", worktree: "/w2", repoDir: "/broken" }),
      items({ branch: "feat/5-x", worktree: "/w2", repoDir: "/odd" }),
      items({ branch: "feat/5-x", worktree: "/w2", repoDir: "/not-of-gasho" }),
      items({ branch: "feat/5-x", worktree: "/w3", repoDir: 3 }),
      items({ branch: "feat/5-x", worktree: "/w3" }),
      // No branch: nothing to compare.
      items({ worktree: "/r-feat", repoDir: "/r" }),
    ],
  },
  {
    name: "items-kept",
    about: "worktrees.json: when each worktree was shown, written at most every 10 minutes; why one was not removed stays with its branch",
    now: NOW,
    files: {
      "worktrees.json": {
        worktrees: {
          "/w": { repo: "o/r", branch: "feat/7", seenAt: NOW - HOUR, repoDir: "/r", notRemoved: { problem: "未コミットの変更が 1 件あります。", at: NOW - HOUR } },
          "/old": { repo: "o/r", branch: "feat/8", added: [8], seenAt: 5 },
          "/odd": { repo: "o/r", branch: 3, seenAt: "12", repoDir: null, notRemoved: { problem: "x" } },
          "/odd2": { repo: "o/r", seenAt: "soon", notRemoved: "x" },
          "/none": { branch: "x" },
          "/null": null,
        },
      },
    },
    run: github({}),
    calls: [
      start,
      items({ branch: "feat/7" }),
      items({ branch: "feat/7" }, at(9 * MINUTE)),
      items({ branch: "feat/7" }, at(10 * MINUTE)),
      items({ branch: "feat/7", repoDir: "/r2" }, at(11 * MINUTE)),
      items({ branch: "feat/7", repoDir: "" }, at(12 * MINUTE)),
      items({ branch: "other" }, at(13 * MINUTE)),
      items({ branch: "feat/7" }, at(14 * MINUTE)),
      items({ repo: "o/s", branch: "feat/7" }, at(15 * MINUTE)),
      items({ repo: "o/s" }, at(16 * MINUTE)),
      items({ worktree: "/odd" }, at(17 * MINUTE)),
      read("status", {}, at(18 * MINUTE)),
    ],
  },
  ...["null", '"text"', '{"worktrees": null, "items": 3}', '{"worktrees": [], "items": []}'].map(
    (file, i): Scene => ({
      name: `kept-odd-${i + 1}`,
      about: "JSON of another shape is nothing kept, and is written over",
      now: NOW,
      files: { "worktrees.json": file, "seen.json": file },
      run: github({ issue: { 7: { number: 7, title: "t", url: "https://github.com/o/r/issues/7", state: "OPEN" } } }),
      calls: [start, items(), read("news", { repo: "o/r", items: [{ kind: "issues", number: 7 }] })],
    }),
  ),
];

// ---- item ----

const issue = (number: number, over: Raw = {}): Raw => ({ number, title: `issue ${number}`, url: `https://github.com/o/r/issues/${number}`, state: "OPEN", createdAt: "2026-12-01T00:00:00Z", updatedAt: "2026-12-02T00:00:00Z", labels: [], assignees: [], body: "", comments: [], ...over });
const pull = (number: number, over: Raw = {}): Raw => issue(number, { title: `pull ${number}`, url: `https://github.com/o/r/pull/${number}`, headRefName: "feat/7-x", baseRefName: "main", isDraft: false, reviewDecision: "", additions: 0, deletions: 0, changedFiles: 0, reviews: [], reviewRequests: [], commits: [], statusCheckRollup: [], ...over });
const run = (over: Raw) => ({ __typename: "CheckRun", name: "test", workflowName: "CI", status: "COMPLETED", conclusion: "SUCCESS", startedAt: "2026-12-22T16:47:39Z", completedAt: "2026-12-22T16:50:00Z", detailsUrl: "https://github.com/o/r/actions/runs/12345678901/job/98765432109", ...over });
const comment = (minute: number, over: Raw = {}) => ({ author: { login: "mona" }, createdAt: `2026-12-01T00:${String(minute).padStart(2, "0")}:00Z`, body: `comment ${minute}`, url: `https://github.com/o/r/issues/7#issuecomment-${minute}`, isMinimized: false, ...over });
const review = (minute: number, state: unknown, login: unknown, over: Raw = {}) => ({ id: `R${minute}`, author: { login }, submittedAt: `2026-12-01T01:${String(minute).padStart(2, "0")}:00Z`, state, body: "", ...over });

const fullIssue = issue(7, {
  state: "CLOSED",
  stateReason: "NOT_PLANNED",
  author: { login: "octocat" },
  closedAt: "2026-12-03T00:00:00Z",
  labels: [{ name: "bug", color: "d73a4a" }, { name: "odd", color: "red" }, { name: "" }, { color: "ffffff" }, null, { name: "upper", color: "ABCDEF" }],
  assignees: [{ login: "octocat" }, { login: "" }, null, { login: "mona-cat_octo" }],
  body: "本文\r\n- [ ] やること 👍🏽\u2028",
  isPinned: true,
  milestone: { number: 3, title: "1.0", dueOn: "2026-12-31T00:00:00Z", description: "x" },
  comments: [comment(1), comment(2, { isMinimized: true, minimizedReason: "spam" }), comment(3, { author: null, url: "http://github.com/x" }), comment(4, { createdAt: "" }), comment(5, { body: null }), null],
});
const fullPull = pull(8, {
  state: "MERGED",
  isDraft: true,
  author: { login: "octocat" },
  closedAt: "2026-12-03T00:00:00Z",
  mergedAt: "2026-12-03T00:00:00Z",
  headRefOid: "AB".repeat(20),
  reviewDecision: "CHANGES_REQUESTED",
  additions: 10,
  deletions: 2,
  changedFiles: 3,
  milestone: { number: 4, title: "2.0", dueOn: null },
  comments: [comment(1)],
  commits: [
    { oid: sha("1"), messageHeadline: "一つめ", authors: [{ login: "mona", name: "Mona" }, { login: "b" }], committedDate: "2026-12-01T00:00:00Z" },
    { oid: sha("2"), messageHeadline: "two", authors: [{ login: "", name: "No Login" }], committedDate: "2026-12-01T00:01:00Z" },
    { oid: sha("3"), authors: [] },
    { oid: "short", messageHeadline: "x" },
    { oid: sha("A") },
    null,
  ],
  statusCheckRollup: [
    run({ conclusion: "CANCELLED", startedAt: "2026-12-22T16:32:59Z" }),
    run({}),
    run({ workflowName: "Release", conclusion: "FAILURE", startedAt: "2026-12-22T16:00:00Z" }),
    // Not started yet: gh gives the zero time.
    run({ name: "lint", status: "QUEUED", conclusion: "", startedAt: "0001-01-01T00:00:00Z", completedAt: "0001-01-01T00:00:00Z" }),
    run({ name: "lint", conclusion: "FAILURE" }),
    ...["SKIPPED", "NEUTRAL", "STALE", "TIMED_OUT", "CANCELLED", "success", null].map((conclusion, i) => run({ name: `c${i}`, conclusion, detailsUrl: i % 2 ? "https://ci.example/x" : "http://ci.example/x" })),
    run({ name: "same", workflowName: "same" }),
    run({ name: "run-only", workflowName: "", detailsUrl: "https://github.com/o/r/actions/runs/12?pr=1" }),
    run({ name: "query", detailsUrl: "https://github.com/o/r/actions/runs/12/job/34?pr=1" }),
    { __typename: "StatusContext", context: "deploy", state: "SUCCESS", startedAt: "2026-12-22T16:31:03Z", targetUrl: "https://ci.example/deploy" },
    { __typename: "StatusContext", context: "deploy", state: "PENDING", startedAt: "2026-12-22T16:31:02Z" },
    { __typename: "StatusContext", context: "slow", state: "PENDING", startedAt: "2026-12-22T16:31:02Z" },
    { __typename: "StatusContext", context: "bad", state: "ERROR", startedAt: "2026-12-22T16:31:02Z" },
    { __typename: "StatusContext", state: "FAILURE" },
    null,
  ],
  reviewRequests: [{ __typename: "User", login: "asked" }, { __typename: "Team", slug: "o/core", name: "Core" }, { __typename: "Team", slug: "web" }, { __typename: "Team" }, { login: "" }, null],
  reviews: [
    review(5, "APPROVED", "mona"),
    review(1, "CHANGES_REQUESTED", "mona", { body: "直してください" }),
    review(6, "COMMENTED", "mona"),
    review(2, "COMMENTED", "hubot"),
    review(3, "APPROVED", "asked"),
    review(4, "COMMENTED", "octocat"),
    review(7, "PENDING", "later"),
    review(8, "DISMISSED", "gone"),
    review(9, "ODD", "x"),
    review(10, "APPROVED", null, { id: "" }),
    review(11, "APPROVED", "mona", { submittedAt: null }),
    null,
  ],
});

const unknownField = (field: string) => execError({ stderr: `Unknown JSON field: "${field}"\nAvailable fields:\n  assignees\n` });
/** gh that does not know the fields `unknown`: it names the first of those asked for. */
const olderGh =
  (unknown: string[], has: Has): NonNullable<Scene["run"]> =>
  (ran) => {
    const first = ran.args[0] === "api" ? undefined : (ran.args.at(-1) ?? "").split(",").find((f) => unknown.includes(f));
    return first === undefined ? github(has)(ran) : unknownField(first);
  };
const oids = (n: number) => Array.from({ length: n }, (_, i) => ({ oid: i.toString(16).padStart(40, "0") }));

const checks = (running: number) => ({ nodes: [{ commit: { statusCheckRollup: { contexts: { checkRunCountsByState: [{ state: "IN_PROGRESS", count: running }], statusContextCountsByState: [] } } } }] });

const itemScenes: Scene[] = [
  {
    name: "item",
    about: "one issue and one pull request with all the parts of detail/, and with nothing in them",
    now: NOW,
    run: github({
      issue: { 7: fullIssue, 1: { number: 1, title: "", url: "https://github.com/o/r/issues/1" }, 2: issue(2, { labels: null, assignees: "x", comments: {}, milestone: { number: 1, title: "" }, isPinned: false, state: "OPEN", stateReason: "COMPLETED" }) },
      pull: { 8: fullPull, 3: { number: 3, title: "t", url: "https://github.com/o/r/pull/3", state: "OPEN" }, 4: pull(4, { reviewDecision: "APPROVED", state: "CLOSED" }), 5: pull(5, { reviewDecision: "REVIEW_REQUIRED", headRefOid: "not a sha" }), 6: pull(6, { reviewDecision: "ODD", headRefName: "", baseRefName: null }) },
    }),
    calls: [start, item("issues", 7), item("issues", 1), item("issues", 2), item("pulls", 8), item("pulls", 3), item("pulls", "4"), item("pulls", " 5 "), item("pulls", 6), item("pulls", "0x8")],
  },
  {
    name: "item-many-comments",
    about: "the latest 200 comments are sent, and how many older ones are not",
    now: NOW,
    run: github({ issue: { 7: issue(7, { comments: Array.from({ length: 203 }, (_, i) => ({ author: { login: "a" }, createdAt: new Date(Date.UTC(2026, 11, 1, 0, i)).toISOString(), body: `${i}` })) }) } }),
    calls: [start, item("issues", 7)],
  },
  { name: "item-refused", now: NOW, calls: [start, ...refused("item", { repo: "o/r", kind: "issues", number: 7 }, { repo: REPOS, kind: [undefined, "issue", 3], number: NUMBERS })] },
  { name: "item-failures", now: NOW, calls: [start, ...FAILURES.map((e) => item("pulls", 7, {}, { run: () => e }))] },
  {
    name: "item-not-one",
    about: "what is no item, and a number that nothing has",
    now: NOW,
    run: github({ issue: { 1: null, 2: { title: "t" }, 3: { number: 3, title: "t", url: "https://example.com/3" } } }),
    calls: [start, item("issues", 1), item("issues", 2), item("issues", 3), item("issues", 9), item("pulls", 9)],
  },
  {
    name: "item-kind",
    about: "an item asked for as the wrong kind is read as the kind it is",
    now: NOW,
    run: github({ issue: { 5: issue(5), 6: { ...issue(6), url: "https://github.com/o/r/pull/6" }, 8: { ...issue(8), url: "https://github.com/o/r/pull/8" } }, pull: { 6: pull(6, { state: "MERGED" }) } }),
    calls: [start, item("issues", 6), item("pulls", 5), item("issues", 8)],
  },
  {
    name: "item-older-gh",
    about: "the fields a gh does not know are left out, and not asked for again; one the screen cannot do without fails",
    now: NOW,
    calls: [
      start,
      item("issues", 7, {}, { run: olderGh(["title"], {}) }),
      item("issues", 7, {}, { run: olderGh(["stateReason", "isPinned"], { issue: { 7: issue(7) } }) }),
      item("issues", 7, {}, { run: github({ issue: { 7: fullIssue } }) }),
      item("pulls", 8, {}, { run: olderGh(["reviewRequests", "stateReason"], { pull: { 8: fullPull } }) }),
      item("pulls", 8, {}, { run: olderGh(["reviews"], { pull: { 8: pull(8) } }) }),
      // Of an issue asked for as a pull request.
      item("pulls", 7, {}, { run: olderGh(["milestone"], { issue: { 7: issue(7) } }) }),
      item("issues", 7, {}, { run: () => unknownField("reviews") }),
    ],
  },
  {
    name: "item-commits",
    about: "gh gives the 100 oldest commits: how many there are is read when it gave that many",
    now: NOW,
    calls: [
      start,
      item("pulls", 8, {}, { run: github({ pull: { 8: pull(8, { commits: oids(100) }) }, commits: { 8: 456 } }) }),
      item("pulls", 8, {}, { run: github({ pull: { 8: pull(8, { commits: oids(99) }) } }) }),
      item("pulls", 8, {}, { run: github({ pull: { 8: pull(8, { commits: oids(100) }) }, commits: { 8: null } }) }),
      item("pulls", 8, {}, { run: (ran) => (ran.args[0] === "api" ? execError({ stderr: "HTTP 502" }) : github({ pull: { 8: pull(8, { commits: oids(100) }) } })(ran)) }),
    ],
  },
  {
    name: "item-version",
    about: "an item's reads use what gasho-daemon kept since its version was first read, up to 10 minutes; the reload button and `fresh` do not",
    now: NOW,
    calls: [
      start,
      // In no worktree's tabs.
      item("issues", 7, {}, { run: github({ issue: { 7: issue(7) } }) }),
      items({ branch: "feat/7-x" }, { run: github({ named: { 7: issueNode(7) } }) }),
      ...[
        [0, "00"],
        [30, "00"],
        [55, "00"],
        // Read more than keepSeconds ago: the version is read again first.
        [120, "00"],
        [1020, "00"],
        [1080, "01"],
        [1100, "01"],
        [1200, "02"],
      ].map(([seconds, minute]): SceneCall => item("issues", 7, {}, { ...at(Number(seconds) * SECOND), run: github({ named: { 7: issueNode(7, { updatedAt: `2026-12-20T00:${minute}:00Z` }) }, issue: { 7: issue(7) } }) })),
      item("issues", 7, { fresh: true }, { ...at(1210 * SECOND), run: github({ issue: { 7: issue(7) } }) }),
      // Its version cannot be read: as old as other reads.
      item("issues", 7, {}, { ...at(1300 * SECOND), run: (ran) => (ran.args[0] === "api" ? execError({ stderr: "HTTP 502" }) : text(issue(7))) }),
      read("fresh", { repo: "O/R" }, at(1310 * SECOND)),
      items({ branch: "feat/7-x" }, { ...at(1312 * SECOND), run: github({ named: { 7: issueNode(7, { updatedAt: "2026-12-20T00:02:00Z" }) } }) }),
      item("issues", 7, {}, { run: github({ issue: { 7: issue(7) } }) }),
      item("issues", 7, {}, { ...at(1320 * SECOND), run: github({ issue: { 7: issue(7) } }) }),
      items({ repo: "o/s", branch: "feat/7-x" }, { run: github({ named: { 7: issueNode(7) } }) }),
      read("fresh"),
      read("fresh", { repo: "-x/y" }),
    ],
  },
  {
    name: "item-version-pull",
    about: "an open pull request's version changes with its checks, its head and its base; a merged one's only with updatedAt",
    now: NOW,
    calls: [
      start,
      ...([{ commits: checks(1) }, { commits: checks(1) }, { commits: checks(0) }, { commits: null }, { commits: null, baseRefOid: sha("9") }, { commits: null, baseRefOid: sha("9"), mergeable: "UNKNOWN" }, { state: "MERGED", headRefOid: sha("a") }, { state: "MERGED", baseRefOid: sha("8") }] as Raw[]).flatMap((over, i) => [
        items({ branch: "main" }, { ...at(i * 100 * SECOND), run: github({ pulls: { main: [pullNode(8, over)] } }) }),
        item("pulls", 8, {}, { ...at((i * 100 + 20) * SECOND), run: github({ pull: { 8: pull(8) } }) }),
      ]),
    ],
  },
  {
    name: "item-refresh-seconds",
    about: "how old a kept answer may be follows the setting refreshSeconds, as it is at each call",
    now: NOW,
    calls: [start, ...[0, 1, 9, 10, 600, 605, 606, 3600, -1, "60", null].map((refreshSeconds): SceneCall => item("issues", 7, {}, { settings: { refreshSeconds }, run: github({ issue: { 7: issue(7) } }) })), ...[0, 120].map((refreshSeconds) => read("status", {}, { settings: { refreshSeconds } }))],
  },
];

// ---- status, news, seen ----

const news = (numbers: number[], over: Partial<SceneCall> = {}, params: Raw = {}) => read("news", { repo: "o/r", items: numbers.map((number) => ({ kind: number < 8 ? "issues" : "pulls", number })), ...params }, over);
const withNews: Has = {
  issue: { 7: issue(7, { comments: [comment(1), comment(30), comment(31)] }), 6: issue(6) },
  pull: {
    8: pull(8, {
      comments: [comment(1)],
      reviews: [review(1, "APPROVED", "a"), review(2, "COMMENTED", "a")],
      statusCheckRollup: [run({}), run({ name: "running", status: "IN_PROGRESS", completedAt: "0001-01-01T00:00:00Z" }), { __typename: "StatusContext", context: "s", state: "SUCCESS", startedAt: "2026-12-22T10:01:00Z" }, { __typename: "StatusContext", context: "p", state: "PENDING", startedAt: "2026-12-22T10:02:00Z" }],
    }),
  },
};
const before: Has = { issue: { 7: issue(7, { comments: [comment(1)] }), 6: issue(6) }, pull: { 8: pull(8) } };

const newsScenes: Scene[] = [
  {
    name: "news",
    about: "what came since each item's screen was last open; one not met before starts with nothing new",
    now: NOW,
    calls: [
      start,
      news([6, 7, 8], { run: github(before) }),
      news([6, 7, 8], { run: github(before) }),
      news([6, 7, 8], { ...at(MINUTE), run: github(withNews) }),
      // One that cannot be read has no number.
      news([7, 9], { run: github(withNews) }),
      news([8], { run: github(withNews) }, { fresh: true }),
      news([8], { settings: { refreshSeconds: 0 } }),
      read("seen", { repo: "o/r", number: 7, marks: { comment: "2026-12-01T00:30:00Z" } }, at(2 * MINUTE)),
      news([7, 8], { run: github(withNews) }),
      // A mark never goes back, and one that did not move writes nothing.
      read("seen", { repo: "o/r", number: 7, marks: { comment: "2026-12-01T00:01:00Z" } }, at(3 * MINUTE)),
      read("seen", { repo: "o/r", number: "8", marks: { check: "2026-12-22T16:50:00Z", review: "2026-12-01T01:01:00Z" } }),
      news([7, 8], { run: github(withNews) }),
      read("seen", { repo: "o/r", number: 10 }),
      read("seen", { repo: "o/r", number: 10, marks: { comment: "2026-12-01", other: 3 } }),
      news([]),
    ],
  },
  {
    name: "news-kept",
    about: "seen.json as it was written before, with marks that are no times",
    now: NOW,
    files: { "seen.json": { items: { "o/r#7": { marks: { comment: "2026-12-01T00:30:00Z", review: "soon", check: 123, other: "x" }, at: NOW - HOUR }, "o/r#8": { marks: {}, at: "x" }, "o/r#6": { marks: null }, "o/r#5": null } } },
    run: github(withNews),
    calls: [start, news([6, 7, 8]), read("seen", { repo: "o/r", number: 8, marks: { review: "2026-12-01T01:01:00Z" } }), news([7, 8])],
  },
  {
    name: "news-refused",
    now: NOW,
    calls: [
      start,
      ...refused("news", { repo: "o/r", items: [] }, { repo: REPOS, items: [undefined, null, {}, "x", Array.from({ length: 21 }, () => ({ kind: "issues", number: 1 })), [null], [{ kind: "issues" }], [{ number: 1 }]] }),
      ...refused("seen", { repo: "o/r", number: 1, marks: {} }, { repo: ["x"], number: [0], marks: [{ comment: null }, { review: "soon" }, { check: 3 }, { comment: `2026-12-01T00:00:00.${"0".repeat(30)}Z` }] }),
    ],
  },
];

// ---- merged ----

const kept = (branch: string | undefined, over: Raw = {}): Raw => ({ repo: "o/r", ...(branch ? { branch } : {}), seenAt: NOW - MINUTE, repoDir: "/r", ...over });
const mergedRun = github({
  pulls: { "feat/7-x": [pullNode(9, { state: "CLOSED" }), pullNode(7, { state: "MERGED" })], "feat/8-y": [pullNode(8)], "feat/6-z": [pullNode(6, { state: "MERGED", headRefOid: sha("f") })] },
  named: { 7: issueNode(7), 8: issueNode(8), 6: issueNode(6) },
  git: {
    "/r": [
      ...listing("/r", sha("e"), "main"),
      ...listing("/r-feat", sha("a"), "feat/7-x"),
      ...listing("/r-open", sha("a"), "feat/8-y"),
      ...listing("/r-other-head", sha("a"), "feat/6-z"),
      ...listing("/r-moved", sha("a"), "other"),
      ...["/review-7", "/review-r-7", "/review-o-r-7", "/review-", "/review-r-1234567890", "/r-old", "/r-nodir", "/r-fails"].flatMap((p) => listing(p, sha("a"), "feat/7-x")),
      ...listing("/s-feat", sha("a"), "feat/7-x"),
    ].join("\n"),
  },
});

const mergedScenes: Scene[] = [
  {
    name: "merged",
    about: "the worktrees shown in the last day whose branch's pull request is merged at their HEAD, with one git for a repository",
    now: NOW,
    folders: ["/r", "/s", "/s-feat"],
    files: {
      "worktrees.json": {
        worktrees: {
          "/r-feat": kept("feat/7-x", { notRemoved: { problem: "push していない commit が 1 件あります。", at: NOW - HOUR } }),
          "/r-open": kept("feat/8-y", { seenAt: NOW - 2 * MINUTE }),
          "/r-other-head": kept("feat/6-z", { seenAt: NOW - 3 * MINUTE }),
          "/r-moved": kept("feat/7-x", { seenAt: NOW - 4 * MINUTE }),
          "/review-7": kept("feat/7-x", { seenAt: NOW - 5 * MINUTE }),
          "/review-r-7/": kept("feat/7-x", { seenAt: NOW - 6 * MINUTE }),
          "/review-o-r-7": kept("feat/7-x", { seenAt: NOW - 7 * MINUTE }),
          "/review-": kept("feat/7-x", { seenAt: NOW - 8 * MINUTE }),
          "/review-r-1234567890": kept("feat/7-x", { seenAt: NOW - 9 * MINUTE }),
          "/r": kept("feat/7-x", { seenAt: NOW - 10 * MINUTE }),
          "/r-old": kept("feat/7-x", { seenAt: NOW - 25 * HOUR }),
          "/r-nodir": kept("feat/7-x", { seenAt: NOW - 11 * MINUTE, repoDir: undefined }),
          "/r-nobranch": kept(undefined, { seenAt: NOW - 12 * MINUTE }),
          "/r-gone": kept("feat/7-x", { seenAt: NOW - 13 * MINUTE }),
          "/s-feat": kept("feat/7-x", { seenAt: NOW - 14 * MINUTE, repoDir: "/s", repo: "o/s" }),
          "/r-fails": kept("feat/7-x", { seenAt: NOW - 24 * HOUR, repo: "o/fails" }),
        },
      },
    },
    run: (ran) => ((ran.options as { repo?: string } | undefined)?.repo === "o/fails" ? execError({ stderr: "HTTP 502" }) : mergedRun(ran)),
    calls: [
      start,
      read("merged"),
      read("merged", { shown: ["/r-feat", "/none", 3, "/r-old"] }, at(MINUTE)),
      read("merged", { shown: "x" }, at(2 * MINUTE)),
      read("merged", { shown: ["/r-feat"] }, at(30 * MINUTE)),
      read("status"),
      // An item opened next reads its version again: the answer may be of 10 minutes ago.
      item("pulls", 7, {}, { ...at(31 * MINUTE), run: github({ pulls: { "feat/7-x": [pullNode(7, { state: "MERGED" })] }, named: { 7: issueNode(7) }, pull: { 7: pull(7) } }) }),
    ],
  },
  { name: "merged-none", now: NOW, calls: [start, read("merged"), read("status"), read("merged", { shown: ["/w"] })] },
];

// ---- card, images, and what is no operation ----

const card = (number: unknown, node: unknown, me: unknown = { login: "me" }, params: Raw = {}): SceneCall => read("card", { repo: "o/r", number, ...params }, { run: () => (node === undefined ? notFound({ viewer: me, repository: { issueOrPullRequest: null } }) : text({ data: { viewer: me, repository: { issueOrPullRequest: node } } })) });
const cardIssue = issueNode(28, {
  state: "CLOSED",
  stateReason: "NOT_PLANNED",
  createdAt: "2026-11-14T18:15:36Z",
  bodyText: "first line\n\n  second\tline\u3000三",
  viewerDidAuthor: false,
  labels: { nodes: [{ name: "bug", color: "d73a4a" }, { name: "odd", color: "red" }, null, { name: "" }] },
  assignees: { nodes: [{ login: "someone" }, { login: "me" }] },
  comments: { nodes: [{ viewerDidAuthor: false }, null, { viewerDidAuthor: true }] },
});

const otherScenes: Scene[] = [
  {
    name: "card",
    now: NOW,
    calls: [
      start,
      card(28, cardIssue),
      card("28", { ...cardIssue, viewerDidAuthor: true, comments: { nodes: [] } }, { login: "nobody" }, { fresh: true }),
      card(28, { ...cardIssue, bodyText: "😀".repeat(400), labels: null, assignees: null, comments: null, createdAt: null }, null),
      card(28, { ...cardIssue, bodyText: "" }),
      card(8, pullNode(8, { isDraft: true, bodyText: null })),
      card(28, null),
      card(28, undefined),
      card(28, { ...cardIssue, url: "https://example.com/28" }),
      ...refused("card", { repo: "o/r", number: 7 }, { repo: REPOS, number: NUMBERS }),
      ...FAILURES.map((e) => read("card", { repo: "o/r", number: 7 }, { run: () => e })),
    ],
  },
  {
    name: "images",
    about: "what is no address of an image pasted on GitHub is not read",
    now: NOW,
    calls: [start, ...[undefined, null, "x", {}, [], [3, null, "https://example.com/a.png", "https://github.com/user-attachments/assets/x", "http://github.com/user-attachments/assets/6ccdf6c6-91fd-4d53-86ba-ef9e6236b80e", "https://github.com/user-attachments/assets/6ccdf6c6-91fd-4d53-86ba-ef9e6236b80e/x"]].map((urls) => read("images", { urls }))],
  },
  {
    name: "operations",
    about: "an operation there is not, and one called through the method of the other kind",
    now: NOW,
    calls: [
      start,
      { method: "read" },
      { method: "read", params: "items" },
      { method: "read", params: ["items"] },
      read("missing"),
      { method: "read", params: { op: 3 } },
      { method: "write", params: {} },
      ...["items", "item", "fresh", "status", "news", "seen", "merged", "card", "images"].map((op) => write(op)),
    ],
  },
];

export default [...itemsScenes, ...itemScenes, ...newsScenes, ...mergedScenes, ...otherScenes] satisfies Scene[];
