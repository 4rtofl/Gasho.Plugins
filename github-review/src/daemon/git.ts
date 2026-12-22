// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// git for github-review, run with ctx.exec (no shell, no terminal, no prompts), and only in the clones found in the
// folders Gasho can start sessions in: a path from a browser never reaches git. A review worktree is
// review-<repository>-<number> beside the primary checkout (review-<owner>-<repository>-<number> when that name is
// taken; review-<number> before, still taken as one). A pull
// request of the same repository gets a local branch of its name that tracks origin's, so the reviewer can push to
// it; one from a fork is checked out at its head, detached, to read and test.
import { createHash } from "node:crypto";
import fs from "node:fs/promises";
import path from "node:path";
import { PluginError, type DaemonStartContext } from "@gasho/plugin-sdk/daemon";
import { PROJECT_FILES, type Created, type ProjectFiles, type PrWorktree, type Removed, type RepoOption } from "../types.ts";

export type Exec = DaemonStartContext["exec"];

/** What went wrong, for the person looking at the page (a PluginError: the page shows its words). */
export class ReviewError extends PluginError {}

// ---- what git gives ----

/** A worktree of `git worktree list --porcelain`. */
export interface WorktreeEntry {
  path: string;
  head?: string;
  /** Absent when HEAD is detached. */
  branch?: string;
  bare?: boolean;
  /** git still has it, but its folder is gone. */
  prunable?: boolean;
}

/** `git worktree list --porcelain`: the primary checkout first. */
export function parseWorktrees(porcelain: string): WorktreeEntry[] {
  const out: WorktreeEntry[] = [];
  let cur: WorktreeEntry | undefined;
  for (const line of porcelain.split("\n")) {
    if (line.startsWith("worktree ")) {
      cur = { path: line.slice("worktree ".length) };
      out.push(cur);
    } else if (!cur) continue;
    else if (line.startsWith("HEAD ")) cur.head = line.slice("HEAD ".length);
    else if (line.startsWith("branch refs/heads/")) cur.branch = line.slice("branch refs/heads/".length);
    else if (line === "bare") cur.bare = true;
    else if (line === "prunable" || line.startsWith("prunable ")) cur.prunable = true;
  }
  return out;
}

/** OWNER/REPO of a GitHub remote (https, optionally with credentials, or ssh). Never returns the raw URL. */
export function parseGitHubUrl(url: string): string | undefined {
  const m = url.trim().match(/github\.com[:/]([^/\s]+)\/([^/\s]+?)(?:\.git)?\/?$/);
  return m?.[1] && m[2] ? `${m[1]}/${m[2]}` : undefined;
}

/** A clone of a repository on GitHub and its worktrees (the primary checkout first), with real paths. */
export interface Clone {
  path: string;
  github: string;
  worktrees: WorktreeEntry[];
}

/**
 * The repository's name in a review worktree's name: REPO of OWNER/REPO, keeping only what GitHub allows in one
 * (letters, digits, ".", "-", "_"), so the folder name is safe whatever the clone's folder is called.
 */
export const repoName = (github: string): string => (github.split("/").pop() ?? "").replace(/[^A-Za-z0-9._-]/g, "").replace(/^\.+/, "");

/** The folder name of a pull request's review worktree: review-<repository>-<number>. */
export const reviewName = (github: string, number: number): string => {
  const repo = repoName(github);
  return repo ? `review-${repo}-${number}` : `review-${number}`;
};

/** The review worktree a pull request gets now: review-<repository>-<number> in the folder that holds the primary checkout. */
export const reviewPath = (clone: Pick<Clone, "path" | "github">, number: number): string => path.join(path.dirname(clone.path), reviewName(clone.github, number));

/**
 * The review worktree a pull request gets when review-<repository>-<number> is taken, as by a clone of another owner's
 * repository of the same name beside this one: review-<owner>-<repository>-<number>, the owner kept to what GitHub
 * allows in one (letters, digits, "-").
 */
export const ownedReviewPath = (clone: Pick<Clone, "path" | "github">, number: number): string | undefined => {
  const owner = (clone.github.split("/")[0] ?? "").replace(/[^A-Za-z0-9-]/g, "");
  const repo = repoName(clone.github);
  return owner && repo ? path.join(path.dirname(clone.path), `review-${owner}-${repo}-${number}`) : undefined;
};

/** The review worktree of a pull request made before the name held the repository's: review-<number>. */
export const legacyReviewPath = (primary: string, number: number): string => path.join(path.dirname(primary), `review-${number}`);

/** Where a pull request's review worktree may be: the name it gets now first, then the one with the owner, then the one from before. */
export const reviewPaths = (clone: Pick<Clone, "path" | "github">, number: number): string[] => {
  const owned = ownedReviewPath(clone, number);
  return [reviewPath(clone, number), ...(owned ? [owned] : []), legacyReviewPath(clone.path, number)];
};

