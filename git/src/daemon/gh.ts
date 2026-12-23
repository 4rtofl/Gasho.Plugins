// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Open issues and pull requests of a GitHub repository, read with the GitHub CLI (`gh`) of the working server (moved
// here from gasho-daemon's github.ts). It uses the login of whoever runs gasho-daemon, so Gasho never handles a GitHub
// token itself. gasho-daemon runs gh for the plugins (ctx.github.read, plugin API 1.3), and answers a read from what gh
// said for the same arguments recently: the home screen's tile and the panels of every browser share one gh.
import type { DaemonContext } from "@gasho/plugin-sdk/daemon";
import type {
  GitHubCheck,
  GitHubComment,
  GitHubFile,
  GitHubItem,
  GitHubItemDetail,
  GitHubList,
  GitHubListKind,
  GitHubRepo,
  GitHubReview,
} from "../types.ts";

type Gh = Pick<DaemonContext, "github">;

/** Items sent per list. */
export const GITHUB_LIST_LIMIT = 50;
const ISSUE_FIELDS = "number,title,url,author,createdAt,updatedAt,labels";
const PULL_FIELDS = `${ISSUE_FIELDS},isDraft,headRefName,baseRefName,reviewDecision`;
const REVIEW: Record<string, GitHubItem["review"]> = {
  APPROVED: "approved",
  CHANGES_REQUESTED: "changes_requested",
  REVIEW_REQUIRED: "review_required",
};

interface GhItem {
  number?: unknown;
  title?: unknown;
  url?: unknown;
  author?: { login?: unknown } | null;
  createdAt?: unknown;
  updatedAt?: unknown;
  labels?: ({ name?: unknown; color?: unknown } | null)[] | null;
  isDraft?: unknown;
  headRefName?: unknown;
  baseRefName?: unknown;
  reviewDecision?: unknown;
}

/** The items of `gh issue list` / `gh pr list --json …` output; anything malformed is left out. */
export function parseGhItems(json: string, kind: GitHubListKind): GitHubItem[] {
  const data = JSON.parse(json) as unknown;
  if (!Array.isArray(data)) return [];
  const items: GitHubItem[] = [];
  for (const raw of data as (GhItem | null)[]) {
    if (typeof raw?.number !== "number" || typeof raw.title !== "string" || typeof raw.url !== "string") continue;
    // Shown as links in browsers: only pages on github.com.
    if (!raw.url.startsWith("https://github.com/")) continue;
    const labels = (raw.labels ?? []).flatMap((l) =>
      typeof l?.name === "string" ? [{ name: l.name, ...(typeof l.color === "string" && /^[0-9a-f]{6}$/i.test(l.color) ? { color: l.color } : {}) }] : [],
    );
    const item: GitHubItem = {
      number: raw.number,
      title: raw.title,
      url: raw.url,
      ...(typeof raw.author?.login === "string" ? { author: raw.author.login } : {}),
      createdAt: typeof raw.createdAt === "string" ? raw.createdAt : "",
      updatedAt: typeof raw.updatedAt === "string" ? raw.updatedAt : "",
      labels,
    };
    if (kind === "pulls") {
      if (raw.isDraft === true) item.draft = true;
      if (typeof raw.headRefName === "string") item.head = raw.headRefName;
      if (typeof raw.baseRefName === "string") item.base = raw.baseRefName;
      const review = typeof raw.reviewDecision === "string" ? REVIEW[raw.reviewDecision] : undefined;
      if (review) item.review = review;
    }
    items.push(item);
  }
  return items;
}

const graphemes = new Intl.Segmenter(undefined, { granularity: "grapheme" });

/** `text`, or when longer than `max` UTF-16 units, its start up to there between characters as shown (an emoji is never cut in two) and `more`. */
export function cut(text: string, max: number, more: string): string {
  if (text.length <= max) return text;
  let end = 0;
  for (const { index, segment } of graphemes.segment(text)) {
    if (index + segment.length > max) break;
    end = index + segment.length;
  }
  return `${text.slice(0, end)}${more}`;
}

/** Whether gh was stopped for its output (maxBuffer): `killed` is true then as when it took too long, and only the message tells. */
const tooLarge = (e: unknown): boolean => /\(output too large\)$/m.test(String((e as { message?: unknown } | null | undefined)?.message ?? ""));

