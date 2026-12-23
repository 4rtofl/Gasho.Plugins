// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the operations of github-implement share about gh: the checks of what comes from the browser, the one query
// that reads a worktree's issues and pull requests, the read of one of them that the parts of detail/ add fields to,
// and the message for a failure. gasho-daemon runs gh for every plugin (ctx.github), with the login of whoever runs it,
// and answers a read from what it kept when the same arguments were read recently. Everything here only builds
// arguments and reads output, so that it can be tested without gh.
import { PluginError } from "@gasho/plugin-sdk/daemon";
import { CUT_NOTE } from "../edit-was.ts";
import type { CloseReason, GitHubItemDetail, GitHubKind, ItemSummary, WorktreeItems } from "../types.ts";
import { WRITE_UNKNOWN } from "../unknown.ts";

// ---- what comes from the browser ----

export const objArg = (params: unknown): Record<string, unknown> => (typeof params === "object" && params !== null ? (params as Record<string, unknown>) : {});

/** owner/name of a GitHub repository; never something gh would take as a flag. */
export function repoArg(v: unknown): string {
  if (typeof v !== "string" || !/^[A-Za-z0-9_.-]{1,100}\/[A-Za-z0-9_.-]{1,100}$/.test(v) || v.startsWith("-")) {
    throw new PluginError("リポジトリの指定が正しくありません。");
  }
  return v;
}

export function numberArg(v: unknown): number {
  const n = typeof v === "string" ? Number(v) : v;
  if (typeof n !== "number" || !Number.isInteger(n) || n < 1 || n > 1e9) throw new PluginError("番号が正しくありません。");
  return n;
}

export function kindArg(v: unknown): GitHubKind {
  if (v !== "issues" && v !== "pulls") throw new PluginError("Issue か Pull request かの指定が正しくありません。");
  return v;
}