/** The pull requests that have a review worktree in a clone, under either name. */
export function reviewNumbers(clone: Clone): number[] {
  const numbers = clone.worktrees.flatMap((w) => {
    const m = /^review-(?:.+-)?(\d{1,9})$/.exec(path.basename(w.path));
    const n = Number(m?.[1]);
    return m && n >= 1 && reviewPaths(clone, n).includes(w.path) ? [n] : [];
  });
  return [...new Set(numbers)];
}

/**
 * The worktree of a pull request in a clone: its review worktree, or else (for one of the same repository) the worktree
 * on its branch, which may be the primary checkout. One whose folder is gone comes too, to be made again or removed. A
 * fork's branch name says nothing about a local branch.
 */
export function prWorktree(clone: Clone, pr: { number: number; branch: string; fork?: boolean }): PrWorktree | undefined {
  const at = reviewPaths(clone, pr.number).flatMap((p) => clone.worktrees.filter((w) => w.path === p))[0];
  const missing = (w: WorktreeEntry) => (w.prunable ? { missing: true } : {});
  if (at) return { path: at.path, ...(at.branch ? { branch: at.branch } : {}), review: true, ...missing(at) };
  if (pr.fork) return undefined;
  const on = clone.worktrees.filter((w) => w.branch === pr.branch);
  const there = on.find((w) => !w.prunable) ?? on[0];
  return there && { path: there.path, branch: pr.branch, review: false, ...missing(there) };
}

// ---- running git ----

/** git with stable English output. Reads take no optional locks (git status would otherwise refresh the index). */
async function git(exec: Exec, cwd: string, args: string[], o: { timeoutMs?: number; maxBuffer?: number; write?: boolean } = {}): Promise<string> {
  const env: Record<string, string> = { LC_ALL: "C", ...(o.write ? {} : { GIT_OPTIONAL_LOCKS: "0" }) };
  const { stdout } = await exec("git", ["-C", cwd, ...args], { timeoutMs: o.timeoutMs ?? 15_000, maxBuffer: o.maxBuffer ?? 8 * 1024 * 1024, env });
  return stdout;
}

const succeeds = (p: Promise<unknown>): Promise<boolean> => p.then(
  () => true,
  () => false,
);

/** git's words or how it was stopped, raw. */
const gitText = (e: unknown): string => {
  const err = (e ?? {}) as { stderr?: unknown; message?: unknown };
  return [err.stderr, err.message].filter((t): t is string => typeof t === "string").join("\n");
};

/** git's own words for a failure: its last line that says something. */
function gitWords(e: unknown): string {
  if ((e as { killed?: unknown } | null)?.killed === true) return "git が時間内に終わりませんでした。";
  const lines = gitText(e)
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l && !l.startsWith("Command failed") && !l.startsWith("hint:"));
  return (lines.find((l) => /^(fatal|error):/.test(l)) ?? lines[0] ?? "原因が分かりません").slice(0, 300);
}

/** Runs a git step that changes something; a failure says which step and git's words. */
async function step(what: string, run: Promise<unknown>): Promise<void> {
  try {
    await run;
  } catch (e) {
    throw new ReviewError(`${what}できませんでした：${gitWords(e)}`);
  }
}

async function realPath(p: string): Promise<string> {
  return fs.realpath(p).catch(() => path.resolve(p));
}

/**
 * How many git commands run at once over many folders. Starting git can take a third of a second, and a working server
 * can have a hundred folders: one after another, they took longer than a call may wait.
 */
export const PARALLEL_GIT = 8;

/** `fn` of each of `items`, `n` at a time, in the order of `items`. */
export async function inParallel<T, R>(items: readonly T[], n: number, fn: (item: T) => Promise<R>): Promise<R[]> {
  const out: R[] = [];
  let next = 0;
  const worker = async () => {
    for (let i = next++; i < items.length; i = next++) out[i] = await fn(items[i] as T);
  };
  await Promise.all(Array.from({ length: Math.min(n, items.length) }, worker));
  return out;
}

/** What repoOptions found in the folders, used again where git fails the next time. */
export interface ReposRead {
  /** By folder, its repository's common git dir; null when it is in none. */
  commons: Map<string, string | null>;
  /** By common git dir, its repository; null when it is bare. */
  repos: Map<string, RepoOption | null>;
}

export interface RepoOptions {
  list: RepoOption[];
  read: ReposRead;
  /** The folders (real paths) git failed in, with nothing read there before: what they hold is not known. */
  unread: string[];
}

