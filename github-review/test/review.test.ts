// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import { test } from "node:test";
import { batchTargets, mergeOrdered, pageItems, readListing } from "../src/items.ts";
import { fillTemplate, readTemplates } from "../src/template.ts";
import { SEARCH_LIMIT, type Listing, type PrRow } from "../src/types.ts";

test("page: working servers that watch different repositories make one list in one order, up to the limit", () => {
  const row = (number: number, over: Partial<PrRow> = {}): PrRow => ({
    repo: "o/r",
    number,
    title: `t${number}`,
    url: `https://github.com/o/r/pull/${number}`,
    state: "open",
    labels: [],
    comments: 0,
    branch: `feat/${number}`,
    order: -number,
    ...over,
  });
  const listing = (requested: PrRow[], requestedMore = 0): Listing => ({ watched: [], requested, repos: [], hidden: [], errors: [], ...(requestedMore ? { requestedMore } : {}) });
  const on = (where: string) => ({ place: { primary: where } });
  const page = pageItems([
    // 7 and 3 are mine, watched on A only; 5 on B only; 6 is watched on both.
    { machine: "A", listing: listing([row(7, on("/a/r")), row(6, on("/a/r")), row(3, on("/a/r"))]) },
    { machine: "B", listing: listing([row(6, on("/b/r")), row(5, on("/b/r"))]) },
  ], "");
  assert.deepEqual(
    page.requested.map((i) => [i.pr.number, i.spots.map((s) => [s.machine, s.primary])]),
    [
      [7, [["A", "/a/r"]]],
      [6, [["A", "/a/r"], ["B", "/b/r"]]],
      [5, [["B", "/b/r"]]],
      [3, [["A", "/a/r"]]],
    ],
  );

  // A review worktree of it on the working server that does not watch it is still a place to open it.
  const seen = pageItems([
    { machine: "A", listing: listing([row(7, on("/a/r"))]) },
    { machine: "B", listing: { ...listing([]), repos: [{ repo: "o/r", watched: false, prs: [], total: 0, kept: [row(7, { place: { primary: "/b/r", worktree: { path: "/b/review-7", review: true } } })] }] } },
  ], "");
  assert.deepEqual(seen.requested.map((i) => i.spots.map((s) => s.machine)), [["A", "B"]]);

  // 50 on each, 25 of them the same: 75 in all, 50 shown, and what is left of them counted with what GitHub left out.
  const run = (from: number, where: string) => Array.from({ length: 50 }, (_, i) => row(from - i, on(where)));
  const full = pageItems([
    { machine: "A", listing: listing(run(200, "/a/r"), 3) },
    { machine: "B", listing: listing(run(175, "/b/r"), 8) },
  ], "");
  assert.equal(full.requested.length, SEARCH_LIMIT);
  assert.deepEqual(full.requested.slice(0, 2).map((i) => i.pr.number), [200, 199]);
  assert.equal(full.requested.at(-1)?.pr.number, 151);
  assert.equal(full.requestedMore, 8 + 25);

  // Rows of a working server that gives no order keep the order of each list.
  assert.deepEqual(mergeOrdered([[1, 2], [3]], () => undefined), [1, 2, 3]);
  assert.deepEqual(mergeOrdered([[{ r: 2 }], [{ r: 1 }], [{ r: 2 }]], (x) => x.r).map((x) => x.r), [1, 2, 2]);
});

test("template: the placeholders become the pull request's, once ({branch} of a fork's is OWNER:BRANCH); a setting with what is not a template says so", () => {
  const pr = { number: 3, title: "Fix {url}", branch: "feat/3-x", url: "https://github.com/o/r/pull/3" };
  assert.equal(fillTemplate("#{number} {title} ({branch}) {url} {other}", pr), "#3 Fix {url} (feat/3-x) https://github.com/o/r/pull/3 {other}");
  // A value never starts what is sent (Claude Code would take "/…" for a command, "!…" for a shell command); the
  // template's own start, and values elsewhere, are kept.
  const odd = { ...pr, title: " /clear 直す", branch: "!rm-x" };
  assert.equal(fillTemplate("{title} をレビュー", odd), "clear 直す をレビュー");
  assert.equal(fillTemplate("  {branch}\n{title}", odd), "  rm-x\n /clear 直す");
  assert.equal(fillTemplate("{title}{branch}", { ...odd, title: "!!" }), "rm-x");
  // The template's own "/" would start it once the title before it comes to nothing.
  assert.equal(fillTemplate("{title}/{branch}", { ...odd, title: "!!", branch: "clear" }), "clear");
  assert.equal(fillTemplate("/review {title}", odd), "/review  /clear 直す");
  assert.equal(fillTemplate("{branch}", { ...pr, branch: "main", fork: true, headOwner: "someone" }), "someone:main");
  const mixed = readTemplates('[{"name":" A ","body":"x"},{"name":"","body":"y"},{"name":"B"},"z"]');
  assert.deepEqual(mixed.templates, [{ name: "A", body: "x" }]);
  assert.match(mixed.problem ?? "", /3 個は、使えないので出していません/);
  for (const raw of ["not json", '{"name":"A","body":"x"}']) {
    const r = readTemplates(raw);
    assert.deepEqual(r.templates, []);
    assert.match(r.problem ?? "", /テンプレートを使えません/);
  }
  assert.deepEqual(readTemplates(""), { templates: [] });
});

