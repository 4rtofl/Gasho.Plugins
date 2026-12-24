// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the samples of test/samples/ are recorded from (npm run samples -- github; test/samples.ts).
import { readFileSync } from "node:fs";
import { execError } from "../../test/daemon.ts";
import type { Scene, SceneAnswer, SceneCall, SceneRun, SceneSession } from "../../test/samples.ts";

const fixture = (name: string) => readFileSync(new URL(`fixtures/${name}`, import.meta.url), "utf8");
const json = <T = Record<string, unknown>>(name: string) => JSON.parse(fixture(name)) as T;
const of = (owner: string, name: string): SceneSession => ({ cwd: "/w/app", github: { owner, name }, gitBranch: "main" });
const plugins = of("4rtofl", "GashoPlugins");
const gasho = of("4rtofl", "Gasho");
const app = of("o", "r");
const fails = (o: Parameters<typeof execError>[0]) => () => execError(o);
const text = (v: unknown) => JSON.stringify(v);

// ---- Actions ----

const runs = json<Record<string, unknown>[]>("run-list.json");
const failed = json<Record<string, unknown> & { jobs: (Record<string, unknown> & { steps: Record<string, unknown>[] })[] }>("run-failed.json");
const aRun = (id: number, over: Record<string, unknown> = {}) => ({ databaseId: id, url: `https://github.com/o/r/actions/runs/${id}`, status: "completed", conclusion: "success", ...over });
/** gh's answers to a read of runs: those of a branch are of it alone. */
const runList: SceneRun = ({ args }) => {
  if (args[0] === "workflow") return fixture("workflow-list.json");
  const at = args.indexOf("--branch");
  return text(at < 0 ? runs : runs.filter((r) => r.headBranch === args[at + 1]));
};
/** A list of these runs and workflows. */
const listOf = (of: string, workflows = "[]"): SceneRun => ({ args }) => (args[0] === "workflow" ? workflows : of);
/** One run, and what its jobs' logs are. */
const runOf = (run: unknown, log: SceneAnswer | SceneRun = "") => ((ran) => (ran.args[0] === "run" ? (typeof run === "string" ? run : text(run)) : typeof log === "function" ? log(ran) : log)) satisfies SceneRun;
/** A run whose one job failed in a step of these times, with this log. */
const logged = (step: Record<string, unknown> | undefined, log: string): SceneCall => ({
  method: "run",
  params: { id: 1 },
  run: runOf(
    aRun(1, {
      conclusion: "failure",
      jobs: [
        {
          databaseId: 5,
          name: "test",
          status: "completed",
          conclusion: "failure",
          completedAt: "2026-11-17T10:01:00Z",
          steps: [{ number: 1, name: "before", status: "completed", conclusion: "success", startedAt: "2026-11-17T10:00:00Z", completedAt: "2026-11-17T10:00:01Z" }, ...(step ? [{ number: 2, name: "it", status: "completed", conclusion: "failure", ...step }] : [])],
        },
      ],
    }),
    log,
  ),
});
/** The lines of a log, each with its time ("04.1" is 10:00:04.1). */
const stamped = (day: string, lines: [string, string][]) => lines.map(([at, line]) => `${day}T10:00:${at}000000Z ${line}`).join("\n");

const refused = (method: string, params: Record<string, unknown>, session?: SceneSession | null): SceneCall => ({ method, params, ...(session === undefined ? {} : { session }) });

/** What every method checks first, of `method` with its other params. */
const places = (method: string, params: Record<string, unknown>): SceneCall[] => [
  refused(method, params, null),
  refused(method, { ...params, repo: null }),
  refused(method, { ...params, repo: 3 }),
  refused(method, { ...params, repo: "x".repeat(501) }),
  refused(method, { ...params, repo: "none" }),
  refused(method, { ...params, repo: "local" }),
  refused(method, params, { cwd: "/w" }),
];

/** Each failure of gh that has words of its own, and some that have not. */
const FAILURES: Parameters<typeof execError>[0][] = [
  { code: "ENOENT" },
  { code: 4, stderr: "To get started with GitHub CLI, please run:  gh auth login\n" },
  { stderr: "HTTP 401: Bad credentials (https://api.github.com/graphql)\n" },
  { stderr: "error: authentication required\n" },
  { killed: true },
  { tooLarge: true },
  { stderr: "gh: Not Found (HTTP 404)\n" },
  { stderr: "GraphQL: Could not resolve to a Repository with the name 'o/r'. (repository)\n" },
  { stderr: "HTTP 502: Bad Gateway\nmore\n" },
  { stdout: '{"message":"Server Error"}', stderr: "\n gh: Server Error (HTTP 500)\n" },
  { stdout: '{"message":"Server Error"}' },
  { stdout: "said on stdout\n" },
  { stderr: "" },
  { stderr: `${"x".repeat(199)}👍🏽 and more\n` },
];

// ---- Projects ----

const NO_PROJECT_SCOPE =
  "Your token has not been granted the required scopes to execute this query. The 'projectsV2' field requires one of the following scopes: ['read:project'], but your token has only been granted the: ['gist', 'read:org', 'repo', 'workflow'] scopes.";
const ref = (number: number, closed: boolean, over: Record<string, unknown> = {}) => ({ number, title: `P${number}`, url: `https://github.com/orgs/o/projects/${number}`, closed, items: { totalCount: 0 }, ...over });
const projects = (repository: unknown) => text({ data: { repository } });
const cursorOf = (args: string[]) => args.find((a) => a.startsWith("cursor="))?.slice(7);

let ids = 0;
const item = (content: unknown, extra: Record<string, unknown> = {}) => ({ id: `I${++ids}`, type: "X", isArchived: false, content, fieldValues: { nodes: [] }, ...extra });
const select = (id: string, name: string, options: unknown = [{ id: "a", name: "A" }]) => ({ __typename: "ProjectV2SingleSelectField", id, name, options });
const board = (over: Record<string, unknown> = {}, repository: Record<string, unknown> = {}) =>
  projects({
    nameWithOwner: "o/r",
    ...repository,
    owner: { projectV2: { number: 1, title: "P", url: "https://github.com/orgs/o/projects/1", closed: false, fields: { nodes: [select("F", "Stage")] }, views: { nodes: [] }, items: { pageInfo: { hasNextPage: false, endCursor: null }, nodes: [] }, ...over } },
  });