/**
 * The folder of a repository's primary checkout, which `git worktree list` in `dir` says is `listed`. Git works that out
 * from where the common git dir is; a submodule's is in its superproject's .git/modules, and is listed itself then:
 * core.worktree says where the submodule is checked out.
 */
async function primaryCheckout(exec: Exec, dir: string, common: string, listed: string): Promise<string> {
  if ((await realPath(common)) !== listed) return listed;
  const worktree = await git(exec, dir, ["--git-dir", common, "config", "--get", "core.worktree"]).then(
    (s) => s.trim(),
    (e: unknown) => {
      // Not set.
      if ((e as { code?: unknown } | null)?.code === 1) return "";
      throw e;
    },
  );
  return worktree ? path.resolve(common, worktree) : listed;
}

/**
 * The repositories in `folders` (those Gasho can start sessions in), one per repository however many of its worktrees
 * are there, by their primary checkout. Folders that are not in a repository and bare repositories are left out. Where
 * git fails without saying so (too slow on a busy working server, say), what `before` found there is used.
 */
export async function repoOptions(exec: Exec, folders: readonly string[], before?: ReposRead): Promise<RepoOptions> {
  const read: ReposRead = { commons: new Map(), repos: new Map() };
  await inParallel(folders, PARALLEL_GIT, async (dir) => {
    const common = await git(exec, dir, ["rev-parse", "--git-common-dir"]).then(
      (s): string | null | undefined => path.resolve(dir, s.trim()),
      // A folder gone is in none either.
      (e: unknown) => (/not a git repository|cannot change to/.test(gitText(e)) ? null : before?.commons.get(dir)),
    );
    if (common !== undefined) read.commons.set(dir, common);
  });
  // One folder of each repository, however many of its worktrees are among the folders.
  const first = new Map<string, string>();
  for (const dir of folders) {
    const common = read.commons.get(dir);
    if (common && !first.has(common)) first.set(common, dir);
  }
  await inParallel([...first], PARALLEL_GIT, async ([common, dir]) => {
    try {
      const primary = parseWorktrees(await git(exec, dir, ["worktree", "list", "--porcelain"]))[0];
      if (!primary || primary.bare) return read.repos.set(common, null);
      const checkout = await primaryCheckout(exec, dir, common, primary.path);
      const github = await git(exec, checkout, ["remote", "get-url", "origin"]).then(parseGitHubUrl, (e: unknown) => {
        if (/No such remote/.test(gitText(e))) return undefined;
        throw e;
      });
      read.repos.set(common, { path: await realPath(checkout), ...(github ? { github } : {}) });
    } catch {
      const was = before?.repos.get(common);
      if (was !== undefined) read.repos.set(common, was);
    }
  });
  const unknown = folders.filter((dir) => {
    const common = read.commons.get(dir);
    return common === undefined || (common !== null && !read.repos.has(common));
  });
  // Those on GitHub first: the others cannot be watched.
  const list = [...read.repos.values()]
    .filter((o): o is RepoOption => o !== null)
    .sort((a, b) => Number(!a.github) - Number(!b.github) || (a.github ?? a.path).localeCompare(b.github ?? b.path));
  return { list, read, unread: await Promise.all(unknown.map(realPath)) };
}

/**
 * What `git worktree list` of a clone depends on, read without starting git (which takes seconds for a few dozen
 * clones on a busy working server): each worktree's HEAD (the branch it is on), the files of the linked worktrees
 * (one added, removed or moved), and whether the folder each gitdir points to is there (git lists one removed by hand
 * as prunable, and writes nothing then). Git writes each file anew, so a change changes the file. Undefined when the
 * clone's .git is not a folder (a submodule, --separate-git-dir): git is asked every time.
 */
export async function worktreesStamp(primary: string): Promise<string | undefined> {
  const dir = path.join(primary, ".git");
  if (!(await fs.stat(dir).then((s) => s.isDirectory(), () => false))) return undefined;
  const stat = (p: string) => fs.stat(p).then((s) => `${s.ino}:${s.mtimeMs}:${s.size}`, () => "-");
  const linked = path.join(dir, "worktrees");
  const names = (await fs.readdir(linked).catch(() => [] as string[])).sort();
  // gitdir holds the worktree's .git file, relative to its own folder with worktree.useRelativePaths.
  const there = async (n: string) => {
    const to = await fs.readFile(path.join(linked, n, "gitdir"), "utf8").then((s) => s.trim(), () => "");
    return to && (await succeeds(fs.lstat(path.resolve(linked, n, to)))) ? "+" : "-";
  };
  const parts = await Promise.all([
    stat(path.join(dir, "HEAD")),
    stat(linked),
    ...names.flatMap((n) => [stat(path.join(linked, n, "HEAD")), stat(path.join(linked, n, "gitdir")), there(n)]),
  ]);
  return [names.join("/"), ...parts].join("|");
}