test("page: a pull request listed by several working servers shows once, with where it is on each; one without a clone anywhere is left out", () => {
  const row = (number: number, over: Partial<PrRow> = {}): PrRow => ({
    repo: "o/r",
    number,
    title: `t${number}`,
    url: `https://github.com/o/r/pull/${number}`,
    state: "open",
    labels: [],
    comments: 0,
    branch: `feat/${number}`,
    ...over,
  });
  // Both working servers watch o/r: what GitHub found there counts once.
  const a: Listing = {
    hidden: [],
    watched: ["/a/r"],
    requested: [row(1, { place: { primary: "/a/r" } }), row(4, { repo: "x/y" })],
    requestedMore: 5,
    repos: [{ repo: "o/r", watched: true, prs: [row(1, { place: { primary: "/a/r" } }), row(2, { place: { primary: "/a/r" } })], total: 60, kept: [] }],
    errors: [],
  };
  const b: Listing = {
    hidden: [],
    watched: ["/b/r"],
    requested: [row(1, { place: { primary: "/b/r", worktree: { path: "/b/review-1", branch: "feat/1", review: true } } })],
    requestedMore: 5,
    repos: [{ repo: "O/R", watched: true, prs: [row(2, { place: { primary: "/b/r" } })], total: 60, kept: [row(3, { state: "merged", place: { primary: "/b/r", worktree: { path: "/b/review-3", review: true } } })] }],
    errors: [],
  };
  const page = pageItems(
    [
      { machine: "A", listing: a },
      { machine: "B", listing: b },
    ],
    "is:open",
  );
  assert.deepEqual(
    page.requested.map((i) => [i.pr.number, i.spots.map((s) => [s.machine, s.worktree?.path])]),
    [[1, [["A", undefined], ["B", "/b/review-1"]]]],
  );
  assert.deepEqual(
    page.groups.map((g) => [g.repo, g.watched, g.total, g.items.map((i) => [i.pr.number, i.spots.length])]),
    [["o/r", true, 60, [[1, 2], [2, 2], [3, 1]]]],
  );
  assert.equal("place" in (page.requested[0]?.pr ?? {}), false);
  // #4 was read but has no clone anywhere; 5 more found.
  assert.deepEqual([page.requestedNoClone, page.requestedMore, page.watchedMore], [1, 5, 58]);

  // Watched repositories in several searches: the newest SEARCH_LIMIT of them all.
  const day = (n: number) => `2026-10-${String(n).padStart(2, "0")}T00:00:00Z`;
  const many = (repo: string, from: number): PrRow[] =>
    Array.from({ length: 30 }, (_, i) => row(from + i, { repo, url: `https://github.com/${repo}/pull/${from + i}`, createdAt: day(1 + ((from + i) % 31)), place: { primary: `/c/${repo}` } }));
  const c: Listing = {
    hidden: [],
    watched: ["/c/p/a", "/c/p/b"],
    requested: [],
    repos: [
      { repo: "p/a", watched: true, prs: many("p/a", 0), total: 30, kept: [] },
      { repo: "p/b", watched: true, prs: many("p/b", 30), total: 30, kept: [] },
    ],
    errors: [],
  };
  const capped = pageItems([{ machine: "C", listing: c }], "");
  const shown = capped.groups.flatMap((g) => g.items);
  assert.equal(shown.length, 50);
  assert.equal(capped.watchedMore, 10);
  const oldestShown = Math.min(...shown.map((i) => Date.parse(i.pr.createdAt ?? "")));
  const all = c.repos.flatMap((r) => r.prs);
  assert.ok(all.filter((p) => !shown.some((i) => i.pr.url === p.url)).every((p) => Date.parse(p.createdAt ?? "") <= oldestShown));
});