const page = (n: number, next: string | null) => board({ items: { pageInfo: { hasNextPage: next !== null, endCursor: next }, nodes: [item({ __typename: "DraftIssue", title: `on page ${n}` })] } });
const view = (layout: string, ...of: unknown[]) => ({ layout, verticalGroupByFields: { nodes: of } });

// ---- Packages ----

const NO_PACKAGE_SCOPE = { stderr: "gh: You need at least read:packages scope to list packages. (HTTP 403)\n", stdout: '{"message":"You need at least read:packages scope to list packages."}' };
/** The answer that says whose the repository is. */
const ownerAnswer = (typename: string, login: string, repo: string, viewer = "someone") => text({ data: { repository: { nameWithOwner: repo, owner: { __typename: typename, login } }, viewer: { login: viewer } } });
const npm = json<{ name: string }[]>("packages-org-npm.json");
const hub = text(npm.find((p) => p.name === "gasho-hub"));
const pkg = (name: unknown, repo: string, over: Record<string, unknown> = {}) => ({ package_type: "npm", name, html_url: `https://github.com/orgs/4rtofl/packages/npm/package/${String(name)}`, visibility: "private", version_count: 2, created_at: "2026-11-14T12:20:33Z", repository: { full_name: repo }, ...over });
/** gh's answers by the path of the REST API ("graphql": whose the repository is). */
const rest = (answer: (path: string, args: string[]) => SceneAnswer | undefined, owner = ownerAnswer("Organization", "4rtofl", "4rtofl/Gasho")): SceneRun => ({ args }) => {
  const path = args[1] ?? "";
  return answer(path, args) ?? (path === "graphql" ? owner : "[]");
};
const version = (id: number, name: string, over: Record<string, unknown> = {}) => ({ id, name, created_at: `2026-11-01T00:00:${String(id % 60).padStart(2, "0")}Z`, html_url: `https://github.com/orgs/4rtofl/packages/npm/x/${id}`, ...over });
const tagged = (id: number, name: string, tags: unknown) => version(id, name, { metadata: { package_type: "container", container: { tags } } });
/** A read of a package of this type with these versions: what installs it. */
const installs = (type: string, name: string, versions: unknown[], repo = "O/X"): SceneCall => ({
  method: "package",
  params: { type, name },
  session: of("O", "X"),
  run: rest((path) => (path === "graphql" ? undefined : path.includes("/versions") ? text(versions) : text(pkg(name, repo, { package_type: type, html_url: "https://github.com/orgs/O/packages/x" }))), ownerAnswer("Organization", "O", repo)),
});

