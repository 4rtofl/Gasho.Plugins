// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the daemon part is asked, recorded into samples/ (test/samples.ts of the repository) for the same part in Rust to
// be checked against: the list of the page, the side panel, the repositories that can be watched and those watched. git
// and GitHub are answered here; making and removing worktrees is checked with the real git instead. The folders are none
// of this machine: what the daemon part reads of a clone's files is not there, so git is asked each time.
import { execError } from "../../test/daemon.ts";
import type { Scene, SceneAnswer, SceneCall, SceneRun, SceneStart } from "../../test/samples.ts";

const NOW = Date.UTC(2026, 10, 17, 10);
const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const SHA = "0123456789abcdef0123456789abcdef01234567";
const OTHER_SHA = "fedcba9876543210fedcba9876543210fedcba98";
const ago = (ms: number) => new Date(NOW - ms).toISOString().replace(".000", "");

// ---- git ----

interface Tree {
  path: string;
  branch?: string;
  bare?: boolean;
  /** Its folder is gone. */
  gone?: boolean;
}

interface Repo {
  /** The primary checkout. */
  path: string;
  /** What origin says, or how `git remote get-url` fails; null: there is no origin. */
  origin: string | Error | null;
  /** The linked worktrees. */
  trees?: Tree[];
  /** What git says of the primary checkout, when not only that it is on main. */
  primary?: Tree;
  /** What `git rev-parse --git-common-dir` says in the primary checkout. */
  common?: string;
  /** core.worktree of the common git folder. */
  worktree?: string | Error;
}

const github = (repo: string) => `https://github.com/${repo}.git\n`;
const clone = (path: string, repo: string, trees: Tree[] = []): Repo => ({ path, origin: github(repo), trees });

const porcelain = (trees: Tree[]) =>
  trees
    .map((t) => {
      if (t.bare) return `worktree ${t.path}\nbare\n\n`;
      const on = t.branch ? `branch refs/heads/${t.branch}` : "detached";
      return `worktree ${t.path}\nHEAD ${SHA}\n${on}\n${t.gone ? "prunable gitdir file points to non-existent location\n" : ""}\n`;
    })
    .join("");

/** git of a working server with `repos`; `fails` says how a command fails in place of its answer. */
const gitOf =
  (repos: Repo[], fails: (dir: string, step: string) => Error | undefined = () => undefined) =>
  (args: string[]): SceneAnswer => {
    const dir = args[1] ?? "";
    const step = args.slice(2).join(" ");
    const failed = fails(dir, step);
    if (failed) return failed;
    const repo = repos.find((r) => r.path === dir || r.trees?.some((t) => t.path === dir));
    if (!repo) return execError({ code: 128, stderr: "fatal: not a git repository (or any of the parent directories): .git\n" });
    const common = repo.common ?? (repo.path === dir ? ".git" : `${repo.path}/.git`);
    if (step === "rev-parse --git-common-dir") return `${common}\n`;
    if (step === "worktree list --porcelain") return porcelain([repo.primary ?? { path: repo.path, branch: "main" }, ...(repo.trees ?? [])]);
    if (step === "remote get-url origin") return repo.origin ?? execError({ code: 2, stderr: "error: No such remote 'origin'\n" });
    if (step.endsWith("config --get core.worktree")) return repo.worktree ?? execError({ code: 1 });
    throw new Error(`the scenes have no git ${step}`);
  };

const slow = () => execError({ killed: true });
/** git is stopped for taking too long at the steps that hold `word`. */
const slowAt =
  (word: string) =>
  (_dir: string, step: string): Error | undefined =>
    step.includes(word) ? slow() : undefined;

// ---- GitHub ----

type Node = Record<string, unknown>;

/** A pull request as the query of the list reads it. */
const pr = (repo: string, number: number, over: Node = {}): Node => ({
  number,
  title: `t${number}`,
  url: `https://github.com/${repo}/pull/${number}`,
  state: "OPEN",
  isDraft: false,
  createdAt: `2026-11-${String((number % 28) + 1).padStart(2, "0")}T00:00:00Z`,
  updatedAt: "2026-11-16T00:00:00Z",
  headRefName: `feat/${number}`,
  headRefOid: SHA,
  isCrossRepository: false,
  repository: { nameWithOwner: repo },
  author: { login: "octocat" },
  labels: { nodes: [] },
  reviewDecision: null,
  totalCommentsCount: 0,
  statusCheckRollup: null,
  viewerDidAuthor: false,
  mergeable: "MERGEABLE",
  maintainerCanModify: false,
  recent: { nodes: [] },
  changes: { nodes: [] },
  ...over,
});

/** One with only what a pull request must have, for the scenes with many. */
const bare = (repo: string, number: number, over: Node = {}): Node => ({ number, title: "t", url: `https://github.com/${repo}/pull/${number}`, state: "OPEN", headRefName: "b", repository: { nameWithOwner: repo }, ...over });

const comment = (body: unknown, over: Node = {}): Node => ({ viewerDidAuthor: true, body, url: "https://github.com/o/r/pull/1#c", createdAt: ago(HOUR), ...over });
const mark = (verdict: string, sha = SHA) => `<!-- gasho-review verdict=${verdict} sha=${sha} -->`;
const found = (nodes: Node[], issueCount = nodes.length): Node => ({ issueCount, nodes });

interface GitHub {
  /** What each search finds, by its name in the query (req, own0, both0, w0, c0, k0). */
  finds?: Record<string, unknown> | ((words: Record<string, string>) => Record<string, unknown>);
  /** The pull requests read by number. */
  prs?: Node[];
  /** By the name origin says, the name GitHub has now; null: GitHub does not find it. */
  names?: Record<string, string | null>;
  errors?: unknown;
  /** GitHub answers what it can, and gh fails. */
  exits?: boolean;
  login?: string | null;
}

/** The value of each variable of a query (`-f name=value`), `query` too. */
function variables(args: string[]): Record<string, string> {
  const vars: Record<string, string> = {};
  args.forEach((a, i) => {
    if (args[i - 1] === "-f") vars[a.slice(0, a.indexOf("="))] = a.slice(a.indexOf("=") + 1);
  });
  return vars;
}

const isIn = (p: Node, repo: string) => (p.repository as { nameWithOwner: string }).nameWithOwner.toLowerCase() === repo.toLowerCase();