/** Why a `gh` call failed, for the person looking at the list. */
export function ghError(e: unknown): string {
  const err = (e ?? {}) as { code?: unknown; stderr?: unknown; message?: unknown; killed?: unknown };
  if (err.code === "ENOENT") {
    return "この working server に GitHub CLI（gh）がありません。gh を入れて、gh auth login でログインしてください。";
  }
  if (tooLarge(e)) return "GitHub からの答えが大きすぎて、読み込めませんでした。GitHub で開いてください。";
  if (err.killed === true) return "GitHub からの応答が遅く、読み込めませんでした。";
  const text = [err.stderr, err.message].filter((t): t is string => typeof t === "string").join("\n");
  // Not "authentication" alone: the message has the command, and so the repository's name.
  if (/gh auth login|not logged in|authentication required/i.test(text)) {
    return "この working server の GitHub CLI（gh）がログインしていません。working server で gh auth login を実行してください。";
  }
  if (/Could not resolve to an? (issue|pull ?request)/i.test(text)) return "この番号の Issue や Pull request は見つかりません。";
  if (/Could not resolve to a Repository|HTTP 404|not found/i.test(text)) {
    return "GitHub でこのリポジトリを読めませんでした。gh でログインしているアカウントに権限がないか、リポジトリがありません。";
  }
  const first = text
    .split("\n")
    .map((l) => l.trim())
    .find((l) => l && !l.startsWith("Command failed"));
  return `GitHub から読み込めませんでした：${cut(first ?? "原因が分かりません", 200, "")}`;
}

/** The open issues or pull requests of `repo`, newest first, from what gh said up to `maxAgeSeconds` ago. */
export async function listGitHub(ctx: Gh, repo: GitHubRepo, kind: GitHubListKind, maxAgeSeconds: number): Promise<GitHubList> {
  let stdout: string;
  try {
    ({ stdout } = await ctx.github.read(
      [
        kind === "issues" ? "issue" : "pr",
        "list",
        "--repo",
        `${repo.owner}/${repo.name}`,
        "--state",
        "open",
        "--limit",
        String(GITHUB_LIST_LIMIT + 1),
        "--json",
        kind === "issues" ? ISSUE_FIELDS : PULL_FIELDS,
      ],
      { maxAgeSeconds, timeoutMs: 20_000, maxBuffer: 8 * 1024 * 1024 },
    ));
  } catch (e) {
    // gh: "the 'owner/name' repository has disabled issues"
    if (kind === "issues" && /repository has disabled issues/i.test(String((e as { stderr?: unknown } | null)?.stderr ?? ""))) {
      return { repo, kind, items: [], truncated: false, disabled: true };
    }
    throw e;
  }
  const items = parseGhItems(stdout, kind);
  return { repo, kind, items: items.slice(0, GITHUB_LIST_LIMIT), truncated: items.length > GITHUB_LIST_LIMIT };
}

// ---- one issue or pull request ----

const ISSUE_DETAIL_FIELDS = "number,title,url,state,stateReason,author,createdAt,updatedAt,closedAt,labels,assignees,body,comments";
/** Whether gh knows the field `stateReason` of `gh issue view --json`; false once it said it does not. */
let ghKnowsStateReason = true;
const PULL_DETAIL_FIELDS =
  "number,title,url,state,author,createdAt,updatedAt,closedAt,mergedAt,labels,assignees,body,comments,reviews,isDraft," +
  "headRefName,baseRefName,reviewDecision,additions,deletions,changedFiles,files,commits,statusCheckRollup";
/** Text sent per body or comment, comments per item, and files per pull request. */
const TEXT_MAX = 60_000;
/** The commits `gh pr view --json commits` gives at most; a pull request of more is counted with the REST API. */
export const COMMITS_LISTED = 100;
/** What reading one item may take in all, within the item read's 25 seconds (gasho-plugin.json). */
const ITEM_MS = 23_000;
const COMMENTS_MAX = 200;
const FILES_MAX = 300;