export default [
  {
    name: "runs",
    about: "The runs of a repository with its workflows and branches (real output); of a workflow, of a branch; read again; more than are sent.",
    session: { ...plugins, repos: [{ path: "lib", github: { owner: "o", name: "lib.x_y-1" } }] },
    run: runList,
    calls: [
      { method: "runs", params: {} },
      { method: "runs", params: { fresh: true } },
      { method: "runs", params: { repo: "lib" } },
      { method: "runs", params: { workflow: 418449472 } },
      { method: "runs", params: { workflow: "418449472", branch: "main" } },
      { method: "runs", params: { branch: String(runs.at(-1)?.headBranch) } },
      { method: "runs", params: { branch: "feat/97-new-github", fresh: true } },
      { method: "runs", params: { workflow: "", branch: "" } },
      { method: "runs", params: { branch: null } },
      { method: "runs", params: null },
      { method: "runs", params: {}, run: listOf(text(Array.from({ length: 51 }, (_, i) => aRun(i + 1)))) },
      { method: "runs", params: {}, run: listOf(text(Array.from({ length: 50 }, (_, i) => aRun(i + 1)))) },
    ],
  },
  {
    name: "runs-odd",
    about: "What is odd in gh's runs and workflows is left out; a run's state from its status and conclusion.",
    session: app,
    calls: [
      {
        method: "runs",
        params: {},
        run: listOf(
          text([
            { databaseId: 1, url: "javascript:alert(1)" },
            { url: "https://github.com/o/r/actions/runs/2" },
            null,
            "x",
            [],
            aRun(0),
            aRun(3, { number: 0, attempt: 0, workflowDatabaseId: "4", workflowName: "", name: "named", displayTitle: 3, headBranch: "", event: null, createdAt: "0001-01-01T00:00:00Z", startedAt: "", updatedAt: "0001-01-01T00:00:00Z" }),
            // home-assistant/core, run 44044536578: a workflow whose file GitHub could not read has no name, and never started.
            { attempt: 1, conclusion: "startup_failure", createdAt: "2026-11-17T08:10:52Z", databaseId: 44044536578, displayTitle: "Remove redundant manager check in Bluetooth config flow (#193043)", event: "push", headBranch: "dev", name: "", number: 15, startedAt: "2026-11-17T08:10:52Z", status: "completed", updatedAt: "2026-11-17T08:10:52Z", url: "https://github.com/home-assistant/core/actions/runs/44044536578", workflowDatabaseId: 1396333, workflowName: "" },
            aRun(5, { headBranch: "dev" }),
          ]),
          text([{ id: 2, name: "Old", path: "x.yml", state: "disabled_manually" }, { id: 3, name: "No path", state: "active" }, { id: 0, name: "zero" }, { id: 4, name: "" }, { id: "5", name: "text" }, null]),
        ),
      },
      {
        method: "runs",
        params: {},
        run: listOf(
          text([
            ...["success", "failure", "timed_out", "startup_failure", "cancelled", "skipped", "neutral", "stale", "action_required", "SUCCESS", "", null, "other"].map((conclusion, i) => aRun(i + 1, { conclusion })),
            ...["in_progress", "waiting", "action_required", "queued", "pending", "requested", "IN_PROGRESS", "", null].map((status, i) => aRun(i + 101, { status, conclusion: "" })),
            ...["success", "action_required"].map((conclusion, i) => aRun(i + 201, { status: "", conclusion })),
          ]),
        ),
      },
      { method: "runs", params: {}, run: listOf("not json", "not json") },
      { method: "runs", params: {}, run: listOf("{}", "null") },
      { method: "runs", params: {}, run: listOf("", "") },
    ],
  },
  {
    name: "runs-refused",
    about: "Params that are not right, in the order they are looked at; a repository whose name is not one of GitHub's.",
    session: { cwd: "/w", github: { owner: "o", name: "r" }, repos: [{ path: "local" }] },
    run: runList,
    calls: [
      ...places("runs", { workflow: "x" }),
      ...["x", null, 0, -1, 1.5, "1e3", "-1", "12345678901234567", " 7", true, 2 ** 53].map((workflow) => refused("runs", { workflow })),
      ...["-x", "a b", "a..b", "a~1", "a^", "a:b", "a?", "a*", "a[", "a\\b", "a@{1", "a\u3000b", "a\0", 3, {}, "x".repeat(251)].map((branch) => refused("runs", { branch })),
      { method: "runs", params: { branch: "x".repeat(250) } },
      refused("runs", { workflow: 0, branch: "-x" }),
      ...[["-x", "r"], ["o", "-r"], ["o/x", "r"], ["o", "r/s"], ["o", ".."], ["o", "."], ["o", "r --web"], ["", "r"], ["o", ""], ["o_x", "r"], ["o".repeat(40), "r"], ["o", "r".repeat(101)]].map(([owner, name]) => refused("runs", {}, of(owner!, name!))),
      { method: "runs", params: {}, session: of("a-b", "x.y_z-1") },
      { method: "runs", params: {}, session: of("o".repeat(39), "r".repeat(100)) },
    ],
  },
  {
    name: "runs-failures",
    about: "The words for each failure of gh; which of the reads at the same time fails.",
    session: app,
    calls: [
      ...FAILURES.map((o) => ({ method: "runs", params: {}, run: fails(o) })),
      { method: "runs", params: {}, run: ({ args }) => (args[0] === "workflow" ? execError({ stderr: "HTTP 502: of the workflows\n" }) : "[]") },
      { method: "runs", params: {}, run: ({ args }) => execError({ stderr: `HTTP 502: of ${args[0]}\n` }) },
      { method: "runs", params: { branch: "main" }, run: ({ args }) => (args[0] === "run" && !args.includes("--branch") ? execError({ stderr: "HTTP 502: of every branch\n" }) : "[]") },
      { method: "runs", params: {}, session: of("o", "authentication-app"), run: fails({ stderr: "HTTP 502: Bad Gateway\n" }) },
    ],
  },
  {
    name: "run",
    about: "One run with its jobs and steps, and the end of the failed job's log (real output); a gh without --allow-escape-sequences; an earlier attempt.",
    session: plugins,
    run: runOf(failed, fixture("job-log.txt")),
    calls: [
      { method: "run", params: { id: 43632505661 } },
      { method: "run", params: { id: "43632505661", attempt: "", fresh: true } },
      {
        method: "run",
        params: { id: 43632505661 },
        run: ({ args }) => (args[0] === "run" ? text(failed) : args.includes("--allow-escape-sequences") ? execError({ stderr: "unknown flag: --allow-escape-sequences\n\nUsage:  gh api <endpoint> [flags]\n" }) : fixture("job-log.txt")),
      },
      {
        method: "run",
        params: { id: 43632505661, attempt: 1 },
        run: ({ args }) => (args[0] === "run" ? text(args.includes("--attempt") ? failed : { ...failed, attempt: 2, conclusion: "success", jobs: [] }) : fixture("job-log.txt")),
      },
      { method: "run", params: { id: 43632505661 }, run: runOf({ ...failed, attempt: 2, conclusion: "success", jobs: [] }) },
      { method: "run", params: { id: 43632505661, attempt: "2" }, run: ({ args }) => (args.includes("--attempt") ? text({ ...failed, attempt: 2, jobs: [] }) : "{}") },
      {
        method: "run",
        params: { id: 43632505661 },
        // vercel/next.js, run 44175381613: gh gives year 1 for times that have not come.
        run: runOf({
          ...failed,
          status: "in_progress",
          conclusion: "",
          jobs: [
            {
              databaseId: 1,
              name: "build",
              status: "in_progress",
              conclusion: "",
              startedAt: "2026-11-17T21:02:02Z",
              completedAt: "0001-01-01T00:00:00Z",
              steps: [
                { number: 7, name: "Run actions/cache@27d5ce7", status: "in_progress", conclusion: "", startedAt: "2026-11-17T21:02:19Z", completedAt: "0001-01-01T00:00:00Z" },
                { number: 8, name: "Run pnpm install", status: "pending", conclusion: "", startedAt: "0001-01-01T00:00:00Z", completedAt: "0001-01-01T00:00:00Z" },
              ],
            },
          ],
        }),
      },
      {
        method: "run",
        params: { id: 6 },
        run: runOf(
          aRun(6, {
            attempt: 0,
            jobs: [
              null,
              { name: "no id" },
              { databaseId: 7, name: 3, url: "https://example.com/", steps: [{ number: 3, name: "c" }, { number: 0, name: "z" }, { number: 2, name: "" }, { name: "none" }, { number: 1, name: "a", status: "completed", conclusion: "failure" }, { number: 1, name: "b" }, null] },
              // Failed, and not finished: its log is not there yet.
              { databaseId: 8, name: "failing", status: "completed", conclusion: "failure", completedAt: "0001-01-01T00:00:00Z", steps: "x" },
            ],
          }),
        ),
      },
    ],
  },
  {
    name: "run-refused",
    about: "A run that is not there, params that are not right, and failures of gh.",
    session: { cwd: "/w", github: { owner: "o", name: "r" }, repos: [{ path: "local" }] },
    calls: [
      ...places("run", {}),
      ...["x", undefined, null, 0, 1.5, "", "12345678901234567"].map((id) => refused("run", { id })),
      ...["x", null, 0, 1.5].map((attempt) => refused("run", { id: 1, attempt })),
      { method: "run", params: { id: 9 }, run: () => "{}" },
      { method: "run", params: { id: 9 }, run: () => "not json" },
      { method: "run", params: { id: 9 }, run: fails({ stderr: "failed to get run: HTTP 404: Not Found (https://api.github.com/repos/o/r/actions/runs/9?exclude_pull_requests=true)\n" }) },
      { method: "run", params: { id: 9, attempt: 3 }, run: ({ args }) => (args.includes("--attempt") ? execError({ stderr: "failed to get run: HTTP 404: Not Found (https://api.github.com/repos/o/r/actions/runs/9/attempts/3)\n" }) : text(aRun(9))) },
      ...FAILURES.map((o) => ({ method: "run", params: { id: 9 }, run: fails(o) })),
    ],
  },
  {
    name: "run-logs",
    about: "Only the first failed jobs' logs are read; why a log is not shown.",
    session: plugins,
    calls: [
      {
        method: "run",
        params: { id: 1 },
        run: runOf({ ...failed, jobs: Array.from({ length: 5 }, (_, i) => ({ ...failed.jobs[0], databaseId: 1000 + i })) }, ({ args }) => `2026-11-14T19:31:10.0000000Z of ${args.at(-1)}\n`),
      },
      ...[
        { stderr: "gh: Not Found (HTTP 410)\n" },
        { stderr: "gh: Not Found (HTTP 404)\n" },
        { stderr: "gh: the logs are Gone\n" },
        { tooLarge: true },
        { killed: true },
        { stderr: "HTTP 502: Bad Gateway\n" },
        { stdout: "HTTP 410\n" },
        { code: "ENOENT" },
      ].map((o) => ({ method: "run", params: { id: 1 }, run: runOf(failed, execError(o)) })),
      { method: "run", params: { id: 1 }, run: runOf(failed, ({ args }) => execError({ stderr: args.includes("--allow-escape-sequences") ? "Unknown Flag: --allow-escape-sequences\n" : "gh: Not Found (HTTP 404)\n" })) },
    ],
  },
  {
    name: "logs",
    about: "A failed job's log is cut to the step that failed, without timestamps, colors and markers (real logs, and what the real ones do not have).",
    session: app,
    calls: [
      logged(failed.jobs[0]!.steps.find((s) => s.conclusion === "failure"), fixture("job-log.txt")),
      // Without the step's times: the end of the whole log.
      logged(undefined, fixture("job-log.txt")),
      logged({ startedAt: "0001-01-01T00:00:00Z", completedAt: "2026-11-14T19:31:16Z" }, fixture("job-log.txt")),
      // microsoft/playwright, job 134085053730: step 6 runs ./.github/actions/run-test, whose `npm run itest` fails, and
      // whose steps after it run anyway.
      logged({ startedAt: "2026-11-17T13:49:26Z", completedAt: "2026-11-17T14:07:17Z" }, fixture("job-log-composite.txt")),
      // grafana/grafana, job 134597618775: step 8 fails at 05:30:31, when step 9 (`if: failure()`) runs and fails too.
      logged({ startedAt: "2026-11-18T05:24:52Z", completedAt: "2026-11-18T05:30:31Z" }, fixture("job-log-same-second.txt")),
      // The start of the same, which the last 80 lines leave out.
      logged({ startedAt: "2026-11-18T05:24:52Z", completedAt: "2026-11-18T05:30:31Z" }, fixture("job-log-same-second.txt").split("\n").filter((l, i, all) => i < 20 || i > all.length - 40).join("\n")),
      // Step 5 (npm ci) started and ended at 10:00:04, when step 6 (npm test) started too.
      logged(
        { startedAt: "2026-11-17T10:00:04Z", completedAt: "2026-11-17T10:00:05Z" },
        stamped("2026-11-17", [["04.1", "##[group]Run npm ci"], ["04.1", "npm ci"], ["04.1", "##[endgroup]"], ["04.5", "up to date in 300ms"], ["04.6", "##[group]Run npm test"], ["04.6", "npm test"], ["04.6", "##[endgroup]"], ["05.3", "not ok 1 - adds"], ["05.4", "##[error]Process completed with exit code 1."], ["05.5", "Post job cleanup."]]),
      ),
      // Groups and errors the step's script prints itself.
      logged(
        { startedAt: "2026-11-19T10:00:04Z", completedAt: "2026-11-19T10:00:09Z" },
        stamped("2026-11-19", [["04.1", "##[group]Run ./ci.sh"], ["04.1", "./ci.sh"], ["04.1", "##[endgroup]"], ["05.0", "##[group]Run lint"], ["07.0", "##[error]src/a.ts:1 unused variable"], ["07.1", "##[endgroup]"], ["07.2", "##[group]Run unit tests"], ["09.0", "FAIL test/foo.test.ts"], ["09.1", "AssertionError: expected 1 to be 2"], ["09.2", "##[endgroup]"], ["09.3", "##[error]Process completed with exit code 1."], ["09.5", "Post job cleanup."]]),
      ),
      // The steps of a composite action, between markers, and a step after it.
      logged(
        { startedAt: "2026-11-19T10:00:04Z", completedAt: "2026-11-19T10:00:09Z" },
        stamped("2026-11-19", [["03.9", "before"], ["04.1", "##[group]Run ./action"], ["04.2", "##[start-action display=a;id=1]"], ["04.2", "##[group]Run npm ci"], ["05.0", "##[end-action id=1]"], ["05.1", "##[start-action display=b;id=2]"], ["05.1", "##[group]Run npm test"], ["08.0", "##[error]failed"], ["08.1", "##[end-action id=2]"], ["09.1", "##[group]Run echo after"], ["09.2", "##[error]failed too"], ["10.0", "Post job cleanup."]]),
      ),
      // No error in it; no line in the step's time; only blank ones there.
      logged({ startedAt: "2026-11-19T10:00:04Z", completedAt: "2026-11-19T10:00:05Z" }, stamped("2026-11-19", [["03.0", "early"], ["04.1", "##[group]Run a"], ["05.9", "last"], ["06.0", "late"]])),
      logged({ startedAt: "2026-11-19T10:00:30Z", completedAt: "2026-11-19T10:00:31Z" }, stamped("2026-11-19", [["03.0", "early"], ["06.0", "late"]])),
      logged({ startedAt: "2026-11-19T10:00:04Z", completedAt: "2026-11-19T10:00:05Z" }, stamped("2026-11-19", [["03.0", "early"], ["04.0", "  "], ["05.0", "\u3000"], ["06.0", "late"]])),
      // Markers, colors, control characters, lines without a time, long lines (never cut inside an emoji) and blank ends.
      logged(
        undefined,
        [
          "\ufeff2026-01-01T00:00:00.0000000Z first",
          "2026-01-01T00:00:00Z no fraction",
          "2026-01-01T00:00:00.0000000Z  two spaces",
          "2026-01-01T00:00:00.0000000Zno space",
          "no time\r",
          "2026-01-01T00:00:00.0000000Z \x1b[31mred\x1b[0m \x1b[38;5;196m256\x1b[m \x1b]8;;https://example.com\x1b\\link\x1b]8;;\x07 \x1b(B \x1bM \x1b[?25l\x07bell\ttab\x00\x7f",
          "2026-01-01T00:00:00.0000000Z \x1b[31",
          "2026-01-01T00:00:00.0000000Z \x1b]open and \x1b[1mmore",
          "2026-01-01T00:00:00.0000000Z ##[group]a group",
          "2026-01-01T00:00:00.0000000Z ##[group]##[error]both",
          "2026-01-01T00:00:00.0000000Z ##[endgroup]",
          "2026-01-01T00:00:00.0000000Z ##[endgroup] not alone",
          "2026-01-01T00:00:00.0000000Z ##[start-action display=a;id=1]",
          "2026-01-01T00:00:00.0000000Z ##[end-action id=1]",
          "2026-01-01T00:00:00.0000000Z ##[warning]careful",
          "2026-01-01T00:00:00.0000000Z ##[notice]well",
          "2026-01-01T00:00:00.0000000Z ##[debug]kept",
          "2026-01-01T00:00:00.0000000Z a ##[error]inside",
          `2026-01-01T00:00:00.0000000Z ${"x".repeat(900)}`,
          `2026-01-01T00:00:00.0000000Z ${"x".repeat(499)}👨‍👩‍👧 and more`,
          `2026-01-01T00:00:00.0000000Z ${"x".repeat(498)}👍 and more`,
          `2026-01-01T00:00:00.0000000Z ${"あ".repeat(500)}`,
          `2026-01-01T00:00:00.0000000Z ${"あ".repeat(501)}`,
          "2026-01-01T00:00:00.0000000Z ",
          "  ",
          "",
        ].join("\n"),
      ),
      logged(undefined, Array.from({ length: 100 }, (_, i) => `line ${i}`).join("\n")),
      logged(undefined, "\n \n"),
      logged(undefined, ""),
    ],
  },
  {
    name: "projects",
    about: "The projects linked to the repository and its owner's others (real output): open ones first, the linked not again, more than were read; what is odd in them.",
    session: of("github", "roadmap"),
    calls: [
      { method: "projects", params: {}, run: () => fixture("projects-roadmap.json") },
      // Read by the organization's old login (4rtoflow), as a clone's origin may still say it: the owner is the one now.
      { method: "projects", params: { fresh: true }, session: of("4rtoflow", "Gasho"), run: () => fixture("projects-empty.json") },
      {
        method: "projects",
        params: {},
        run: () =>
          projects({
            open: { totalCount: 0, nodes: [] },
            closed: { totalCount: 1, nodes: [ref(1, true)] },
            owner: { login: "o", open: { totalCount: 53, nodes: Array.from({ length: 50 }, (_, i) => ref(i + 10, false)) }, closed: { totalCount: 2, nodes: [ref(2, true), ref(1, true)] } },
          }),
      },
      {
        method: "projects",
        params: {},
        run: () =>
          projects({
            open: { totalCount: 9, nodes: [ref(3, false, { shortDescription: "d", updatedAt: "2026-11-17T17:40:27Z", items: { totalCount: 648 } }), ref(4, false, { title: "" }), ref(5, false, { url: "https://example.com/" }), ref(0, false), null, ref(6, false, { closed: "true", shortDescription: "", updatedAt: 3, items: null })] },
            closed: null,
            owner: { login: "", open: { nodes: [ref(7, false)] } },
          }),
      },
      { method: "projects", params: {}, run: () => projects(null) },
      { method: "projects", params: {}, run: () => "not json" },
      // Errors that are not of the scopes: what the answer has is shown.
      { method: "projects", params: {}, run: () => text({ data: { repository: { open: { nodes: [ref(1, false)] } } }, errors: [{ message: "Something went wrong" }, {}, null] }) },
    ],
  },
  {
    name: "projects-refused",
    about: "Without read:project, the answer says how to add it, however gh tells it; other failures are failures.",
    session: { cwd: "/w", github: { owner: "o", name: "r" }, repos: [{ path: "local" }] },
    calls: [
      ...places("projects", {}),
      // gh prints GraphQL's errors and exits non-zero.
      { method: "projects", params: {}, run: fails({ stderr: `gh: ${NO_PROJECT_SCOPE}\n` }) },
      { method: "projects", params: {}, run: fails({ stdout: text({ errors: [{ type: "INSUFFICIENT_SCOPES", message: NO_PROJECT_SCOPE }] }), stderr: "gh: failed\n" }) },
      { method: "projects", params: {}, run: () => text({ data: { repository: null }, errors: [{ type: "INSUFFICIENT_SCOPES", message: NO_PROJECT_SCOPE }] }) },
      { method: "projects", params: {}, run: fails({ stderr: "gh: This needs the READ:PROJECT scope\n" }) },
      ...FAILURES.map((o) => ({ method: "projects", params: {}, run: fails(o) })),
    ],
  },
  {
    name: "project",
    about: "A project as a board (real output), page by page up to its limit; seen from another repository.",
    session: of("github", "roadmap"),
    calls: [
      { method: "project", params: { number: 4247 }, run: () => fixture("board-page.json") },
      // Asked by a name GitHub has since changed, the answer names the repository as it is now: its items are its own.
      { method: "project", params: { number: "4247", fresh: true }, session: of("old-owner", "roadmap"), run: ({ args }) => (cursorOf(args) ? "{}" : fixture("board-page.json")) },
      { method: "project", params: { number: 4247 }, session: app, run: ({ args }) => (cursorOf(args) ? "{}" : fixture("board-page.json").replace('"nameWithOwner":"github/roadmap"', '"nameWithOwner":"o/r"')) },
      { method: "project", params: { number: 1 }, session: app, run: ({ args }) => ({ "": page(1, "c1"), c1: page(2, "c2"), c2: page(3, null) })[cursorOf(args) ?? ""] ?? "" },
      { method: "project", params: { number: 1 }, session: app, run: ({ args }) => (cursorOf(args) ? text({ errors: [{ message: NO_PROJECT_SCOPE }] }) : page(1, "c1")) },
      { method: "project", params: { number: 1 }, session: app, run: ({ args }) => (cursorOf(args) ? execError({ stderr: "HTTP 502: Bad Gateway\n" }) : page(1, "c1")) },
      { method: "project", params: { number: 1 }, session: app, run: () => board({ items: { pageInfo: { hasNextPage: true, endCursor: "" }, nodes: [] } }) },
    ],
  },
  {
    name: "project-items",
    about: "Drafts, pull requests' states, archived and unreadable items; single select and iteration fields, and which of them the columns are made of.",
    session: of("O", "R"),
    calls: (() => {
      const iteration = {
        __typename: "ProjectV2IterationField",
        id: "IT",
        name: "Iteration",
        configuration: {
          iterations: [{ id: "i5", title: "Iteration 5", startDate: "2026-11-20" }, { id: "i4", title: "Iteration 4", startDate: "2026-11-06" }, { id: "i6", title: "" }, { id: "", title: "x" }, null],
          // GitHub gives the ended ones newest first.
          completedIterations: [{ id: "i3", title: "Iteration 3", startDate: "2026-10-23" }, { id: "i2", title: "Iteration 2", startDate: "2026-10-09" }],
        },
      };
      const fields = { nodes: [{ __typename: "ProjectV2Field" }, { __typename: "ProjectV2Field", id: "T", name: "Title" }, select("F", "Stage", [{ id: "a", name: "A", color: "RED" }, { id: "b", name: "" }, { id: "", name: "C" }, { id: "d" }, null]), iteration, null, select("", "no id"), select("N", "")] };
      const inRepo = { repository: { nameWithOwner: "o/r" } };
      const nodes = [
        item({ __typename: "DraftIssue", title: "memo", assignees: { nodes: [{ login: "ama" }, { login: "" }, null] } }),
        item({ __typename: "PullRequest", number: 2, title: "pr", url: "https://github.com/o/r/pull/2", state: "OPEN", isDraft: true, ...inRepo }),
        item({ __typename: "PullRequest", number: 3, title: "pr", url: "https://github.com/o/r/pull/3", state: "MERGED", isDraft: true, ...inRepo }),
        item({ __typename: "PullRequest", number: 6, title: "pr", url: "https://github.com/o/r/pull/6", state: "CLOSED", stateReason: "NOT_PLANNED", ...inRepo }),
        item({ __typename: "Issue", number: 4, title: "i", url: "https://github.com/o/r/issues/4", state: "CLOSED", stateReason: "NOT_PLANNED", ...inRepo }),
        item({ __typename: "Issue", number: 5, title: "d", url: "https://github.com/o/r/issues/5", state: "CLOSED", stateReason: "DUPLICATE", ...inRepo }, { fieldValues: { nodes: [{ __typename: "ProjectV2ItemFieldIterationValue", iterationId: "i4", field: { id: "IT" } }, { __typename: "ProjectV2ItemFieldSingleSelectValue", optionId: "b", field: { id: "F" } }, { __typename: "ProjectV2ItemFieldSingleSelectValue", optionId: "a", field: { id: "F" } }, { __typename: "ProjectV2ItemFieldTextValue", text: "x", field: { id: "T" } }, { __typename: "ProjectV2ItemFieldSingleSelectValue", optionId: "a" }, null] } }),
        item({ __typename: "Issue", number: 7, title: "done", state: "CLOSED", stateReason: "COMPLETED", repository: { nameWithOwner: "Other/Repo" } }),
        item({ __typename: "Issue", number: 0, title: "", url: "https://example.com/", state: "open", isDraft: true }),
        item(null),
        item({}),
        item({ __typename: "Issue", title: "old" }, { isArchived: true }),
        { content: { title: "no id" } },
        null,
      ];
      const items = { pageInfo: { hasNextPage: false, endCursor: null }, nodes };
      const read = (over: Record<string, unknown>, repository?: Record<string, unknown>): SceneCall => ({ method: "project", params: { number: 1 }, run: () => board(over, repository) });
      return [
        // Without a board view, "Status", else the first single select field.
        read({ fields, items, shortDescription: "about", closed: true }),
        read({ fields: { nodes: [select("F", "Stage"), select("S", "STATUS")] } }),
        read({ fields: { nodes: [{ ...iteration, name: "Status" }] } }),
        read({ fields: { nodes: [{ ...iteration, name: "Status" }, select("F", "Stage")] } }),
        read({ fields: null, title: "", items: null }),
        // A board view that makes its columns of the iteration field; of a field that is not there; of none.
        read({ fields, views: { nodes: [view("TABLE_LAYOUT", { id: "F" }), view("BOARD_LAYOUT"), view("BOARD_LAYOUT", { id: "IT" }), view("BOARD_LAYOUT", { id: "F" })] } }),
        read({ fields, views: { nodes: [null, view("BOARD_LAYOUT", { id: "gone" }), view("BOARD_LAYOUT", { id: "IT" })] } }),
        read({ fields, views: { nodes: [view("BOARD_LAYOUT", {})] } }),
        // The repository without its name: the one asked for.
        read({ items: { nodes: [item({ __typename: "Issue", title: "own", ...inRepo }), item({ __typename: "Issue", title: "other", repository: { nameWithOwner: "o/s" } })] } }, { nameWithOwner: undefined }),
      ];
    })(),
  },
  {
    name: "project-refused",
    about: "A project that is not there, params that are not right, a scope that is lacking, and failures of gh.",
    session: { cwd: "/w", github: { owner: "o", name: "r" }, repos: [{ path: "local" }] },
    calls: [
      ...places("project", {}),
      ...["x", undefined, null, 0, 1.5, ""].map((number) => refused("project", { number })),
      { method: "project", params: { number: 3 }, run: () => projects({ nameWithOwner: "o/r", owner: { projectV2: null } }) },
      { method: "project", params: { number: 3 }, run: () => board({ url: "https://example.com/" }) },
      { method: "project", params: { number: 3 }, run: () => "not json" },
      { method: "project", params: { number: 3 }, run: fails({ stderr: "gh: Could not resolve to a ProjectV2 with the number 3.\n", stdout: '{"data":{"repository":{"owner":{"projectV2":null}}}}' }) },
      { method: "project", params: { number: 3 }, run: fails({ stderr: `gh: ${NO_PROJECT_SCOPE}\n` }) },
      { method: "project", params: { number: 3 }, run: () => text({ data: { repository: null }, errors: [{ message: NO_PROJECT_SCOPE }] }) },
      ...FAILURES.map((o) => ({ method: "project", params: { number: 3 }, run: fails(o) })),
    ],
  },
  {
    name: "packages",
    about: "The packages of the repository (real output), of an organization, of gh's own login and of another user, the newest published first; after the organization was renamed.",
    session: gasho,
    calls: [
      { method: "packages", params: {}, run: rest((path) => (path.endsWith("/versions?per_page=1") ? (path.includes("/gasho-hub/") ? fixture("versions-npm.json") : undefined) : path.includes("package_type=npm") ? fixture("packages-org-npm.json") : undefined)) },
      ...[["User", "4rna-y", "4RNA-Y"], ["User", "4rna-y", "someone"], ["Organization", "4rna-y", "4rna-y"]].map(([typename, login, viewer]) => ({
        method: "packages",
        params: { fresh: true },
        session: of("4rna-y", "AwakeVerify"),
        run: rest((path) => (path.includes("package_type=container") ? fixture("packages-user-container.json") : path.includes("/container/") ? fixture("versions-container.json") : undefined), ownerAnswer(typename!, login!, `${login}/AwakeVerify`, viewer)),
      })),
      {
        method: "packages",
        params: {},
        session: of("4rtoflow", "Gasho"),
        run: rest((path) => (path.endsWith("/versions?per_page=1") ? (path.includes("/gasho-hub/") ? fixture("versions-npm.json") : undefined) : path.includes("package_type=npm") ? fixture("packages-org-npm.json") : undefined), fixture("owner-renamed.json")),
      },
      // Of another repository: none.
      { method: "packages", params: {}, session: plugins, run: rest((path) => (path.includes("package_type=npm") ? fixture("packages-org-npm.json") : undefined), ownerAnswer("Organization", "4rtofl", "4rtofl/GashoPlugins")) },
    ],
  },
  {
    name: "packages-pages",
    about: "An owner's packages are read page by page until one is not full, 10 at most; the newest version of the first 30 of the repository is read.",
    session: gasho,
    calls: (() => {
      const others = text([pkg("other", "acme/other"), ...Array.from({ length: 99 }, () => ({}))]);
      return [
        { method: "packages", params: {}, run: rest((path) => (!path.includes("package_type=npm") ? undefined : path.endsWith("&page=1") ? others : text([pkg("a", "4rtofl/Gasho"), pkg("b", "4rtofl/gasho")]))) },
        { method: "packages", params: {}, run: rest((path) => (path.includes("package_type=npm") ? others : undefined)) },
        {
          method: "packages",
          params: {},
          run: rest((path) => {
            if (path.endsWith("/versions?per_page=1")) return path.includes("/p-1/") ? execError({ stderr: "gh: Bad Gateway (HTTP 502)\n" }) : text([version(Number(/p-(\d+)/.exec(path)?.[1]), "1.0.0")]);
            return path.includes("package_type=npm") ? text(Array.from({ length: 32 }, (_, i) => pkg(`p-${i}`, "4rtofl/Gasho"))) : undefined;
          }),
        },
      ];
    })(),
  },
  {
    name: "packages-odd",
    about: "What is odd in the packages is left out; names are encoded; kinds that cannot be read are told, and a scope that is lacking.",
    session: gasho,
    calls: [
      {
        method: "packages",
        params: {},
        run: rest((path) => {
          if (path.endsWith("/versions?per_page=1")) return path.includes("%2F") ? text([version(1, "sha256:ab")]) : path.includes("/a/") ? "not json" : text([{ id: 1, name: "1" }]);
          if (path.includes("package_type=npm")) return text([pkg("a", "4RTOFL/GASHO", { version_count: 0, created_at: "", visibility: null }), pkg("b", "4rtofl/Gasho", { version_count: "3" }), pkg("", "4rtofl/Gasho"), pkg("c", "4rtofl/Gasho", { html_url: "https://example.com/" }), pkg("d", "4rtofl/Gasho", { package_type: "other" }), pkg("e", "4rtofl/Gasho", { repository: null }), null]);
          if (path.includes("package_type=container")) return text([pkg("org/app é'(1)!*~", "4rtofl/Gasho", { package_type: "container" })]);
          if (path.includes("package_type=maven")) return execError({ stderr: "gh: Bad Gateway (HTTP 502)\n" });
          if (path.includes("package_type=docker")) return execError({ killed: true });
          return path.includes("package_type=nuget") ? "{}" : undefined;
        }),
      },
      { method: "packages", params: {}, run: rest((path) => (path === "graphql" ? undefined : execError(NO_PACKAGE_SCOPE))) },
      { method: "packages", params: {}, run: rest((path) => (path.includes("package_type=npm") ? text([pkg("a", "4rtofl/Gasho")]) : path.includes("package_type=maven") ? execError(NO_PACKAGE_SCOPE) : path.includes("package_type=nuget") ? execError({ stderr: "HTTP 500\n" }) : undefined)) },
      // The second page cannot be read: nothing of the kind is shown.
      { method: "packages", params: {}, run: rest((path) => (!path.includes("package_type=npm") ? undefined : path.endsWith("&page=1") ? text([pkg("a", "4rtofl/Gasho"), ...Array.from({ length: 99 }, () => ({}))]) : execError({ stderr: "HTTP 500\n" }))) },
    ],
  },
  {
    name: "packages-refused",
    about: "Whose the repository is cannot be read, and what every method refuses.",
    session: { cwd: "/w", github: { owner: "o", name: "r" }, repos: [{ path: "local" }] },
    calls: [
      ...places("packages", {}),
      { method: "packages", params: {}, run: () => "{}" },
      { method: "packages", params: {}, run: () => "not json" },
      { method: "packages", params: {}, run: () => text({ data: { repository: { nameWithOwner: "", owner: { login: "o" } } } }) },
      { method: "packages", params: {}, run: fails(NO_PACKAGE_SCOPE) },
      ...FAILURES.map((o) => ({ method: "packages", params: {}, run: fails(o) })),
    ],
  },
  {
    name: "package",
    about: "One package with its versions (real output), newest first, and how many there are; a package of another repository is not there.",
    session: gasho,
    calls: [
      { method: "package", params: { type: "npm", name: "gasho-hub" }, run: rest((path) => (path === "graphql" ? undefined : path.includes("/versions") ? fixture("versions-npm.json") : hub)) },
      { method: "package", params: { type: "npm", name: "gasho-hub", fresh: true }, session: of("4rtoflow", "Gasho"), run: rest((path) => (path === "graphql" ? undefined : path.includes("/versions") ? fixture("versions-npm.json") : hub), fixture("owner-renamed.json")) },
      { method: "package", params: { type: "npm", name: "gasho-hub" }, session: plugins, run: rest((path) => (path === "graphql" ? undefined : path.includes("/versions") ? fixture("versions-npm.json") : hub), ownerAnswer("Organization", "4rtofl", "4rtofl/GashoPlugins")) },
      ...["versions-container.json", "versions-container-signed.json"].map((versions) => ({
        method: "package",
        params: { type: "container", name: "cosign/cosign" },
        session: of("sigstore", "cosign"),
        run: rest((path) => (path === "graphql" ? undefined : path.includes("/versions") ? fixture(versions) : text(pkg("cosign/cosign", "sigstore/cosign", { package_type: "container", html_url: "https://github.com/orgs/sigstore/packages/container/package/cosign%2Fcosign" }))), ownerAnswer("Organization", "sigstore", "sigstore/cosign")),
      })),
      { method: "package", params: { type: "npm", name: "@o/x.y_z" }, session: of("me", "r"), run: rest((path) => (path === "graphql" ? undefined : path.includes("/versions") ? "[]" : text(pkg("x", "me/r"))), ownerAnswer("User", "me", "me/r", "ME")) },
      ...(
        [
          ["[]"],
          [text([version(999, "0.0.1")])],
          [execError({ stderr: "gh: Bad Gateway (HTTP 502)\n" })],
          ["not json"],
          [text([version(999, "0.0.1")]), 5_000],
          [text([]), 27_000],
          ["[]", 27_001],
        ] as [SceneAnswer, number?][]
      ).map(([after, tookMs]) => ({
        method: "package",
        params: { type: "npm", name: "gasho-hub" },
        run: rest((path) => {
          if (path === "graphql") return undefined;
          if (path.endsWith("/versions?per_page=1&page=101")) return after;
          return path.includes("/versions") ? { stdout: text(Array.from({ length: 100 }, (_, i) => ({ id: i + 1, name: `1.0.${i}` }))), tookMs } : hub;
        }),
      })),
    ],
  },
  {
    name: "package-install",
    about: "The command that installs the newest version, by the type of the package; what is odd in the versions is left out.",
    calls: [
      installs("npm", "sdk", [version(1, "1.9.0")]),
      installs("npm", "sdk", []),
      installs("container", "Awaver-Backend", [tagged(1, "sha256:ab", ["v1", "latest"])]),
      installs("container", "app", [tagged(3, "sha256:cd", []), tagged(2, "sha256:ab", ["v2", "v1"])]),
      installs("container", "app", [tagged(3, "sha256:cd", [`sha256-${"0a".repeat(32)}`, `sha256-${"0a".repeat(32)}.sig`]), tagged(2, "sha256:ab", [])]),
      installs("container", "app", [tagged(3, "sha256:cd", [`sha256-${"0a".repeat(32)}.a.b`])]),
      installs("container", "app", [tagged(3, "sha256:cd", [`sha256-${"0A".repeat(32)}`])]),
      installs("container", "app", [version(1, "sha256:ef")]),
      installs("container", "app", [version(1, "other")]),
      installs("container", "app", []),
      installs("rubygems", "gem", [version(1, "1.0")]),
      installs("rubygems", "gem", []),
      installs("nuget", "Pkg", [version(1, "1.0")]),
      installs("nuget", "Pkg", []),
      installs("docker", "img", [version(1, "1.0")]),
      installs("docker", "img", []),
      installs("maven", "com.example.app", [version(1, "1.0")]),
      installs("npm", "sdk", [version(1, "old"), version(2, "new", { html_url: "https://example.com/" }), { id: 3, name: "no time" }, { id: 4, name: "none", created_at: "" }, version(0, "zero"), version(5, ""), null, tagged(6, "tags", ["", 3, "t"]), tagged(7, "no list", null), version(8, "no container", { metadata: { container: [] } }), version(9, "same time a", { created_at: "2026-10-01T00:00:00Z" }), version(10, "same time b", { created_at: "2026-10-01T00:00:00Z" })]),
    ],
  },
  {
    name: "package-refused",
    about: "A package that is not there, params that are not right, a scope that is lacking, and failures of gh.",
    session: { cwd: "/w", github: { owner: "o", name: "r" }, repos: [{ path: "local" }] },
    calls: [
      ...places("package", {}),
      ...["other", undefined, null, "NPM", 3].map((type) => refused("package", { type, name: "a" })),
      ...["-x", "../x", "a b", "", 3, "a?b", undefined, "/a", "x".repeat(201), "a..b", "é"].map((name) => refused("package", { type: "npm", name })),
      { method: "package", params: { type: "npm", name: "x".repeat(200) }, run: () => ownerAnswer("Organization", "o", "o/r") },
      { method: "package", params: { type: "npm", name: "a" }, run: rest(() => undefined, ownerAnswer("Organization", "o", "o/r")) },
      { method: "package", params: { type: "npm", name: "a" }, run: () => "{}" },
      ...[
        { stderr: "gh: Package not found. (HTTP 404)\n", stdout: '{"message":"Package not found."}' },
        { stderr: "gh: Not Found (HTTP 404)\n", stdout: '{"message":"Not Found"}' },
        NO_PACKAGE_SCOPE,
        { stderr: "HTTP 502: Bad Gateway\n" },
      ].flatMap((o) => [
        { method: "package", params: { type: "npm", name: "a" }, run: rest((path) => (path === "graphql" ? undefined : execError(o)), ownerAnswer("Organization", "o", "o/r")) },
        { method: "package", params: { type: "npm", name: "a" }, run: rest((path) => (path.includes("/versions") ? execError(o) : undefined), ownerAnswer("Organization", "o", "o/r")) },
      ]),
      { method: "package", params: { type: "npm", name: "a" }, run: fails(NO_PACKAGE_SCOPE) },
      ...FAILURES.map((o) => ({ method: "package", params: { type: "npm", name: "a" }, run: fails(o) })),
    ],
  },
] satisfies Scene[];