const gh =
  (g: GitHub) =>
  (args: string[]): SceneAnswer => {
    const vars = variables(args);
    const query = vars.query ?? "";
    const data: Record<string, unknown> = {};
    if (query.startsWith("query($owner")) {
      const n = Number(/pullRequest\(number: (\d+)\)/.exec(query)?.[1]);
      const p = (g.prs ?? []).find((x) => x.number === n && isIn(x, `${vars.owner}/${vars.name}`));
      return JSON.stringify({ data: { repository: { pullRequest: p ?? null } } });
    }
    if (!query.includes("viewer { login }")) {
      const errors: unknown[] = [];
      for (const [, i] of query.matchAll(/r(\d+): repository/g)) {
        const asked = `${vars[`o${i}`]}/${vars[`n${i}`]}`;
        const name = g.names && asked in g.names ? g.names[asked] : asked;
        data[`r${i}`] = name ? { nameWithOwner: name } : null;
        if (!name) errors.push({ type: "NOT_FOUND", message: `Could not resolve to a Repository with the name '${asked}'.` });
      }
      const answer = JSON.stringify({ data, ...(errors.length > 0 ? { errors } : {}) });
      return errors.length > 0 ? execError({ stdout: answer, stderr: "gh: Could not resolve to a Repository\n" }) : answer;
    }
    data.viewer = g.login === null ? null : { login: g.login ?? "Me" };
    const finds = (typeof g.finds === "function" ? g.finds(vars) : g.finds) ?? {};
    for (const [, name = ""] of query.matchAll(/(\w+): search\(/g)) data[name] = name in finds ? finds[name] : found([]);
    for (const [, i = "", asked = ""] of query.matchAll(/l(\d+): repository\(owner: \$o\d+, name: \$n\d+\) \{ (.*?\} )\}(?= l\d+:| \}$)/g)) {
      const repo = `${vars[`o${i}`]}/${vars[`n${i}`]}`;
      const of = [...asked.matchAll(/p(\d+): pullRequest\(number: \1\)/g)].map((m) => Number(m[1]));
      data[`l${i}`] = Object.fromEntries(of.map((n) => [`p${n}`, (g.prs ?? []).find((p) => p.number === n && isIn(p, repo)) ?? null]));
    }
    const answer = JSON.stringify({ data, ...(g.errors === undefined ? {} : { errors: g.errors }) });
    return g.exits ? execError({ stdout: answer, stderr: "gh: Something went wrong\n" }) : answer;
  };

/** Answers git and gh; `hub` may be gh's failure itself. */
const world =
  (repos: Repo[], hub: GitHub | SceneAnswer | ((args: string[]) => SceneAnswer) = {}, fails?: (dir: string, step: string) => Error | undefined): SceneRun =>
  ({ command, args }) => {
    if (command === "git") return gitOf(repos, fails)(args);
    if (typeof hub === "function") return hub(args);
    if (typeof hub === "string" || hub instanceof Error) return hub;
    return gh(hub as GitHub)(args);
  };