const str = (v: unknown): string | undefined => (typeof v === "string" ? v : undefined);
const num = (v: unknown): number | undefined => (typeof v === "number" && Number.isFinite(v) ? v : undefined);
const login = (v: unknown): string | undefined => str((v as { login?: unknown } | null | undefined)?.login);
/** Links shown in browsers: https only. */
const httpsUrl = (v: unknown): string | undefined => {
  const s = str(v);
  return s?.startsWith("https://") ? s : undefined;
};
const clip = (s: string): string => cut(s, TEXT_MAX, "\n\n…（長いので、ここから先は GitHub で読んでください）");

const REVIEW_STATE: Record<string, NonNullable<GitHubReview["state"]>> = {
  APPROVED: "approved",
  CHANGES_REQUESTED: "changes_requested",
  COMMENTED: "commented",
  DISMISSED: "dismissed",
  PENDING: "pending",
};

/** A check run's or commit status's result, in a few words. */
export function checkState(c: { status?: unknown; conclusion?: unknown; state?: unknown }): GitHubCheck["state"] {
  const state = str(c.state)?.toUpperCase();
  if (state) {
    if (state === "SUCCESS") return "success";
    if (state === "FAILURE" || state === "ERROR") return "failure";
    return "pending";
  }
  if (str(c.status)?.toUpperCase() !== "COMPLETED") return "pending";
  switch (str(c.conclusion)?.toUpperCase()) {
    case "SUCCESS":
      return "success";
    case "SKIPPED":
      return "skipped";
    case "CANCELLED":
      return "cancelled";
    case "NEUTRAL":
    case "STALE":
      return "neutral";
    default:
      return "failure";
  }
}

/**
 * The last run of each check of a statusCheckRollup, in the order given, as `gh pr checks` counts them: GitHub gives the
 * runs before it too, such as one cancelled and run again. gh does not say here which event a run is of.
 */
function lastRuns(rollup: unknown[]): Record<string, unknown>[] {
  const runs = rollup.map((raw) => {
    const c = (raw ?? {}) as Record<string, unknown>;
    const at = Date.parse(str(c.startedAt) ?? "");
    // Without a time (gh gives "0001-01-01T00:00:00Z"), it has not started yet: it is the last, unless it has ended.
    return { c, key: JSON.stringify([c.name, c.context, c.workflowName]), at: at > 0 ? at : str(c.status)?.toUpperCase() === "COMPLETED" ? 0 : Infinity };
  });
  const last = new Map<string, number>();
  for (const { key, at } of runs) last.set(key, Math.max(last.get(key) ?? 0, at));
  return runs.flatMap(({ c, key, at }) => (at === last.get(key) ? [c] : []));
}