/** A branch name as git allows it (roughly), or undefined for none. */
export function branchArg(v: unknown): string | undefined {
  if (v === undefined || v === null || v === "") return undefined;
  if (typeof v !== "string" || v.length > 250 || v.startsWith("-") || /[\s~^:?*[\\\0]|\.\.|@\{/.test(v)) {
    throw new PluginError("ブランチの指定が正しくありません。");
  }
  return v;
}

/** The worktree's top folder: used only as the key of what is kept for it, never as a path to read. */
export function worktreeArg(v: unknown): string {
  if (typeof v !== "string" || !v.startsWith("/") || v.length > 1000) throw new PluginError("worktree の指定が正しくありません。");
  return v;
}

/** Text for a title, a body or a comment. */
export function textArg(v: unknown, what: string, max: number): string {
  if (typeof v !== "string") throw new PluginError(`${what}が正しくありません。`);
  if (v.length > max) throw new PluginError(`${what}が長すぎます（${max.toLocaleString()} 文字まで）。`);
  return v;
}

/** GitHub logins (or @me, gh's name for its own login). Those of Enterprise Managed Users have an underscore (mona-cat_octo). */
export function loginsArg(v: unknown): string[] {
  if (v === undefined) return [];
  if (!Array.isArray(v) || v.length > 20 || !v.every((l) => typeof l === "string" && (l === "@me" || /^[A-Za-z0-9][A-Za-z0-9_-]{0,38}$/.test(l)))) {
    throw new PluginError("担当者の指定が正しくありません。");
  }
  return v as string[];
}

export function labelsArg(v: unknown): string[] {
  if (v === undefined) return [];
  if (!Array.isArray(v) || v.length > 50 || !v.every((l) => typeof l === "string" && l.trim() !== "" && l.length <= 100 && !/[\n\r,]/.test(l))) {
    throw new PluginError("ラベルの指定が正しくありません。");
  }
  return v as string[];
}

// ---- reading gh's output ----

export const str = (v: unknown): string | undefined => (typeof v === "string" ? v : undefined);
export const num = (v: unknown): number | undefined => (typeof v === "number" && Number.isFinite(v) ? v : undefined);
export const login = (v: unknown): string | undefined => str((v as { login?: unknown } | null | undefined)?.login);
/** Links shown in browsers: https only. */
export const httpsUrl = (v: unknown): string | undefined => {
  const s = str(v);
  return s?.startsWith("https://") ? s : undefined;
};
/** A label's color as GitHub gives it (6 hex digits), or undefined. */
export const labelColor = (v: unknown): string | undefined => {
  const s = str(v);
  return s && /^[0-9a-f]{6}$/i.test(s) ? s : undefined;
};

const graphemes = new Intl.Segmenter(undefined, { granularity: "grapheme" });

/** `text`, or when longer than `max` UTF-16 units, its start up to there between characters as shown (an emoji is never cut in two) and `more`. */
export function cut(text: string, max: number, more = ""): string {
  if (text.length <= max) return text;
  let end = 0;
  for (const { index, segment } of graphemes.segment(text)) {
    if (index + segment.length > max) break;
    end = index + segment.length;
  }
  return `${text.slice(0, end)}${more}`;
}

/** Text sent per comment or review. A body is never cut: the edit box starts from it, and saving a cut one would overwrite the rest on GitHub. */
const TEXT_MAX = 60_000;
export const clip = (s: string): string => cut(s, TEXT_MAX, CUT_NOTE);

/** An issue's stateReason as GitHub gives it (COMPLETED, NOT_PLANNED, DUPLICATE); undefined for any other (REOPENED, none). */
export function closeReason(v: unknown): CloseReason | undefined {
  const r = str(v)?.toUpperCase();
  return r === "COMPLETED" ? "completed" : r === "NOT_PLANNED" ? "not_planned" : r === "DUPLICATE" ? "duplicate" : undefined;
}

/** gh's command for an issue or a pull request. */
export const cmd = (kind: GitHubKind): "issue" | "pr" => (kind === "issues" ? "issue" : "pr");

// ---- a worktree's issues and pull requests: one GraphQL query (1 point of the hourly 5000) ----

/**
 * What tells that an item changed since it was read (itemVersions). GitHub moves updatedAt for a comment, a review, a
 * push, a label, …, but not when a check ends or the base branch moves on, which change an open pull request's screen.
 * The query still costs 1 point with them.
 */
const PULL_VERSION =
  "updatedAt headRefOid baseRefOid mergeable commits(last: 1) { nodes { commit { statusCheckRollup { contexts(first: 0) { checkRunCountsByState { state count } statusContextCountsByState { state count } } } } } }";
const ITEM = `__typename ... on Issue { number title state stateReason url updatedAt } ... on PullRequest { number title state isDraft url ${PULL_VERSION} }`;
const PULL = `__typename number title state isDraft url ${PULL_VERSION} isCrossRepository`;

/**
 * The gh arguments that read a worktree's issues and pull requests at once: the pull requests whose head has the name
 * `branch` (forks' too: parseItems leaves them out) and the number the branch is named after. The number goes into the
 * query itself (alias n<number>), which only ever holds digits.
 */
export function itemsQueryArgs(repo: string, branch: string | undefined, named: number | undefined): string[] {
  const [owner, name] = repo.split("/") as [string, string];
  const fields = named === undefined ? [] : [`n${named}: issueOrPullRequest(number: ${named}) { ${ITEM} }`];
  if (branch) fields.unshift(`pulls: pullRequests(headRefName: $branch, first: 10, orderBy: {field: CREATED_AT, direction: DESC}) { nodes { ${PULL} } }`);
  // A query needs a field: __typename when there is nothing else to read.
  const query = `query($owner: String!, $name: String!${branch ? ", $branch: String!" : ""}) { repository(owner: $owner, name: $name) { ${fields.join(" ") || "__typename"} } }`;
  return ["api", "graphql", "-f", `query=${query}`, "-f", `owner=${owner}`, "-f", `name=${name}`, ...(branch ? ["-f", `branch=${branch}`] : [])];
}

export function summary(raw: unknown): ItemSummary | undefined {
  const r = (raw ?? {}) as Record<string, unknown>;
  const number = num(r.number);
  const title = str(r.title);
  const url = str(r.url);
  // Shown as links in browsers: only pages on github.com.
  if (number === undefined || title === undefined || !url?.startsWith("https://github.com/")) return undefined;
  const kind: GitHubKind = r.__typename === "PullRequest" ? "pulls" : "issues";
  const state = str(r.state)?.toUpperCase();
  const reason = kind === "issues" && state === "CLOSED" ? closeReason(r.stateReason) : undefined;
  return {
    kind,
    number,
    title,
    state: state === "MERGED" ? "merged" : state === "CLOSED" ? "closed" : "open",
    ...(kind === "pulls" && r.isDraft === true ? { draft: true } : {}),
    ...(reason ? { stateReason: reason } : {}),
    url,
  };
}

/**
 * Whether a pull request whose head has the worktree's branch name is the worktree's: never one from a fork, whose
 * branch only has the same name, and a merged one only while `head` (the worktree's HEAD, when it could be read) is its
 * head commit. One merged before from a branch of the same name has another head, even when that head is in the
 * worktree's history (merged with a merge commit into the branch the worktree was made from).
 */
function isOwnPull(raw: unknown, head: string | undefined): boolean {
  const r = (raw ?? {}) as Record<string, unknown>;
  if (r.isCrossRepository === true) return false;
  return str(r.state)?.toUpperCase() !== "MERGED" || (head !== undefined && str(r.headRefOid)?.toLowerCase() === head.toLowerCase());
}

/**
 * The output of itemsQueryArgs as a worktree's items. `named` is the number that was asked for, `head` the worktree's
 * HEAD commit (none when it could not be read: then no merged pull request is the worktree's).
 */
export function parseItems(json: string, named: number | undefined, at: number, head?: string): WorktreeItems {
  const data = (JSON.parse(json) as { data?: { repository?: Record<string, unknown> | null } }).data?.repository ?? {};
  const pullNodes = ((data.pulls as { nodes?: unknown[] } | undefined)?.nodes ?? []) as unknown[];
  const pulls = pullNodes.flatMap((n) => (isOwnPull(n, head) ? (summary(n) ?? []) : []));
  const namedItem = named === undefined ? undefined : summary(data[`n${named}`]);
  return { ...(namedItem ? { named: namedItem } : {}), pulls, at };
}

/** The version of each item in the output of itemsQueryArgs, by number: it changes when what the item's screen reads does. */
export function itemVersions(json: string): Map<number, string> {
  const data = (JSON.parse(json) as { data?: { repository?: Record<string, unknown> | null } }).data?.repository ?? {};
  const pulls = ((data.pulls as { nodes?: unknown[] } | undefined)?.nodes ?? []) as unknown[];
  const asked = Object.entries(data).flatMap(([key, v]) => (/^n\d+$/.test(key) ? [v] : []));
  const versions = new Map<number, string>();
  for (const raw of [...pulls, ...asked]) {
    const r = (raw ?? {}) as Record<string, unknown>;
    const number = num(r.number);
    const updatedAt = str(r.updatedAt);
    if (number === undefined || !updatedAt) continue;
    // A closed or merged pull request's base and checks moving on do not change it.
    const open = r.__typename === "PullRequest" && str(r.state)?.toUpperCase() === "OPEN";
    versions.set(number, open ? JSON.stringify([updatedAt, r.headRefOid, r.baseRefOid, r.mergeable, r.commits]) : updatedAt);
  }
  return versions;
}

// ---- one issue or pull request: `gh issue view` / `gh pr view --json …` ----

/**
 * A part of the read of one issue or pull request: a file in detail/. It asks gh for more fields and puts what they
 * hold into the item; the fields it adds to GitHubItemDetail are declared there too (declare module "../../types.ts").
 */
export interface DetailPart {
  /** The fields of `--json` it reads, per kind; a part without fields for a kind does not run for it. */
  fields: Partial<Record<GitHubKind, string[]>>;
  read(raw: Record<string, unknown>, item: GitHubItemDetail): void;
}

const CORE_FIELDS: Record<GitHubKind, string[]> = {
  issues: ["number", "title", "url", "state", "stateReason", "author", "createdAt", "updatedAt", "closedAt", "labels", "assignees", "body"],
  pulls: ["number", "title", "url", "state", "author", "createdAt", "updatedAt", "closedAt", "mergedAt", "labels", "assignees", "body", "isDraft", "headRefName", "baseRefName", "reviewDecision", "additions", "deletions", "changedFiles"],
};

/** `unknown` leaves out the fields that an older gh (Debian 13's 2.46) said it does not know: see droppable. */
export function detailArgs(repo: string, kind: GitHubKind, number: number, parts: DetailPart[], unknown: ReadonlySet<string> = new Set()): string[] {
  const fields = new Set([...CORE_FIELDS[kind], ...parts.flatMap((p) => p.fields[kind] ?? [])].filter((f) => !unknown.has(f)));
  return [cmd(kind), "view", String(number), "--repo", repo, "--json", [...fields].join(",")];
}

/**
 * Whether an item can be shown without a field that gh does not know: the fields of the parts of detail/ and why an
 * issue was closed, which only leave out what they show. The others are what the screen is made of.
 */
export const droppable = (kind: GitHubKind, field: string, parts: DetailPart[]): boolean =>
  field === "stateReason" || (!CORE_FIELDS[kind].includes(field) && parts.some((p) => p.fields[kind]?.includes(field)));

const REVIEW: Record<string, GitHubItemDetail["review"]> = {
  APPROVED: "approved",
  CHANGES_REQUESTED: "changes_requested",
  REVIEW_REQUIRED: "review_required",
};

/** The output of detailArgs as an item; undefined when it is not one. */
export function parseDetail(json: string, kind: GitHubKind, parts: DetailPart[]): GitHubItemDetail | undefined {
  const raw = JSON.parse(json) as Record<string, unknown> | null;
  const number = num(raw?.number);
  const title = str(raw?.title);
  const url = str(raw?.url);
  if (!raw || number === undefined || title === undefined || !url?.startsWith("https://github.com/")) return undefined;
  const state = str(raw.state)?.toUpperCase();
  const reason = state === "CLOSED" ? closeReason(raw.stateReason) : undefined;
  const labels = (Array.isArray(raw.labels) ? raw.labels : []).flatMap((l) => {
    const name = str(l?.name);
    const color = labelColor(l?.color);
    return name ? [{ name, ...(color ? { color } : {}) }] : [];
  });
  const item: GitHubItemDetail = {
    kind,
    number,
    title,
    url,
    ...(login(raw.author) ? { author: login(raw.author) } : {}),
    createdAt: str(raw.createdAt) ?? "",
    updatedAt: str(raw.updatedAt) ?? "",
    labels,
    state: state === "MERGED" ? "merged" : state === "CLOSED" ? "closed" : "open",
    ...(reason ? { stateReason: reason } : {}),
    ...(str(raw.closedAt) ? { closedAt: str(raw.closedAt) } : {}),
    ...(str(raw.mergedAt) ? { mergedAt: str(raw.mergedAt) } : {}),
    assignees: (Array.isArray(raw.assignees) ? raw.assignees : []).flatMap((a) => (login(a) ? [login(a) as string] : [])),
    body: str(raw.body) ?? "",
  };
  if (kind === "pulls") {
    if (raw.isDraft === true) item.draft = true;
    if (str(raw.headRefName)) item.head = str(raw.headRefName);
    if (str(raw.baseRefName)) item.base = str(raw.baseRefName);
    const review = REVIEW[str(raw.reviewDecision) ?? ""];
    if (review) item.review = review;
    for (const key of ["additions", "deletions", "changedFiles"] as const) {
      const n = num(raw[key]);
      if (n !== undefined) item[key] = n;
    }
  }
  for (const part of parts) if (part.fields[kind]) part.read(raw, item);
  return fitDetail(item);
}

/**
 * What the read of one item may come to as JSON. Gasho's hub closes the working server's connection on a message past
 * 16 MB, and the screen asks again while it shows: past this, the oldest comments and reviews are left out.
 */
export const DETAIL_MAX_BYTES = 8 * 1024 * 1024;

const jsonBytes = (v: unknown): number => Buffer.byteLength(JSON.stringify(v) ?? "");

export function fitDetail(item: GitHubItemDetail, max = DETAIL_MAX_BYTES): GitHubItemDetail {
  let over = jsonBytes(item) - max;
  if (over <= 0) return item;
  const texts: { at: string; text: unknown }[] = [...(item.comments ?? []).map((c) => ({ at: c.createdAt, text: c })), ...(item.reviews ?? []).map((r) => ({ at: r.submittedAt, text: r }))];
  texts.sort((a, b) => a.at.localeCompare(b.at));
  const out = new Set<unknown>();
  for (const t of texts) {
    if (over <= 0) break;
    out.add(t.text);
    // With the comma between it and the next.
    over -= jsonBytes(t.text) + 1;
  }
  const comments = item.comments?.filter((c) => !out.has(c));
  const reviews = item.reviews?.filter((r) => !out.has(r));
  const commentsOut = (item.comments?.length ?? 0) - (comments?.length ?? 0);
  const reviewsOut = (item.reviews?.length ?? 0) - (reviews?.length ?? 0);
  return {
    ...item,
    ...(comments ? { comments } : {}),
    ...(reviews ? { reviews } : {}),
    ...(commentsOut > 0 ? { commentsLeftOut: (item.commentsLeftOut ?? 0) + commentsOut } : {}),
    ...(reviewsOut > 0 ? { reviewsLeftOut: (item.reviewsLeftOut ?? 0) + reviewsOut } : {}),
  };
}

/** The kind an item's URL says it is: gh issue view answers a pull request's number with the pull request. */
export function urlKind(url: string): GitHubKind | undefined {
  const m = /\/(issues|pull)\/\d+$/.exec(url);
  return m ? (m[1] === "pull" ? "pulls" : "issues") : undefined;
}

// ---- errors ----

const errorText = (e: unknown): string => {
  const err = (e ?? {}) as { stderr?: unknown; message?: unknown };
  return [err.stderr, err.message].filter((t): t is string => typeof t === "string").join("\n");
};

/** The field of `--json` that gh is older than, when that is why it failed: gh names only the first it does not know. */
export const unknownJsonField = (e: unknown): string | undefined => /Unknown JSON field: "([^"]+)"/.exec(errorText(e))?.[1];