/** The names are read, and what the page or the side panel asks for fails with `e`. */
const failsWith =
  (e: SceneAnswer) =>
  (args: string[]): SceneAnswer =>
    /viewer \{ login \}|query\(\$owner/.test(args[3] ?? "") ? e : gh({})(args);

const list = (query: unknown, over: Partial<SceneCall> = {}): SceneCall => ({ method: "list", params: { query }, ...over });
const start: SceneStart = { start: true };

const cleanup = (number: number, action: string, more: object = {}, over: Partial<SceneCall> = {}): SceneCall => ({ method: "cleanup", params: { repo: "o/r", number, action, ...more }, ...over });
const session = (action: string, more: object = {}, over: Partial<SceneCall> = {}): SceneCall => ({ method: "reviewSession", params: { sessionId: "s1", action, ...more }, ...over });

// ---- the scenes ----

const APP = "/w/app";
const app = (trees: Tree[] = []) => [clone(APP, "o/r", trees)];
const watched = (...paths: string[]) => ({ "watched.json": { paths } });

const signedOut = "To get started with GitHub CLI, please run:  gh auth login\n";
const failures: Record<string, Error> = {
  "no gh": execError({ code: "ENOENT" }),
  "too slow": execError({ killed: true }),
  "too large": execError({ tooLarge: true }),
  "signed out": execError({ code: 4, stderr: signedOut }),
  "bad credentials": execError({ stderr: "gh: Bad credentials (HTTP 401)\n" }),
  "no such number": execError({ stderr: "gh: Could not resolve to a PullRequest with the number of 99.\n" }),
  "no such repository": execError({ stderr: "gh: Could not resolve to a Repository with the name 'o/r'.\n" }),
  "HTTP 404": execError({ stderr: "gh: Not Found (HTTP 404)\n" }),
  "HTTP 502": execError({ stderr: "\n  gh: Something went wrong (HTTP 502)  \nmore\n" }),
  "a long line": execError({ stderr: `gh: ${"長い文".repeat(100)}\n` }),
  "no words": execError({}),
  "words on stdout": execError({ stdout: '{"message":"no"}', stderr: "" }),
};

const sorts = ["", "sort:nonsense", "sort:created", "sort:created-asc", "sort:CREATED-ASC", "sort:updated", "sort:updated-asc sort:created-desc", "SORT:updated", "sort:comments-desc", "sort:reactions-desc", "sort:interactions-asc", "sort:reactions-heart-desc", "sort:reactions-+1", "sort:reactions--1-asc", 'sort:"updated-asc"', "-sort:updated"];
const ranked = [
  { createdAt: "2026-11-02T00:00:00Z", updatedAt: "2026-11-10T00:00:00Z", totalCommentsCount: 5, reactions: { totalCount: 0 }, reactionGroups: [{ content: "HEART", reactors: { totalCount: 1 } }] },
  { createdAt: "2026-11-03T00:00:00Z", updatedAt: "2026-11-30T00:00:00Z", totalCommentsCount: 1, reactions: { totalCount: 9 }, reactionGroups: [{ content: "HEART", reactors: { totalCount: 3 } }] },
  { createdAt: "2026-11-04T00:00:00Z", updatedAt: "2026-11-20T00:00:00Z", totalCommentsCount: 3, reactions: { totalCount: 1 }, reactionGroups: [{ content: "THUMBS_UP", reactors: { totalCount: 1 } }, null] },
  { updatedAt: "not a time", createdAt: null, reactions: null, reactionGroups: null },
];

const words = [
  "",
  "is:open label:bug",
  'is:open author:octocat -author:"Hubot" "author:phrase" author: AUTHOR:x',
  "author:@ME",
  'author:"ME"',
  "author:octocat author:me",
  "author:octocat -author:me",
  "-author:@me",
  'author:""',
  "author:octocat",
  'is:open repo:O/R org:Acme user:"Me" owner:you -repo:o/s -org:x REPO:o/t "repo:o/u" repo:',
  "repo:else/where",
  'repo:"acme/app" is:open',
  "org:ACME sort:updated-desc",
  "is:merged",
  "is:closed repo:o/r",
  "state:open is:unmerged",
  "-is:open",
  "-is:closed -state:merged",
  'IS:"open" draft:false',
  'label:"good first issue" 直す',
  'unfinished "quote is:merged',
  '  spaces   and\tタブ　全角  ',
  "a:b:c is:pr -label:x",
];

const allNumbers = (n: number, from: number, step = 1) => Array.from({ length: n }, (_, i) => from - i * step);
/** Pull requests made a minute apart, the newest first. */
const row = (repo: string, numbers: number[]) => numbers.map((n) => bare(repo, n, { createdAt: new Date(Date.UTC(2026, 0, 1) + n * MINUTE).toISOString() }));

const detailed = (number: number, over: Node = {}): Node =>
  pr("o/r", number, {
    body: "本文\n\n![x](https://github.com/user-attachments/assets/00000000-0000-4000-8000-000000000001)",
    comments: { totalCount: 0, nodes: [] },
    commits: { nodes: [{ commit: { statusCheckRollup: null } }] },
    ...over,
  });
const checks = (nodes: unknown[]): Node => ({ commits: { nodes: [{ commit: { statusCheckRollup: { contexts: { nodes } } } }] } });
const run = (name: unknown, status: unknown, conclusion: unknown, detailsUrl?: unknown): Node => ({ __typename: "CheckRun", name, status, conclusion, detailsUrl });
const status = (context: unknown, state: unknown, over: Node = {}): Node => ({ __typename: "StatusContext", context, state, ...over });
const detail = (number: unknown, over: Node = {}): SceneCall => ({ method: "detail", params: { repo: "o/r", number, ...over } });

const scenes: Scene[] = [
  {
    name: "options",
    about: "the repositories in the folders, each once, those on GitHub first; what is no repository on this machine is left out",
    now: NOW,
    folders: ["/w/zoo-wt", "/w/plain", "/w/zoo", "/w/b_c", "/w/b-c", "/w/B.d", "/w/a10", "/w/a9", "/w/local", "/w/noremote", "/w/bare-wt", "/w/super/libs/sub", "/w/separate", "/w/gone"],
    run: world(
      [
        clone("/w/zoo", "o/zoo", [{ path: "/w/zoo-wt", branch: "x" }]),
        { path: "/w/b_c", origin: "git@github.com:o/b_c.git\n" },
        { path: "/w/b-c", origin: "ssh://git@github.com/O/b-c\n" },
        { path: "/w/B.d", origin: "https://token@github.com/o/B.d/\n" },
        clone("/w/a10", "o/a10"),
        clone("/w/a9", "o/a9"),
        { path: "/w/local", origin: "/srv/git/local.git\n" },
        { path: "/w/noremote", origin: null },
        { path: "/w/bare", origin: github("o/bare"), primary: { path: "/w/bare", bare: true }, trees: [{ path: "/w/bare-wt", branch: "x" }] },
        // git lists the git folder of a submodule in place of its checkout, which core.worktree names.
        { path: "/w/super/libs/sub", origin: github("o/sub"), common: "../../.git/modules/libs/sub", primary: { path: "/w/super/.git/modules/libs/sub", branch: "main" }, worktree: "../../../../libs/sub\n" },
        { path: "/w/separate", origin: github("o/separate"), common: "/srv/separate.git", primary: { path: "/srv/separate.git", branch: "main" } },
      ],
      {},
      (dir) => (dir === "/w/gone" ? execError({ code: 128, stderr: "fatal: cannot change to '/w/gone': No such file or directory\n" }) : undefined),
    ),
    calls: [start, { method: "options" }],
  },
  {
    name: "options-again",
    about: "the dialog lists the folders again once the list is 30 seconds old, behind its answer, and at once when the folders changed",
    now: NOW,
    folders: ["/w/a"],
    run: world([clone("/w/a", "o/a")]),
    calls: [
      start,
      { method: "options", now: NOW + 29_999 },
      { method: "options", now: NOW + 30_000, run: world([clone("/w/a", "o/renamed")]) },
      { method: "options", now: NOW + 30_001 },
      { method: "options", folders: ["/w/a", "/w/b"], run: world([clone("/w/a", "o/a"), clone("/w/b", "o/b")]) },
      { method: "options", folders: ["/w/b"], run: world([clone("/w/b", "o/b")]) },
      { method: "options", folders: [] },
    ],
  },
  {
    name: "options-git-fails",
    about: "where git fails, what was read there before is used; a folder never read is left out",
    now: NOW,
    folders: ["/w/a", "/w/b"],
    run: world([clone("/w/a", "o/a"), clone("/w/b", "o/b")]),
    calls: [
      { start: true, run: world([clone("/w/a", "o/a"), clone("/w/b", "o/b")], {}, (dir, step) => (dir === "/w/b" ? slowAt("--git-common-dir")(dir, step) : undefined)) },
      { method: "options" },
      ...["--git-common-dir", "worktree list", "get-url"].flatMap((step, i): SceneCall[] => [
        { method: "options", now: NOW + (i + 1) * MINUTE, run: world([clone("/w/a", "o/x"), clone("/w/b", "o/b")], {}, slowAt(step)) },
        { method: "options" },
      ]),
      { method: "options", now: NOW + HOUR, run: world([{ path: "/w/a", origin: execError({ code: 128, stderr: "fatal: unable to read config\n" }) }]) },
      { method: "options" },
    ],
  },
  {
    name: "list-nothing",
    about: "with nothing to search for or read, GitHub is not asked; the words are checked",
    now: NOW,
    calls: [start, list("is:merged"), list("repo:o/r is:closed"), list("is:open"), list("x".repeat(200)), list("x".repeat(201)), list("a\nb"), list("a\rb"), list(` ${"😀".repeat(100)} `), list(`${"😀".repeat(100)}x`), list(5), { method: "list" }, { method: "list", params: "x" }, { method: "list", params: { query: "is:open", fresh: true } }, { method: "list", params: { query: "is:open", fresh: 1 } }],
    run: world([]),
  },
  {
    name: "list-words",
    about: "the searches the words make, in the watched repositories",
    now: NOW,
    folders: [APP, "/w/Acme-App", "/w/acme-lib", "/w/kept"],
    files: watched(APP, "/w/Acme-App", "/w/acme-lib"),
    run: world([...app(), clone("/w/Acme-App", "Acme/App"), clone("/w/acme-lib", "acme/lib"), clone("/w/kept", "x/kept", [{ path: "/w/review-kept-4" }])], {
      finds: { req: found([bare("x/y", 9)]), own0: found([bare("o/r", 8), bare("Acme/App", 7), bare("x/y", 6)], 4), both0: { issueCount: 1 }, w0: found([bare("O/R", 8), bare("acme/lib", 5)], 9), c0: { issueCount: 3 }, c1: { issueCount: 2 }, c2: { issueCount: 4 }, k0: found([{ url: "https://github.com/x/kept/pull/4" }]) },
      prs: [bare("x/kept", 4)],
    }),
    calls: [start, ...words.map((w) => list(w))],
  },
  {
    name: "list-sorts",
    about: "both parts are in the order of the words' sort:",
    now: NOW,
    folders: [APP, "/w/s"],
    files: watched(APP, "/w/s"),
    run: world([...app(), clone("/w/s", "o/s")], {
      finds: { req: found([bare("o/r", 1, ranked[0]), bare("o/r", 3, ranked[2]), bare("o/r", 4, ranked[3])]), own0: found([bare("o/r", 2, ranked[1])]), both0: { issueCount: 0 }, w0: found([1, 2, 3, 4].map((n) => bare(n % 2 ? "o/r" : "o/s", n, ranked[n - 1]))) },
    }),
    calls: [start, ...sorts.map((s) => list(`is:open ${s}`))],
  },
  {
    name: "list-mine",
    about: "my own pull requests come once with those I am asked to review; who I am may not be known",
    now: NOW,
    folders: [APP],
    files: watched(APP),
    run: world(app()),
    calls: [
      start,
      ...(["is:open", "author:me", "author:octocat", "-author:@me"] as const).flatMap((w) =>
        ["Me", null].map((login) =>
          list(w, {
            run: world(app(), {
              login,
              finds: { req: found([pr("o/r", 4), pr("o/r", 3, { viewerDidAuthor: true }), pr("x/no-clone", 2, { viewerDidAuthor: true }), {}], 7), own0: found([pr("o/r", 3, { viewerDidAuthor: true }), pr("o/r", 1, { viewerDidAuthor: true })], 3), both0: { issueCount: 1 } },
            }),
          }),
        ),
      ),
      // GitHub could not count those in both, or did not answer a search.
      list("", { run: world(app(), { finds: { req: found([pr("o/r", 2), pr("o/r", 1)]), own0: found([pr("o/r", 2), pr("o/r", 1)]), both0: null } }) }),
      list("", { run: world(app(), { finds: { req: null, own0: found([pr("o/r", 1)]), both0: null, w0: null } }) }),
    ],
  },
  {
    name: "list-limits",
    about: "each part stops at the limit of one search and counts the rest once; many repositories take several searches",
    now: NOW,
    folders: allNumbers(30, 30).map((n) => `/w/r${n}`),
    files: watched(...allNumbers(31, 30).map((n) => `/w/r${n}`)),
    run: world(
      allNumbers(30, 30).map((n) => clone(`/w/r${n}`, `some-owner/repository-${n}`)),
      {
        finds: {
          req: found(row("x/y", allNumbers(50, 1000, 3)), 60),
          own0: found(row("some-owner/repository-30", allNumbers(50, 999, 3)), 70),
          own1: found(row("some-owner/repository-1", allNumbers(50, 998, 3)), 80),
          own2: found([]),
          both0: { issueCount: 4 },
          both1: { issueCount: 6 },
          both2: null,
          w0: found(row("some-owner/repository-30", allNumbers(40, 500, 2)), 40),
          w1: found(row("some-owner/repository-1", allNumbers(30, 499, 2)), 31),
          c0: { issueCount: 40 },
          c29: { issueCount: 31 },
        },
      },
    ),
    calls: [start, list("is:open label:bug sort:created-desc")],
  },
  {
    name: "list-renamed",
    about: "a clone whose origin says an old name lists by the name GitHub has now, read again once it is an hour old",
    now: NOW,
    folders: [APP, "/w/gone"],
    files: watched(APP),
    calls: ((): Scene["calls"] => {
      const repos = [clone(APP, "old/r", [{ path: "/w/review-12" }, { path: "/w/review-r-13" }]), clone("/w/gone", "O/gone")];
      const prs = [pr("new/r", 12, { state: "MERGED" }), pr("new/r", 13, { state: "CLOSED" })];
      const finds = (v: Record<string, string>) => ({ req: found([pr("new/r", 5)]), w0: v.w0?.includes("repo:new/r ") ? found([pr("new/r", 5), pr("new/r", 6)]) : found([]) });
      const now = world(repos, { names: { "old/r": "new/r", "O/gone": null }, finds, prs });
      return [
        { start: true, run: now },
        list("", { run: now }),
        list("org:someone is:open", { run: now }),
        { method: "detail", params: { repo: "new/r", number: 12 }, run: now },
        list("", { now: NOW + HOUR - 1, run: now }),
        list("", { now: NOW + HOUR, run: world(repos, { names: { "old/r": "not a name", "O/gone": "O/there" }, finds, prs }) }),
        list("", { now: NOW + 2 * HOUR, run: world(repos, (args) => (args[3]?.includes("viewer") ? gh({ finds, prs })(args) : execError({ stderr: "HTTP 502" }))) }),
        list("", { now: NOW + 2 * HOUR + 1, run: world(repos, (args) => (args[3]?.includes("viewer") ? gh({ finds, prs })(args) : execError({ stdout: "no answer", stderr: "HTTP 502" }))) }),
      ];
    })(),
  },
  {
    name: "list-names-broken",
    about: "an answer of the names that is no JSON fails the list",
    now: NOW,
    folders: [APP],
    calls: [{ start: true, run: world(app()) }, list("", { run: world(app(), "no JSON") }), list("", { run: world(app(), '{"data":null}') })],
  },
  {
    name: "list-worktrees",
    about: "the worktree of each pull request: its review worktree by any of its names, or the one on its branch; one whose folder is gone",
    now: NOW,
    folders: [APP],
    files: watched(APP),
    run: world(
      app([
        { path: "/w/review-r-1", branch: "feat/1" },
        { path: "/w/review-o-r-2", branch: "feat/2" },
        { path: "/w/review-3" },
        { path: "/w/review-other-4", branch: "feat/4" },
        { path: "/w/anywhere/work", branch: "feat/5" },
        { path: "/w/fork", branch: "feat/6" },
        { path: "/w/review-r-7", branch: "feat/7", gone: true },
        { path: "/w/gone-8", branch: "feat/8", gone: true },
        { path: "/w/twice-8", branch: "feat/8" },
        { path: "/w/x/review-r-9", branch: "x9" },
        { path: "/w/review-r-0", branch: "x0" },
        { path: "/w/review-r-0010", branch: "x10" },
        { path: "/w/review-r-11", branch: "feat/11" },
        { path: "/w/review-11", branch: "other" },
        { path: "/w/review-r-1234567890", branch: "x12" },
        { path: "/w/review-r-21", branch: "feat/21" },
        { path: "/w/review-r-22", branch: "feat/22" },
        { path: "/w/review-r-23", branch: "feat/23" },
      ]),
      {
        finds: { req: found([1, 2, 3, 4].map((n) => pr("o/r", n))), w0: found([5, 6, 7, 8, 9, 10, 11].map((n) => pr("O/R", n, n === 6 ? { isCrossRepository: true } : {}))) },
        // #21 is closed, #22 is open past the first ones, and GitHub has no #23.
        prs: [1, 2, 3, 7, 11, 21, 22].map((n) => pr("o/r", n, n === 21 ? { state: "CLOSED" } : {})),
        errors: [{ message: "Could not resolve to a PullRequest with the number of 23." }],
        exits: true,
      },
    ),
    calls: [start, list("is:open"), ...allNumbers(11, 11).map((n) => ({ method: "detail", params: { repo: "O/r", number: n } })), list("")],
  },
  {
    name: "list-kept",
    about: "those with a review worktree in a repository that is not watched show when the words find them",
    now: NOW,
    folders: ["/w/b/app", "/w/a/app", "/w/a/lib"],
    calls: ((): Scene["calls"] => {
      const repos = [clone("/w/b/app", "x/app", [{ path: "/w/b/review-app-1", branch: "feat/1" }, { path: "/w/b/review-app-3" }]), clone("/w/a/app", "X/App", [{ path: "/w/a/review-App-2" }]), clone("/w/a/lib", "x/lib", [{ path: "/w/a/review-lib-1" }])];
      const names = { "X/App": "x/app" };
      const prs = [pr("x/app", 1), pr("x/app", 2), pr("x/app", 3, { state: "MERGED" }), pr("x/lib", 1)];
      const k = (urls: string[], count = urls.length) => ({ k0: found(urls.map((url) => ({ url })), count) });
      const url = (n: number) => `https://github.com/x/app/pull/${n}`;
      const at = (finds: Record<string, unknown>) => world(repos, { names, finds, prs });
      return [
        { start: true, run: at({}) },
        list("is:open", { run: at(k([url(1), "https://github.com/x/lib/pull/1"])) }),
        // More than the search read: whether #2 is found cannot be said.
        list("is:open", { run: at(k([url(1)], 51)) }),
        list("is:open", { run: at({ k0: null }) }),
        list("is:open", { run: at({ k0: { nodes: [{ url: url(1) }, {}, null] } }) }),
        list("is:merged", { run: at({}) }),
        list("repo:x/lib", { run: at(k([])) }),
        list("org:else", { run: at({}) }),
      ];
    })(),
  },
  {
    name: "list-clones-twice",
    about: "a repository cloned twice: the clone with the pull request's worktree, else the watched one, else the first by path",
    now: NOW,
    folders: ["/w/r/main", "/w/q/main"],
    calls: ((): Scene["calls"] => {
      const at = (trees: Tree[]) => world([clone("/w/r/main", "o/r"), clone("/w/q/main", "o/r", trees)], { finds: { req: found([pr("o/r", 5)]), w0: found([pr("o/r", 5)]) }, prs: [pr("o/r", 5), pr("o/r", 6, { state: "MERGED" })] });
      const some = at([{ path: "/w/q/review-6" }]);
      return [
        { start: true, run: some },
        list("", { run: some }),
        { method: "watch", params: { paths: ["/w/r/main"] }, run: some },
        list("", { run: some }),
        { method: "watch", params: { paths: ["/w/r/main", "/w/q/main"] }, run: some },
        list("", { run: some }),
        { method: "detail", params: { repo: "O/R", number: 5 }, run: some },
        list("", { run: at([{ path: "/w/q/review-6" }, { path: "/w/q/review-5", branch: "feat/5" }]) }),
        { method: "detail", params: { repo: "o/r", number: 5 }, run: at([{ path: "/w/q/review-5", branch: "feat/other" }]) },
      ];
    })(),
  },
  {
    name: "list-cleanups",
    about: "what was asked with 終わったら片付ける and whether it is done; one whose worktree is gone is forgotten",
    now: NOW,
    folders: [APP],
    files: {
      ...watched(APP),
      "cleanups.json": {
        cleanups: [
          { repo: "o/r", number: 5, kind: "merge", at: NOW - HOUR },
          { repo: "O/r", number: 6, kind: "sendBack", sha: "abc1234", at: NOW - HOUR },
          { repo: "o/r", number: 7, kind: "sendBack", at: NOW - HOUR, problem: "未コミットの変更（1 件）があるので、自動では片付けませんでした。" },
          { repo: "o/r", number: 8, kind: "merge", at: NOW - HOUR },
          { repo: "o/r", number: 9, kind: "sendBack", at: NOW - HOUR },
          { repo: "o/r", number: 10, kind: "merge", at: NOW - HOUR },
          { repo: "o/r", number: 11, kind: "merge", at: NOW - HOUR },
          { repo: "o/r", number: 12, kind: "sendBack", at: NOW - HOUR },
          { repo: "else/where", number: 1, kind: "merge", at: NOW - HOUR },
          { repo: "o/r", number: 13, kind: "other", at: NOW },
          { repo: "o/r", number: "14", kind: "merge", at: NOW },
          { repo: "o/r", number: 15, kind: "merge", sha: 5, at: NOW },
          null,
          5,
        ],
      },
    },
    run: world(app([{ path: "/w/review-r-5" }, { path: "/w/review-6" }, { path: "/w/review-r-7" }, { path: "/w/work-8", branch: "feat/8" }, { path: "/w/work-9", branch: "feat/9" }, { path: "/w/review-r-12" }]), {
      finds: { w0: found([6, 7].map((n) => pr("o/r", n, { changes: { nodes: [{ viewerDidAuthor: true, submittedAt: ago(n === 6 ? HOUR + MINUTE : 2 * HOUR) }] } }))) },
      prs: [
        pr("o/r", 5, { state: "MERGED" }),
        ...[6, 7].map((n) => pr("o/r", n)),
        pr("o/r", 8, { state: "MERGED" }),
        pr("o/r", 9, { state: "CLOSED" }),
        pr("o/r", 10, { state: "MERGED" }),
        // #11 is not answered: that says nothing of its worktree.
        pr("o/r", 12, { changes: { nodes: [{ viewerDidAuthor: false, submittedAt: ago(0) }, { viewerDidAuthor: true, submittedAt: ago(MINUTE) }, { viewerDidAuthor: true, submittedAt: ago(3 * HOUR) }, { viewerDidAuthor: true, submittedAt: null }, null] } }),
      ],
    }),
    calls: [start, list("is:open author:someone"), list("is:open"), list("is:merged"), detail(5)],
  },
  {
    name: "list-cleanups-primary",
    about: "the primary checkout on a pull request's branch is never to be removed",
    now: NOW,
    folders: [APP],
    files: { ...watched(APP), "cleanups.json": { cleanups: [{ repo: "o/r", number: 5, kind: "merge", at: NOW - HOUR }, { repo: "o/r", number: 5, kind: "sendBack", at: NOW }] } },
    run: world([{ ...clone(APP, "o/r"), primary: { path: APP, branch: "feat/5" } }], { finds: { w0: found([pr("o/r", 5)]) }, prs: [pr("o/r", 5, { state: "MERGED" })] }),
    calls: [start, list("")],
  },
  {
    name: "list-review-sessions",
    about: "the sessions sent a review, and those whose review is posted; one sent more than 7 days ago is forgotten",
    now: NOW,
    folders: [APP],
    files: {
      ...watched(APP),
      "session-removals.json": {
        sessions: [
          { sessionId: "posted", repo: "O/r", number: 5, at: NOW - HOUR, before: "old" },
          { sessionId: "again", repo: "o/r", number: 5, at: NOW },
          { sessionId: "earlier", repo: "o/r", number: 6, at: NOW - HOUR, before: "https://github.com/o/r/pull/1#c" },
          { sessionId: "waiting", repo: "o/r", number: 7, at: NOW - HOUR },
          { sessionId: "late", repo: "o/r", number: 5, at: NOW + MINUTE },
          { sessionId: "old", repo: "o/r", number: 5, at: NOW - 7 * 24 * HOUR - 1 },
          { sessionId: "week", repo: "o/r", number: 8, at: NOW - 7 * 24 * HOUR },
          { sessionId: 5, repo: "o/r", number: 5, at: NOW },
          { sessionId: "bad", repo: "o/r", number: 5, at: NOW, before: null },
        ],
      },
    },
    run: world(app([{ path: "/w/review-r-5" }, { path: "/w/review-r-9" }]), {
      finds: (v) => (v.w0?.includes("label:x") ? {} : { req: found([5, 6, 7].map((n) => pr("o/r", n, n === 7 ? {} : { recent: { nodes: [comment(mark("changes"), { createdAt: ago(HOUR + MINUTE) })] } }))) }),
      prs: [detailed(5, { recent: { nodes: [comment(mark("mergeable"), { createdAt: ago(0) })] } })],
    }),
    calls: [start, list(""), list("label:x"), detail(5)],
  },
  {
    name: "list-files-broken",
    about: "files that are no JSON start from none; the page says so only of the watched repositories",
    now: NOW,
    folders: [APP],
    files: { "watched.json": "{ broken", "cleanups.json": "[", "session-removals.json": "", "review-sessions.json": "x" },
    run: world(app([{ path: "/w/review-r-5" }]), { prs: [pr("o/r", 5, { state: "MERGED" })] }),
    calls: [start, list(""), { method: "watched" }, detail(5), { method: "watch", params: { paths: [] } }, { method: "watched" }, list("")],
  },
  {
    name: "list-files-odd",
    about: "what the files hold in place of a list is none",
    now: NOW,
    folders: [APP],
    files: { "watched.json": '{"paths":"x"}', "cleanups.json": "null", "session-removals.json": '{"sessions":{}}' },
    run: world(app([{ path: "/w/review-r-5" }]), { prs: [pr("o/r", 5, { state: "MERGED" })] }),
    calls: [start, list(""), { method: "watched" }, { method: "watch", params: { paths: [] } }],
  },
  {
    name: "list-cannot-be-watched",
    about: "why each watched repository cannot be seen",
    now: NOW,
    folders: [APP, "/w/slow", "/w/local", "/w/twin"],
    files: watched("/w/away", "/w/slow", "/w/local", APP, "/w/twin", APP),
    run: world([...app(), clone("/w/slow", "o/slow"), { path: "/w/local", origin: "/srv/local.git\n" }, clone("/w/twin", "O/R")], { finds: { w0: found([pr("o/r", 1)]) } }, (dir, step) => (dir === "/w/slow" ? slowAt("--git-common-dir")(dir, step) : undefined)),
    calls: [start, list(""), { method: "watched" }],
  },
  {
    name: "list-folders-again",
    about: "the list of the folders is used while it is made again after 5 minutes; a clone git cannot read is left out meanwhile",
    now: NOW,
    folders: [APP, "/w/b"],
    files: watched(APP, "/w/b"),
    run: world([...app(), clone("/w/b", "o/b")], { finds: { req: found([pr("o/b", 3)]) } }),
    calls: [
      start,
      list(""),
      list("", { now: NOW + 5 * MINUTE - 1 }),
      list("", { now: NOW + 5 * MINUTE, run: world(app(), { finds: { req: found([pr("o/b", 3)]) } }) }),
      list(""),
      // The folders are others: listed again behind the answer, too.
      list("", { folders: [APP, "/w/c"], run: world([...app(), clone("/w/c", "o/c")]) }),
      list("", { folders: [APP, "/w/c"], run: world([...app(), clone("/w/c", "o/c")]) }),
      list("", { folders: [APP, "/w/c"], run: world(app(), {}, slowAt("worktree list")) }),
    ],
  },
  {
    name: "list-before-the-folders",
    about: "a list asked for before the folders were listed waits for them, and goes on when git fails in them all",
    now: NOW,
    folders: [APP],
    files: watched(APP),
    run: world(app()),
    calls: [{ start: true, run: world(app(), {}, slowAt("")) }, list(""), list("", { now: NOW + HOUR, run: world(app(), {}, slowAt("")) }), list("")],
  },
  {
    name: "list-github-fails",
    about: "why GitHub could not be read, or what it answered with why not the rest",
    now: NOW,
    folders: [APP],
    files: watched(APP),
    calls: [
      { start: true, run: world(app()) },
      ...Object.values(failures).flatMap((e) => [list("", { run: world(app(), failsWith(e)) }), { ...detail(5), run: world(app(), failsWith(e)) }]),
      list("", { run: world(app(), failsWith(execError({ stdout: '{"data":{"req":{"issueCount":2,"nodes":[]}},"errors":[{"message":"a"},{"message":"b"},{"message":"a"},{"message":""},{},null]}' }))) }),
      list("", { run: world(app(), failsWith(execError({ stdout: `{"errors":[{"message":"${"長".repeat(301)}"}],"data":null}` }))) }),
      list("", { run: world(app(), failsWith('{"data":null,"errors":"x"}')) }),
      list("", { run: world(app(), failsWith("no JSON")) }),
      list("", { run: world(app(), failsWith(execError({ stdout: 'no JSON "data"' }))) }),
      { ...detail(5), run: world(app(), failsWith("no JSON")) },
      { ...detail(5), run: world(app(), failsWith("{}")) },
      { ...detail(5), run: world(app(), failsWith('{"data":{"repository":null}}')) },
    ],
  },
  {
    name: "list-fields",
    about: "each field of a pull request as GitHub gives it; what is no pull request is left out",
    now: NOW,
    folders: [APP],
    files: watched(APP),
    run: world(app(), {
      finds: {
        req: found([
          pr("o/r", 1, { isDraft: true, author: null, labels: { nodes: [{ name: "bug", color: "d73a4a" }, { name: "x", color: "red" }, { name: "", color: "d73a4a" }, { name: "UP", color: "D73A4A" }, null, {}] }, reviewDecision: "APPROVED", statusCheckRollup: { state: "SUCCESS" }, totalCommentsCount: 12 }),
          pr("o/r", 2, { isCrossRepository: true, headRepositoryOwner: { login: "you" }, headRefName: "main", reviewDecision: "CHANGES_REQUESTED", statusCheckRollup: { state: "ERROR" }, mergeable: "CONFLICTING", maintainerCanModify: true }),
          pr("o/r", 3, { isCrossRepository: true, headRepositoryOwner: null, reviewDecision: "REVIEW_REQUIRED", statusCheckRollup: { state: "EXPECTED" }, viewerDidAuthor: true, headRefOid: SHA.toUpperCase() }),
          pr("o/r", 4, { headRepositoryOwner: { login: "o" }, reviewDecision: "", statusCheckRollup: { state: "FAILURE" }, headRefOid: null, createdAt: null, updatedAt: null, totalCommentsCount: null, labels: null, recent: null, changes: null, mergeable: "UNKNOWN" }),
          pr("o/r", 5, { statusCheckRollup: { state: "PENDING" }, title: "絵文字 😀 と \u0000 と <b>", headRefName: "日本語/枝", changes: { nodes: [{ viewerDidAuthor: true, submittedAt: "2026-11-17T09:00:00Z" }, { viewerDidAuthor: true, submittedAt: "2026-11-17T20:00:00+09:00" }, { viewerDidAuthor: true, submittedAt: "never" }] } }),
          pr("o/r", 6, { state: "DRAFT" }),
          pr("o/r", 7, { url: "https://example.com/o/r/pull/7" }),
          pr("o/r", 8, { url: null }),
          pr("o/r", 9, { title: null }),
          pr("o/r", 10, { number: "10" }),
          pr("o/r", 11, { repository: null }),
          pr("o/r", 12, { headRefName: null }),
          pr("o/r", 13, { statusCheckRollup: { state: "NEW" }, reviewDecision: "NEW", headRefOid: "", author: { login: "" } }),
        ], 20),
      },
    }),
    calls: [start, list("")],
  },
  {
    name: "list-marks",
    about: "the verdict of the latest comment I wrote with a mark, as it is on GitHub since the first versions",
    now: NOW,
    folders: [APP],
    files: watched(APP),
    run: world(app(), {
      finds: {
        req: found(
          [
            [comment(`## 🤖 Agent によるレビュー\n\n問題ありません。\n\n${mark("mergeable")}`)],
            [comment(mark("changes")), comment(mark("mergeable"), { viewerDidAuthor: false, url: "c2" })],
            [comment(`${mark("mergeable")}\n${mark("changes", OTHER_SHA)}`), comment("ありがとう", { url: "c2" })],
            [comment(`<!--gasho-review\n verdict=CHANGES\tSHA=${SHA.slice(0, 7).toUpperCase()}-->`, { createdAt: null })],
            [comment(`<!-- GASHO-REVIEW verdict=mergeable　sha=${SHA} -->`)],
            ...["<!-- gasho-review verdict=mergeable sha=012345 -->", `<!-- gasho-review verdict=mergeable sha=${SHA}0 -->`, `<!-- gasho-reviewverdict=mergeable sha=${SHA} -->`, `<!-- gasho-review verdict=other sha=${SHA} -->`, `<!- gasho-review verdict=mergeable sha=${SHA} -->`, `<!-- gasho-review verdict=mergeable sha=${SHA} by=x -->`, `<!-- gasho-review sha=${SHA} verdict=mergeable -->`].map((b) => [comment(b)]),
            [comment(`<!-- <!-- gasho-review verdict=changes sha=${SHA} --> -->`)],
            [comment(`<!-- gasho-review verdict=mergeable sha=0123456g --><!-- gasho-review verdict=changes sha=0123456 -->`)],
            [comment(5), comment(mark("mergeable"), { url: null }), comment(mark("changes"), { url: "" }), null],
          ].map((nodes, i) => pr("o/r", i + 1, { recent: { nodes } })),
        ),
      },
    }),
    calls: [start, list("")],
  },
  {
    name: "watched",
    about: "the repositories watched, each once and 30 at most, without gh",
    now: NOW,
    files: { "watched.json": { paths: ["/w/b", "/w/a", "/w/b", 5, null, ...allNumbers(40, 40).map((n) => `/w/r${n}`)] } },
    calls: [start, { method: "watched" }, { method: "watched", params: { x: 1 } }],
  },
  {
    name: "watched-not-readable",
    about: "while the file cannot be read, why is said and nothing is saved over it; the page still lists the rest",
    now: NOW,
    folders: [APP],
    files: { "watched.json/kept.txt": "x\n" },
    run: world(app(), { finds: { req: found([pr("o/r", 1)]) } }),
    calls: [start, { method: "watched" }, { method: "watch", params: { paths: [APP] } }, { method: "watch", params: { paths: "x" } }, list("")],
  },
  {
    name: "watch",
    about: "what the dialog was offered in the last 5 minutes is watched without listing the folders again; one it was not offered lists them again",
    now: NOW,
    folders: ["/w/a", "/w/b", "/w/c", "/w/d", "/w/local"],
    calls: ((): Scene["calls"] => {
      const some = [clone("/w/a", "o/a"), clone("/w/b", "o/b"), { path: "/w/local", origin: null }];
      const more = [...some, clone("/w/c", "o/c")];
      const watch = (paths: unknown, over: Partial<SceneCall> = {}): SceneCall => ({ method: "watch", params: { paths }, run: world(more), ...over });
      return [
        { start: true, run: world(some) },
        watch(["/w/a"], { now: NOW + 4 * MINUTE }),
        watch(["/w/a", "/w/c"]),
        // Within 30 seconds of that, one still not there is refused without listing them again.
        watch(["/w/a", "/w/d", "/w/local", "/w/e"], { now: NOW + 4 * MINUTE + 10_000 }),
        watch(["/w/a", "/w/c", "/w/b"], { now: NOW + 11 * MINUTE }),
        watch(["/w/a", "/w/c", "/w/b"]),
        watch(["/w/b", "/w/b", "/w/a"]),
        watch(allNumbers(31, 31).map((n) => `/w/r${n}`)),
        watch([...allNumbers(30, 30).map(() => "/w/a"), "/w/b"]),
        watch(["/w/a", 5]),
        watch("/w/a"),
        watch(undefined),
        { method: "watch", run: world(more) },
        { method: "watched" },
        watch([]),
      ];
    })(),
  },
  {
    name: "detail",
    about: "the side panel: the body, the latest comments with the verdict among them, the checks of the head, and where it is here",
    now: NOW,
    folders: [APP],
    calls: ((): Scene["calls"] => {
      const at = world(app([{ path: "/w/review-r-5", branch: "feat/5" }, { path: "/w/review-r-7" }]), {
        prs: [
          detailed(5, {
            // The latest few hold no mark; an older comment of the 30 does.
            recent: { nodes: [comment("見ました", { viewerDidAuthor: false, url: "c3" })] },
            comments: {
              totalCount: 45,
              nodes: [
                { author: { login: "me" }, viewerDidAuthor: true, body: `## 🤖 Agent によるレビュー\n${mark("mergeable")}`, url: "c1", createdAt: "2026-11-16T00:00:00Z" },
                { author: { login: "you" }, viewerDidAuthor: false, body: "見ました", url: "c3" },
                { author: null, body: "", url: "c4", createdAt: null },
                { author: null, body: 3, url: "bad" },
                null,
              ],
            },
            ...checks([
              run("test", "COMPLETED", "SUCCESS", "https://github.com/o/r/actions/runs/1"),
              run("build", "IN_PROGRESS", null, "javascript:alert(1)"),
              ...["FAILURE", "TIMED_OUT", "CANCELLED", "ACTION_REQUIRED", "STARTUP_FAILURE", "NEUTRAL", "SKIPPED", "STALE", "NEW", null].map((c) => run(`run ${c}`, "COMPLETED", c)),
              run("", "COMPLETED", "SUCCESS"),
              run(null, "QUEUED", null),
              status("ci/legacy", "ERROR", { targetUrl: "https://ci.example.com/1", description: "壊れた" }),
              ...["SUCCESS", "FAILURE", "PENDING", "EXPECTED", "NEW", null].map((s) => status(`status ${s}`, s, { targetUrl: "http://ci.example.com", description: "" })),
              status("", "SUCCESS"),
              { __typename: "Other", name: "x" },
              null,
            ]),
          }),
          detailed(6, { body: null, isCrossRepository: true, headRepositoryOwner: { login: "you" }, recent: { nodes: [comment(mark("changes"))] }, comments: null, commits: null }),
          detailed(7, { isCrossRepository: true, comments: { nodes: [comment("a"), comment("b")] }, commits: { nodes: [] } }),
          detailed(8, { state: "ODD" }),
          pr("x/no-clone", 9),
        ],
      });
      return [
        { start: true, run: at },
        ...[detail(5), detail(6), detail(7), detail(8), detail(99), { method: "detail", params: { repo: "x/no-clone", number: 9 } }, detail(5, { fresh: true }), detail(5, { fresh: "true" })].map((c) => ({ ...c, run: at })),
        // git cannot read the clone, or list the folders.
        { ...detail(5), run: world(app(), { prs: [detailed(5)] }, slowAt("worktree list")) },
        { ...detail(5), folders: ["/w/other"], run: world(app(), { prs: [detailed(5)] }, slowAt("")) },
        ...[0, -1, 1.5, 1e9, 1e9 + 1, "5", null].map((n) => ({ ...detail(n), run: at })),
        ...["o", "o/r/x", "-o/r", "o/ r", "", 5, null, `${"o".repeat(101)}/r`, "../.."].map((repo) => ({ method: "detail", params: { repo, number: 5 }, run: at })),
        { method: "detail", run: at },
      ];
    })(),
  },
  {
    name: "cleanup",
    about: "a review worktree to remove once what was asked is done: asked, claimed by one page at a time, failed, asked again, forgotten",
    now: NOW,
    calls: [
      start,
      ...[null, {}, { repo: "o/r" }, { repo: "o/r", number: 1 }, { repo: "o/r", number: 1, action: "x" }, { repo: "o/r", number: 1, action: "follow" }, { repo: "o/r", number: 1, action: "follow", kind: "mend" }].map((params) => ({ method: "cleanup", params })),
      ...[null, 5, "", "0123456g", "012345", "0".repeat(41)].map((sha) => cleanup(1, "follow", { kind: "merge", sha })),
      cleanup(1, "claim"),
      cleanup(1, "follow", { kind: "merge", sha: SHA.slice(0, 7).toUpperCase() }),
      cleanup(2, "follow", { kind: "sendBack", sha: SHA }, { now: NOW + 1 }),
      cleanup(3, "follow", { kind: "sendBack" }),
      cleanup(1, "claim", { repo: "O/R" }),
      cleanup(1, "claim", {}, { now: NOW + 2 * MINUTE }),
      cleanup(1, "claim", {}, { now: NOW + 2 * MINUTE + 1 }),
      // Its claim is over, and so is that of one asked again.
      cleanup(1, "fail", { problem: "  片付けられない  " }),
      cleanup(1, "claim"),
      cleanup(1, "follow", { repo: "O/R", kind: "sendBack" }, { now: NOW + 3 * MINUTE }),
      cleanup(1, "claim"),
      cleanup(2, "claim"),
      cleanup(2, "follow", { kind: "merge" }),
      cleanup(2, "claim"),
      ...[undefined, 5, "  ", `${"長い".repeat(249)}😀い`].map((problem) => cleanup(3, "fail", { problem })),
      cleanup(9, "fail", { problem: "x" }),
      cleanup(9, "forget"),
      cleanup(3, "forget"),
      cleanup(3, "claim"),
    ],
  },
  {
    name: "cleanup-most",
    about: "the oldest is left out past 200; what is not right in the file too",
    now: NOW,
    files: { "cleanups.json": { cleanups: [...allNumbers(200, 200).map((number) => ({ repo: "o/r", number, kind: "merge", at: NOW })), { repo: "o/r", number: 300 }, null] } },
    calls: [start, cleanup(201, "follow", { kind: "merge" }), cleanup(200, "claim"), cleanup(199, "claim"), cleanup(198, "follow", { kind: "merge" })],
  },
  {
    name: "cleanup-broken",
    files: { "cleanups.json": "{ broken", "session-removals.json": "[", "review-sessions.json": "" },
    calls: [start, cleanup(1, "claim"), cleanup(1, "follow", { kind: "merge" }), session("track", { repo: "o/r", number: 1 }), { method: "trackReview", params: { sessionId: "s1", repo: "o/r", number: 1 } }],
  },
  {
    name: "review-session",
    about: "a session to remove once its review is posted: tracked, claimed by one page at a time, forgotten",
    now: NOW,
    calls: [
      start,
      ...[null, {}, { sessionId: 5 }, { sessionId: "" }, { sessionId: "a b" }, { sessionId: "a".repeat(101) }, { sessionId: "s1" }, { sessionId: "s1", action: "x" }].map((params) => ({ method: "reviewSession", params })),
      ...[{}, { before: null }, { before: 5 }, { before: "u".repeat(501) }, { repo: "o/r" }, { repo: "o", number: 1 }].map((params) => session("track", params)),
      session("claim"),
      session("track", { repo: "o/r", number: 5, before: "https://github.com/o/r/pull/5#c" }),
      session("track", { sessionId: "s-_2".repeat(25), repo: "O/R", number: 6, before: "" }, { now: NOW + 1 }),
      session("track", { sessionId: "s3", repo: "o/r", number: 5, before: "u".repeat(500) }),
      session("claim"),
      session("claim", {}, { now: NOW + 2 * MINUTE }),
      session("claim", {}, { now: NOW + 2 * MINUTE + 1 }),
      session("track", { repo: "o/r", number: 7 }),
      session("claim"),
      session("forget", { sessionId: "s4" }),
      session("forget"),
      session("claim"),
    ],
  },
  {
    name: "review-session-most",
    now: NOW,
    files: { "session-removals.json": { sessions: allNumbers(200, 200).map((n) => ({ sessionId: `s${n}`, repo: "o/r", number: n, at: NOW })) } },
    calls: [start, session("track", { repo: "o/r", number: 1 }), session("claim", { sessionId: "s200" }), session("track", { sessionId: "s9", repo: "o/r", number: 9 })],
  },
  {
    name: "track-review",
    about: "a session whose end of the review is notified",
    now: NOW,
    files: { "review-sessions.json": { sessions: allNumbers(200, 200).map((n) => ({ sessionId: `s${n}`, repo: "o/r", number: n, at: NOW })) } },
    calls: [start, ...[null, { sessionId: "a b", repo: "o/r", number: 1 }, { sessionId: "s1", repo: "o/r" }, { sessionId: "s1", number: 1 }, { sessionId: "s1", repo: "o/r", number: 1 }, { sessionId: "new", repo: "o/r", number: 1 }].map((params) => ({ method: "trackReview", params }))],
  },
  {
    name: "images",
    about: "addresses that are none of an image pasted on GitHub are not read",
    now: NOW,
    calls: [start, { method: "images", params: { urls: [] } }, { method: "images", params: { urls: ["https://example.com/a.png", "https://github.com/user-attachments/files/1/a.png", 5, null, "https://github.com/user-attachments/assets/00000000-0000-4000-8000-00000000000"] } }, { method: "images" }, { method: "images", params: { urls: "x" } }],
  },
];

// The folders are listed behind the answers, with files read between the commands: that is waited for.
export default scenes.map((s): Scene => ({ ...s, calls: s.calls.map((c) => ({ settleMs: 10, ...c })) }));