/** A repository's clone as it is now: its worktrees, with real paths. */
export async function readClone(exec: Exec, option: RepoOption & { github: string }): Promise<Clone> {
  const list = parseWorktrees(await git(exec, option.path, ["worktree", "list", "--porcelain"]));
  // The first is the primary checkout, by its folder: git gives a submodule's git folder there (primaryCheckout).
  return { path: option.path, github: option.github, worktrees: await Promise.all(list.map(async (w, i) => ({ ...w, path: i === 0 ? option.path : await realPath(w.path) }))) };
}

/** A pull request's head, as GitHub has it now. */
export interface PrHead {
  number: number;
  branch: string;
  fork: boolean;
  /** The commit at its head. */
  head?: string;
}

/** Whether GitHub has a commit, in the pull request's repository or in `repo` (OWNER/REPO); it rejects with why when GitHub cannot be read. */
export type OnGitHub = (oid: string, repo?: string) => Promise<boolean>;

/** A commit id as git and GitHub write it (SHA-1, or SHA-256), and never an option. */
const commitId = (s: string | undefined): string | undefined => (s && /^[0-9a-f]{40}(?:[0-9a-f]{24})?$/.test(s) ? s : undefined);

/** A branch name from GitHub that git takes as a branch, and never as an option. */
function branchName(b: string): string {
  if (!b || b.length > 250 || b.startsWith("-") || /[\s~^:?*[\\\0]|\.\.|@\{|\/\/|\.lock$|^\/|\/$/.test(b)) {
    throw new ReviewError(`ブランチ名「${b.slice(0, 100)}」を git で扱えません。`);
  }
  return b;
}

/**
 * Makes the review worktree of a pull request in a clone, or finds the worktree it has. One of the same repository is
 * on a local branch of its name, tracking origin's (made now, or one there already that has nothing origin lacks). One
 * from a fork is at its head, detached; so is one whose branch is gone from origin (merged and deleted), and one whose
 * local branch has commits origin lacks (the author rewrote the branch, or they are someone's work), which stays as it
 * is. A worktree whose folder is gone is removed first, as "片付ける" removes it, whatever its name.
 */
export async function createWorktree(exec: Exec, clone: Clone, pr: PrHead, o: { onGitHub?: OnGitHub } = {}): Promise<Created> {
  const found = prWorktree(clone, pr);
  if (found && !found.missing) return { path: found.path, created: false, ...(found.branch ? { branch: found.branch } : {}) };
  // Only once what it is made at has been fetched: one whose branch went from origin, and whose head cannot be fetched
  // either, would otherwise lose its local branch, and still get no worktree.
  const removeGone = async () => {
    if (!found) return;
    try {
      await removeWorktree(exec, clone, pr, o);
    } catch (e) {
      throw e instanceof ReviewError ? new ReviewError(`${found.path} のフォルダーは消えていますが、git に残っているものを片付けられないので、作り直しません。${e.message}`) : e;
    }
  };
  // Not a worktree of this clone's (else it was found above): the owner goes in the name, rather than using it.
  const names = [reviewPath(clone, pr.number), ownedReviewPath(clone, pr.number)].filter((p): p is string => p !== undefined);
  const taken = await Promise.all(names.map((p) => succeeds(fs.lstat(p))));
  const dest = names.find((_, i) => !taken[i]);
  if (!dest) {
    throw new ReviewError(`${names.join(" と ")} がもうあります。この repo の worktree ではないので、使いません。名前を変えるか消してから、もう一度作ってください。`);
  }
  const w = { write: true, timeoutMs: 60_000 };
  const made = async (note: string, branch?: string): Promise<Created> => {
    return { path: await realPath(dest), created: true, ...(branch ? { branch } : {}), ...(note ? { note } : {}) };
  };
  /**
   * At the pull request's head, detached: at the commit GitHub says is its head, not FETCH_HEAD, which any other fetch in
   * the clone meanwhile (another pull request's worktree being made, an editor's) writes too. `failed`: why origin's
   * branch could not be fetched, when this is made instead.
   */
  const detached = async (note: string, failed?: string): Promise<Created> => {
    const cannot = (why: string) => new ReviewError(failed ? `origin の ${pr.branch} を取ってくることができませんでした：${failed}（${why}）` : why);
    const head = commitId(pr.head);
    if (!head) throw cannot(`Pull request #${pr.number} の head の commit が分からないので、worktree を作りません。`);
    await git(exec, clone.path, ["fetch", "origin", `refs/pull/${pr.number}/head`], w).catch((e: unknown) => {
      throw cannot(`Pull request の head を取ってくることができませんでした：${gitWords(e)}`);
    });
    if (!(await succeeds(git(exec, clone.path, ["cat-file", "-e", `${head}^{commit}`])))) {
      throw cannot(`Pull request #${pr.number} の head が、GitHub から読んだあとに変わりました。もう一度作ってください。`);
    }
    await removeGone();
    await step("worktree を作ることが", git(exec, clone.path, ["worktree", "add", "--detach", dest, head], w));
    return made(note);
  };
  if (pr.fork) return detached("");
  const branch = branchName(pr.branch);
  const remote = `refs/remotes/origin/${branch}`;
  const fetchFailed = await git(exec, clone.path, ["fetch", "origin", `+refs/heads/${branch}:${remote}`], w).then(
    () => undefined,
    (e: unknown) => gitWords(e),
  );
  // GitHub keeps refs/pull/<number>/head after the branch is gone.
  if (fetchFailed) return detached(`origin の ${branch} を取ってこられなかったので（${fetchFailed}）、Pull request の head を detached HEAD で取ってきました。`, fetchFailed);
  await removeGone();
  // The upstream is set by hand: --track takes only a branch the clone fetches (not so in a clone of one branch).
  const track = () =>
    step(`ローカルの ${branch} に origin の ${branch} を追わせることが`, (async () => {
      await git(exec, clone.path, ["config", `branch.${branch}.remote`, "origin"], { write: true });
      await git(exec, clone.path, ["config", `branch.${branch}.merge`, `refs/heads/${branch}`], { write: true });
    })());
  const local = await succeeds(git(exec, clone.path, ["show-ref", "--verify", "--quiet", `refs/heads/${branch}`]));
  if (!local) {
    await step("worktree を作ることが", git(exec, clone.path, ["worktree", "add", "--no-track", "-b", branch, dest, remote], w));
    await track();
    return made("", branch);
  }
  // A local branch of that name, on no worktree (else it was found above): moved up to origin's, unless it has commits
  // origin lacks. Those may be the author's from before a force push, or someone's work: neither is lost, nor pushed.
  if (!(await succeeds(git(exec, clone.path, ["merge-base", "--is-ancestor", `refs/heads/${branch}`, remote])))) {
    await step("worktree を作ることが", git(exec, clone.path, ["worktree", "add", "--detach", dest, remote], w));
    return made(
      `ローカルのブランチ ${branch} に origin に無い commit があるので、そのままにして、origin の ${branch} を detached HEAD で取ってきました。push するときは git push origin HEAD:${branch} です。`,
    );
  }
  await step(`ローカルの ${branch} を origin に合わせることが`, git(exec, clone.path, ["branch", "--force", "--no-track", branch, remote], w));
  await track();
  await step("worktree を作ることが", git(exec, clone.path, ["worktree", "add", dest, branch], w));
  return made("", branch);
}

/** Which of PROJECT_FILES the review worktree of a pull request has at its top, as Claude Code would find them now. */
export async function projectFiles(clone: Clone, number: number): Promise<ProjectFiles> {
  const dir = reviewPaths(clone, number).find((p) => clone.worktrees.some((w) => w.path === p));
  if (!dir) throw new ReviewError(`Pull request #${number} のレビュー用の worktree（${reviewName(clone.github, number)}）はありません。`);
  if (!(await succeeds(fs.stat(dir)))) throw new ReviewError(`${dir} がありません。`);
  const files: string[] = [];
  for (const f of PROJECT_FILES) if (await succeeds(fs.lstat(path.join(dir, f.replace(/\/$/, ""))))) files.push(f);
  return { path: dir, files };
}

/**
 * The commit a worktree was made at, which was then the pull request's head: the first entry of the reflog of its HEAD
 * (`ref`, read in `cwd`), which `git worktree add` writes without a message. None once git has let that entry expire,
 * as the first one left may be a commit made in the worktree; nor when the newest entry is not `tip` (when given).
 */
async function madeAt(exec: Exec, cwd: string, ref: string, tip?: string): Promise<string | undefined> {
  const entries = await git(exec, cwd, ["log", "--walk-reflogs", "--format=%H %gs", ref, "--"]).then(
    (s) => s.split("\n").map((l) => l.trimEnd()).filter(Boolean),
    () => [],
  );
  if (tip && entries[0]?.split(" ")[0] !== tip) return undefined;
  return commitId(/^[0-9a-f]+$/.test(entries.at(-1) ?? "") ? entries.at(-1) : undefined);
}

/**
 * The folder git keeps a linked worktree's own files in (its HEAD, its index, the git folders of its submodules):
 * worktrees/<id> of the clone's git folder. Once the worktree's folder is gone, the one that says it was there.
 */
async function adminDir(exec: Exec, clone: Clone, wt: PrWorktree): Promise<string> {
  if (!wt.missing) return (await git(exec, wt.path, ["rev-parse", "--absolute-git-dir"])).trim();
  const linked = await realPath(path.resolve(clone.path, (await git(exec, clone.path, ["rev-parse", "--git-path", "worktrees"])).trim()));
  for (const id of await fs.readdir(linked)) {
    // Relative to its own folder with worktree.useRelativePaths.
    const to = await fs.readFile(path.join(linked, id, "gitdir"), "utf8").then((s) => s.trim(), () => "");
    if (to && path.resolve(linked, id, to) === path.join(wt.path, ".git")) return path.join(linked, id);
  }
  throw new ReviewError(`git に残っている ${wt.path} の記録が読めないので、片付けません。`);
}

/** The submodules of a worktree and those inside them, by their path from it. */
interface Submodules {
  checkedOut: string[];
  /** The folders of the others that hold files, which `git status` does not tell: their path and "/", and the files in them. */
  strays: { folder: string; files: string[] }[];
}

async function submodulesIn(exec: Exec, dir: string, under = ""): Promise<Submodules> {
  // The whole index, a line for each file: more than git's other answers here.
  const index = await git(exec, dir, ["ls-files", "--stage", "-z"], { maxBuffer: 64 * 1024 * 1024 });
  const paths = new Set(index.split("\0").flatMap((l) => /^160000 \S+ \d\t(.+)$/s.exec(l)?.[1] ?? []));
  const found = await inParallel([...paths], PARALLEL_GIT, async (p): Promise<Submodules> => {
    const [at, folder] = [path.join(dir, p), `${under}${p}/`];
    if (await succeeds(fs.lstat(path.join(at, ".git")))) {
      const inside = await submodulesIn(exec, at, folder);
      return { checkedOut: [under + p, ...inside.checkedOut], strays: inside.strays };
    }
    const files = await filesIn(at);
    return { checkedOut: [], strays: files.length > 0 ? [{ folder, files }] : [] };
  });
  return { checkedOut: found.flatMap((f) => f.checkedOut), strays: found.flatMap((f) => f.strays) };
}

/** The files in the folder `dir` and those inside it, by their path from it; none when there is no such folder. */
async function filesIn(dir: string): Promise<string[]> {
  const entries = await fs.readdir(dir, { recursive: true, withFileTypes: true }).catch((e: unknown) => {
    if (["ENOENT", "ENOTDIR"].includes(String((e as { code?: unknown }).code))) return [];
    throw e;
  });
  return entries.filter((e) => !e.isDirectory()).map((e) => path.relative(dir, path.join(e.parentPath, e.name)));
}

/** A submodule's git folder, which holds its commits. */
interface ModuleDir {
  /** The submodule's name (its path, unless .gitmodules says otherwise), after those it is inside. */
  name: string;
  dir: string;
}

/** The git folders of submodules in `modules` of a git folder, those of submodules not checked out now too. */
async function moduleDirs(modules: string, under = ""): Promise<ModuleDir[]> {
  const entries = await fs.readdir(modules, { withFileTypes: true }).catch((e: unknown) => {
    if ((e as { code?: unknown }).code === "ENOENT") return [];
    throw e;
  });
  const found = entries
    .filter((e) => e.isDirectory())
    .map(async (e): Promise<ModuleDir[]> => {
      const dir = path.join(modules, e.name);
      const name = under + e.name;
      // A name may hold "/" (libs/sub): a folder that is no git folder holds others.
      if (!(await succeeds(fs.lstat(path.join(dir, "HEAD"))))) return moduleDirs(dir, `${name}/`);
      return [{ name, dir }, ...(await moduleDirs(path.join(dir, "modules"), `${name}/`))];
    });
  return (await Promise.all(found)).flat();
}

/**
 * How many commits would be lost with a submodule's git folder: those its HEAD, its branches, its stash or its linked
 * worktrees are on, that no branch of a remote reaches. A shallow clone's remote branches do not reach the commit it was
 * checked out at, nor does one deleted since: such a commit counts as pushed when GitHub has it in the submodule's
 * repository. `unread`: why GitHub could not be asked.
 */
async function lostWith(exec: Exec, dir: string, onGitHub: OnGitHub | undefined): Promise<{ count: number; unread?: string }> {
  // core.worktree may name a folder that is gone, where git would stop.
  const run = (...args: string[]) => git(exec, dir, ["--git-dir", dir, "--work-tree", dir, ...args]);
  // Of a worktree linked to a git folder elsewhere, which stays, only its HEAD goes.
  const heads = (await succeeds(fs.lstat(path.join(dir, "commondir"))))
    ? [await run("rev-parse", "HEAD")]
    : [
        ...parseWorktrees(await run("worktree", "list", "--porcelain")).map((w) => w.head),
        ...(await run("for-each-ref", "--format=%(objectname)", "refs/heads", "refs/stash")).split("\n"),
      ];
  const tips = [...new Set(heads.flatMap((h) => commitId(h?.trim()) ?? []))].filter((h) => !/^0+$/.test(h));
  if (tips.length === 0) return { count: 0 };
  const lost = async (pushed: string[]) => (await run("rev-list", ...tips, "--not", "--remotes", ...pushed)).split("\n").filter(Boolean);
  const local = new Set(await lost([]));
  const repo = local.size > 0 && onGitHub ? await run("remote", "get-url", "origin").then(parseGitHubUrl, () => undefined) : undefined;
  if (!repo || !onGitHub) return { count: local.size };
  const pushed: string[] = [];
  try {
    for (const t of tips) if (local.has(t) && (await onGitHub(t, repo))) pushed.push(t);
  } catch (e) {
    return { count: local.size, unread: e instanceof Error ? e.message : "GitHub を読めませんでした。" };
  }
  return { count: (await lost(pushed)).length };
}

/** Files shown with "片付ける", at most: the rest are counted. */
export const SHOWN_FILES = 50;

/**
 * Removes the review worktree of a pull request and its local branch: never with uncommitted changes to the files git
 * tracks, or with a commit that is neither on a branch of a remote, nor the pull request's head, nor the commit the
 * worktree was made at (its author may have rebased or force-pushed since) when GitHub has it (`onGitHub`; without it,
 * that commit does not count). Its submodules' git folders go with it: never with a commit of theirs that was not pushed
 * (lostWith). Files git does not track (untracked or ignored, such as .env.local), and in the submodules what is not
 * committed too, go only once the person agreed to lose them: `agreed` is the `token` of an answer that listed them, and
 * still holds while they are the same. One whose folder is gone has no files to lose, and git forgets it, whatever its
 * name. `check`: only says what would go. `anyName`: the worktree on its branch counts too, whatever its name (a merge
 * asked to clean it up). Never the primary checkout.
 */
export async function removeWorktree(exec: Exec, clone: Clone, pr: PrHead, o: { agreed?: string; check?: boolean; anyName?: boolean; onGitHub?: OnGitHub } = {}): Promise<Removed> {
  const wt = prWorktree(clone, pr);
  if (!wt || wt.path === clone.path || !(wt.review || wt.missing || o.anyName)) throw new ReviewError(`Pull request #${pr.number} のレビュー用の worktree（${reviewName(clone.github, pr.number)}）はありません。`);
  const admin = await adminDir(exec, clone, wt);
  // One whose folder is gone is read in the primary checkout, which has its HEAD as worktrees/<id>/HEAD.
  const at = wt.missing
    ? { cwd: clone.path, tip: commitId(clone.worktrees.find((w) => w.path === wt.path)?.head), reflog: `worktrees/${path.basename(admin)}/HEAD` }
    : { cwd: wt.path, tip: "HEAD", reflog: "HEAD" };
  const tip = at.tip;
  if (!tip) throw new ReviewError(`${wt.path} の HEAD が読めないので、片付けません。`);
  if (!wt.missing) {
    // A submodule on another commit than its superproject says is listed below, with what changed in it.
    const changes = (await git(exec, wt.path, ["status", "--porcelain", "--untracked-files=no", "--ignore-submodules=all"])).split("\n").filter(Boolean).length;
    if (changes > 0) throw new ReviewError(`${wt.path} に未コミットの変更が ${changes} 件あるので、片付けません。`);
  }
  // The pull request's head counts as pushed: its branch may be gone from origin once merged. One not here is fetched
  // first: the worktree may be on a later head than the one it was made at, whose commits would be taken for the
  // reviewer's.
  const oid = commitId(pr.head);
  const have = (o: string) => succeeds(git(exec, at.cwd, ["cat-file", "-e", `${o}^{commit}`]));
  const unfetched = oid && !(await have(oid))
    ? await git(exec, at.cwd, ["fetch", "origin", `refs/pull/${pr.number}/head`], { write: true, timeoutMs: 30_000 }).then(() => undefined, gitWords)
    : undefined;
  const head = oid && (await have(oid)) ? [oid] : [];
  const count = async (pushed: string[]) => Number((await git(exec, at.cwd, ["rev-list", "--count", tip, "--not", "--remotes", ...head, ...pushed])).trim());
  let ahead = await count([]);
  // The commit the worktree was made at counts as pushed only once GitHub is found to have it: a review worktree made
  // by hand on a commit never pushed would otherwise go, with its branch.
  let unread = "";
  if (ahead > 0 && o.onGitHub) {
    const made = await madeAt(exec, at.cwd, at.reflog, wt.missing ? tip : undefined);
    const known = made ? await o.onGitHub(made).catch((e: unknown) => (e instanceof Error ? e.message : "GitHub を読めませんでした。")) : false;
    if (made && known === true) ahead = await count([made]);
    else if (typeof known === "string") unread = known;
  }
  if (ahead > 0 && unfetched) {
    throw new ReviewError(`Pull request #${pr.number} の head を取ってこられなかったので、${wt.path} の ${ahead} 個の commit が push 済みかを確かめられません。片付けません：${unfetched}`);
  }
  if (ahead > 0 && unread) throw new ReviewError(`GitHub を読めなかったので、${wt.path} の ${ahead} 個の commit が push 済みかを確かめられません。片付けません：${unread}`);
  if (ahead > 0) throw new ReviewError(`${wt.path} に、push していない commit が ${ahead} 個あるので、片付けません。`);
  const { checkedOut: submodules, strays } = wt.missing ? { checkedOut: [], strays: [] } : await submodulesIn(exec, wt.path);
  const modules = await moduleDirs(path.join(admin, "modules"));
  // One cloned by hand keeps its git folder in itself.
  const own = await inParallel(submodules, PARALLEL_GIT, async (name) => ({ name, dir: (await git(exec, path.join(wt.path, name), ["rev-parse", "--absolute-git-dir"])).trim() }));
  modules.push(...own.filter((m) => !modules.some((x) => x.dir === m.dir)));
  await inParallel(modules, PARALLEL_GIT, async ({ name, dir }) => {
    const lost = await lostWith(exec, dir, o.onGitHub).catch((e: unknown) => {
      throw new ReviewError(`${wt.path} の submodule ${name} を git で読めないので、片付けません：${gitWords(e)}`);
    });
    if (lost.count > 0 && lost.unread) {
      throw new ReviewError(`GitHub を読めなかったので、${wt.path} の submodule ${name} の ${lost.count} 個の commit が push 済みかを確かめられません。片付けません：${lost.unread}`);
    }
    if (lost.count > 0) throw new ReviewError(`${wt.path} の submodule ${name} に、push していない commit が ${lost.count} 個あるので、片付けません。`);
  });
  // What no commit holds, in the worktree and in each submodule, whose own `git status` tells. The options say what to
  // list whatever the settings (status.showUntrackedFiles=no hides untracked files, submodule.<name>.ignore submodules).
  // -z gives the names as they are, not quoted (日本語 メモ.txt).
  const status = async (...how: string[]) => {
    const of = await inParallel(wt.missing ? [] : ["", ...submodules.map((p) => `${p}/`)], PARALLEL_GIT, async (top) => {
      const out = await git(exec, path.join(wt.path, top), ["status", "--porcelain", "-z", "--no-renames", "--ignore-submodules=dirty", ...how]);
      return out.split("\0").filter(Boolean).map((l) => ({ state: l.slice(0, 2), path: top + l.slice(3) }));
    });
    return of.flat();
  };
  // A folder that holds only such files is one line (node_modules/), as is that of a submodule not checked out.
  const loose = [
    ...(await status("--untracked-files=normal", "--ignored=traditional")).map((f) => (f.state === "??" || f.state === "!!" ? f.path : `${f.path}（コミットしていない変更）`)),
    ...strays.map((s) => s.folder),
  ].sort();
  // The agreement holds while the files are the same, inside the folders listed as one line too (a folder git ignores,
  // such as node_modules/, stays one line: git does not look inside it).
  const token =
    loose.length > 0
      ? createHash("sha256")
          .update(
            [...(await status("--untracked-files=all", "--ignored=matching")).map((f) => `${f.state} ${f.path}`), ...strays.flatMap((s) => s.files.map((f) => `?? ${s.folder}${f}`))].sort().join("\0"),
          )
          .digest("hex")
          .slice(0, 32)
      : undefined;
  const what = { path: wt.path, ...(wt.branch ? { branch: wt.branch } : {}), files: loose.slice(0, SHOWN_FILES), fileCount: loose.length, ...(token ? { token } : {}) };
  if (o.check || (token && o.agreed !== token)) return { ...what, removed: false };
  // Git never removes a worktree that has, or had, submodules without --force, even with nothing to lose in them.
  const force = token !== undefined || modules.length > 0 || (await succeeds(fs.lstat(path.join(admin, "modules"))));
  // Stopped halfway, git leaves some of the files: submodules make them many.
  await step("worktree を消すことが", git(exec, clone.path, ["worktree", "remove", ...(force ? ["--force"] : []), wt.path], { write: true, timeoutMs: 90_000 }));
  if (wt.branch) await step(`worktree は消しましたが、ローカルのブランチ ${wt.branch} を消すことが`, git(exec, clone.path, ["branch", "-D", wt.branch], { write: true }));
  return { ...what, files: [], removed: true };
}