/** `gh issue view` / `gh pr view --json …` output as an item; undefined when it is not one. */
export function parseGhItemDetail(json: string, kind: GitHubListKind): GitHubItemDetail | undefined {
  const raw = JSON.parse(json) as Record<string, unknown> | null;
  const base = parseGhItems(JSON.stringify([raw]), kind)[0];
  if (!raw || !base) return undefined;
  const state = str(raw.state)?.toUpperCase();
  const reason = str(raw.stateReason)?.toUpperCase();
  const comments = (Array.isArray(raw.comments) ? raw.comments : []).flatMap((c): GitHubComment[] => {
    const createdAt = str(c?.createdAt);
    if (!createdAt) return [];
    const minimized = c?.isMinimized === true;
    return [
      {
        ...(login(c?.author) ? { author: login(c?.author) } : {}),
        createdAt,
        body: minimized ? "" : clip(str(c?.body) ?? ""),
        ...(httpsUrl(c?.url) ? { url: httpsUrl(c?.url) } : {}),
        ...(minimized ? { minimized: true } : {}),
      },
    ];
  });
  const item: GitHubItemDetail = {
    ...base,
    kind,
    state: state === "MERGED" ? "merged" : state === "CLOSED" ? "closed" : "open",
    ...(state === "CLOSED" && reason === "NOT_PLANNED" ? { stateReason: "not_planned" as const } : {}),
    ...(state === "CLOSED" && reason === "COMPLETED" ? { stateReason: "completed" as const } : {}),
    ...(str(raw.closedAt) ? { closedAt: str(raw.closedAt) } : {}),
    ...(str(raw.mergedAt) ? { mergedAt: str(raw.mergedAt) } : {}),
    assignees: (Array.isArray(raw.assignees) ? raw.assignees : []).flatMap((a) => (login(a) ? [login(a) as string] : [])),
    body: clip(str(raw.body) ?? ""),
    comments: comments.slice(-COMMENTS_MAX),
    ...(comments.length > COMMENTS_MAX ? { commentsLeftOut: comments.length - COMMENTS_MAX } : {}),
  };
  if (kind !== "pulls") return item;
  // Reviews that only hold comments on lines of the code have no text of their own; those are left out.
  item.reviews = (Array.isArray(raw.reviews) ? raw.reviews : []).flatMap((r): GitHubReview[] => {
    const submittedAt = str(r?.submittedAt);
    const state = REVIEW_STATE[str(r?.state)?.toUpperCase() ?? ""];
    const body = str(r?.body) ?? "";
    if (!submittedAt || !state || (state === "commented" && !body.trim())) return [];
    return [{ ...(login(r?.author) ? { author: login(r?.author) } : {}), submittedAt, state, body: clip(body) }];
  });
  const files = (Array.isArray(raw.files) ? raw.files : []).flatMap((f): GitHubFile[] =>
    str(f?.path) ? [{ path: str(f.path) as string, additions: num(f.additions) ?? 0, deletions: num(f.deletions) ?? 0 }] : [],
  );
  item.files = files.slice(0, FILES_MAX);
  for (const key of ["additions", "deletions", "changedFiles"] as const) {
    const n = num(raw[key]);
    if (n !== undefined) item[key] = n;
  }
  if (Array.isArray(raw.commits)) item.commits = raw.commits.length;
  item.checks = lastRuns(Array.isArray(raw.statusCheckRollup) ? raw.statusCheckRollup : []).flatMap((c): GitHubCheck[] => {
    const name = str(c.name) ?? str(c.context);
    if (!name) return [];
    const workflow = str(c.workflowName);
    const url = httpsUrl(c.detailsUrl) ?? httpsUrl(c.targetUrl);
    return [{ name: workflow && workflow !== name ? `${workflow} / ${name}` : name, state: checkState(c), ...(url ? { url } : {}) }];
  });
  return item;
}

/**
 * One issue or pull request of `repo` with its text, comments and (pull requests) reviews, changes and checks, from
 * what gh said up to `maxAgeSeconds` ago.
 */
export async function viewGitHub(ctx: Gh, repo: GitHubRepo, kind: GitHubListKind, number: number, maxAgeSeconds: number): Promise<GitHubItemDetail> {
  const began = Date.now();
  const view = () =>
    ctx.github.read(
      [
        kind === "issues" ? "issue" : "pr",
        "view",
        String(number),
        "--repo",
        `${repo.owner}/${repo.name}`,
        "--json",
        kind === "pulls" ? PULL_DETAIL_FIELDS : ghKnowsStateReason ? ISSUE_DETAIL_FIELDS : ISSUE_DETAIL_FIELDS.replace(",stateReason", ""),
      ],
      { maxAgeSeconds, timeoutMs: 20_000, maxBuffer: 32 * 1024 * 1024 },
    );
  let stdout: string;
  try {
    ({ stdout } = await view());
  } catch (e) {
    if (kind === "pulls" || !ghKnowsStateReason || !/Unknown JSON field: "stateReason"/.test(String((e as { stderr?: unknown } | null)?.stderr ?? ""))) throw e;
    // Older gh (Debian 13's 2.46) does not know the field: issues are then shown without why they were closed.
    ghKnowsStateReason = false;
    ({ stdout } = await view());
  }
  const item = parseGhItemDetail(stdout, kind);
  if (!item) throw new Error(`gh returned no ${kind === "issues" ? "issue" : "pull request"} #${number}`);
  const left = ITEM_MS - (Date.now() - began);
  if ((item.commits ?? 0) >= COMMITS_LISTED && left >= 1_000) {
    try {
      const pull = await ctx.github.read(["api", `repos/${repo.owner}/${repo.name}/pulls/${number}`], { maxAgeSeconds, timeoutMs: left });
      const commits = num((JSON.parse(pull.stdout) as { commits?: unknown } | null)?.commits);
      if (commits !== undefined) item.commits = commits;
    } catch {
      // The count is all it adds: the pull request is shown with the commits gh listed.
    }
  }
  return item;
}