/** gh pr view failed because the number is an issue's (or nothing's). */
export const notAPull = (e: unknown): boolean => /Could not resolve to a PullRequest/i.test(errorText(e));

/** Whether gh was stopped for its output (maxBuffer): `killed` is true then as when it took too long, and only the message tells. */
export const tooLarge = (e: unknown): boolean => /\(output too large\)$/m.test(String((e as { message?: unknown } | null | undefined)?.message ?? ""));

/** Why a gh call failed, for the person looking at the screen. `wrote`: it was one that changes GitHub (dispatch). */
export function ghError(e: unknown): string {
  const err = (e ?? {}) as { code?: unknown; stderr?: unknown; message?: unknown; killed?: unknown; wrote?: unknown; gashoPluginError?: unknown };
  if (err.gashoPluginError === true && typeof err.message === "string") return err.message;
  if (err.code === "ENOENT") {
    return "この working server に GitHub CLI（gh）がありません。gh を入れて、gh auth login でログインしてください。";
  }
  if (tooLarge(e)) return "GitHub からの答えが大きすぎて、読み込めませんでした。GitHub で開いてください。";
  if (err.killed === true) return err.wrote === true ? WRITE_UNKNOWN : "GitHub からの応答が遅く、読み込めませんでした。";
  const text = errorText(e);
  // Not "authentication" alone: the message has the command, and so the repository's name.
  if (/gh auth login|not logged in|authentication required/i.test(text)) {
    return "この working server の GitHub CLI（gh）がログインしていません。working server で gh auth login を実行してください。";
  }
  if (/Could not resolve to an? (issue|pull ?request)/i.test(text)) return "この番号の Issue や Pull request は見つかりません。";
  // A name gh did not find among the repository's labels, people, teams, milestones or projects: "could not add label:
  // 'x' not found" when an issue or pull request is made, only "'x' not found" when one is edited.
  const name = /(?:^|: )'(.+)' not found\s*$/m.exec(text);
  if (name) {
    const what = /could not add label/i.test(text) ? "ラベル" : /could not assign user/i.test(text) ? "担当者" : /could not request reviewer/i.test(text) ? "レビュアー" : "";
    return `${what}「${cut(name[1] ?? "", 100)}」が、このリポジトリで見つかりません。`;
  }
  if (/Could not resolve to a Repository|HTTP 404|not found/i.test(text)) {
    return "GitHub でこのリポジトリを読めませんでした。gh でログインしているアカウントに権限がないか、リポジトリがありません。";
  }
  const first = text
    .split("\n")
    .map((l) => l.trim())
    .find((l) => l && !l.startsWith("Command failed"));
  return `GitHub での処理に失敗しました：${cut(first ?? "原因が分かりません", 200)}`;
}