test("pageItems: the list the daemon part of the version before gave, kept by the page once the plugin is updated, still makes rows", () => {
  const pr: PrRow = { repo: "o/r", number: 1, title: "t1", url: "https://github.com/o/r/pull/1", state: "open", labels: [], comments: 0, branch: "feat/1", place: { primary: "/a/r" } };
  // 1.38.0's: neither kept, total nor hidden.
  const before = { watched: ["/a/r"], requested: [pr], requestedMore: 2, repos: [{ repo: "o/r", watched: true, prs: [pr] }], watchedMore: 3, errors: [] } as unknown as Listing;
  const page = pageItems([{ machine: "m", listing: readListing(before) }], "is:open");
  assert.deepEqual([page.requested.length, page.requestedMore, page.groups.map((g) => [g.repo, g.items.length, g.total])], [1, 2, [["o/r", 1, 0]]]);
  assert.deepEqual(readListing(before).hidden, []);
});

test("まとめてレビューさせる: the pull requests with no worktree on any working server and a clone on the one chosen", () => {
  const row = (number: number, place?: PrRow["place"]): PrRow => ({
    repo: "o/r",
    number,
    title: `t${number}`,
    url: `https://github.com/o/r/pull/${number}`,
    state: "open",
    labels: [],
    comments: 0,
    branch: `feat/${number}`,
    ...(place ? { place } : {}),
  });
  const a: Listing = {
    hidden: [],
    watched: [],
    // 1: on A only. 2: on both, a worktree on B. 3: on both, none anywhere.
    requested: [row(1, { primary: "/a/r" }), row(2, { primary: "/a/r" }), row(3, { primary: "/a/r" })],
    repos: [],
    errors: [],
  };
  const b: Listing = {
    hidden: [],
    watched: [],
    requested: [row(2, { primary: "/b/r", worktree: { path: "/b/review-2", review: true } }), row(3, { primary: "/b/r" })],
    repos: [],
    errors: [],
  };
  const { requested } = pageItems([
    { machine: "A", listing: a },
    { machine: "B", listing: b },
  ], "");
  assert.deepEqual(
    batchTargets(requested, "A").map((x) => [x.item.pr.number, x.spot.primary]),
    [
      [1, "/a/r"],
      [3, "/a/r"],
    ],
  );
  assert.deepEqual(
    batchTargets(requested, "B").map((x) => [x.item.pr.number, x.spot.primary]),
    [[3, "/b/r"]],
  );
  assert.deepEqual(batchTargets(requested, "C"), []);

  // One from a fork is left out, even with no worktree anywhere: it is started from its own row.
  const { requested: withFork } = pageItems([
    { machine: "A", listing: { ...a, requested: [row(1, { primary: "/a/r" }), { ...row(4, { primary: "/a/r" }), fork: true }] } },
  ], "");
  assert.deepEqual(
    batchTargets(withFork, "A").map((x) => x.item.pr.number),
    [1],
  );

  // A search without is:open lists merged and closed ones too: only the open one is done.
  const { requested: withEnded } = pageItems([
    {
      machine: "A",
      listing: {
        ...a,
        requested: [row(1, { primary: "/a/r" }), { ...row(5, { primary: "/a/r" }), state: "merged" }, { ...row(6, { primary: "/a/r" }), state: "closed" }],
      },
    },
  ], "");
  assert.deepEqual(
    batchTargets(withEnded, "A").map((x) => x.item.pr.number),
    [1],
  );

  // My own: one with no worktree is done like any other; the one I made in its worktree, or from my fork, is not.
  const { requested: withOwn } = pageItems([
    {
      machine: "A",
      listing: {
        ...a,
        requested: [
          { ...row(7, { primary: "/a/r" }), own: true },
          { ...row(8, { primary: "/a/r", worktree: { path: "/a/my-work", branch: "feat/8", review: false } }), own: true },
          { ...row(9, { primary: "/a/r" }), own: true, fork: true },
        ],
      },
    },
  ], "");
  assert.deepEqual(
    batchTargets(withOwn, "A").map((x) => x.item.pr.number),
    [7],
  );
});
