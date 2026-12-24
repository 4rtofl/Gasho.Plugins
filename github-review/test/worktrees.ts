// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Records what the daemon part answers when it makes and removes review worktrees with the real git, and what is left
// after each, into worktrees/<name>.json for the same part in Rust to be checked against (worktrees.rs).
//
//   node github-review/test/worktrees.ts            records them
//   node github-review/test/worktrees.ts --check    only says which are not as they are recorded now
//
// A scene is a row of steps in a folder of its own: git run by the person, files written, and calls to the daemon part,
// whose git runs for real and whose gh is answered here. The repositories of GitHub are bare ones in
// <root>/github.com/<OWNER>/<REPO>.git, which git takes for https://github.com/ (url.<base>.insteadOf). The author and the time of every
// commit are the same each time, and so are the ids of the commits and what the person agrees to (`token`).
import { execFile } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { promisify } from "node:util";
import type { ExecError } from "@gasho/plugin-sdk/daemon";
import { CallError, execError, fakeContext, loadDaemon, type Ran, type Run } from "../../test/daemon.ts";
import { format } from "../../test/samples.ts";

const ROOT = "<root>";
const DIR = path.join(import.meta.dirname, "worktrees");
const DATE = "2026-11-17T10:00:00Z";
/** What git is told by its environment, in place of the settings of this machine. */
const CONFIG = { "user.name": "t", "user.email": "t@example.com", "init.defaultBranch": "main", "commit.gpgsign": "false", "protocol.file.allow": "always" };
const ENV: Record<string, string> = {
  GIT_CONFIG_GLOBAL: "/dev/null",
  GIT_CONFIG_NOSYSTEM: "1",
  GIT_AUTHOR_DATE: DATE,
  GIT_COMMITTER_DATE: DATE,
  GIT_TERMINAL_PROMPT: "0",
  LC_ALL: "C",
};
/** The environment of every git: GitHub is the repositories in the folder of the scene. */
function envOf(root: string): Record<string, string> {
  const config = Object.entries({ ...CONFIG, [`url.file://${root}/github.com/.insteadOf`]: "https://github.com/" });
  return { ...ENV, GIT_CONFIG_COUNT: String(config.length), ...Object.fromEntries(config.flatMap(([k, v], i) => [[`GIT_CONFIG_KEY_${i}`, k], [`GIT_CONFIG_VALUE_${i}`, v]])) };
}

/** A step of the person's: paths are from the root. */
type Step = { git: [dir: string, ...args: string[]] } | { write: [file: string, text: string] } | { folder: string } | { remove: string } | Call;

interface Call {
  call: string;
  params: unknown;
  folders: string[];
  /** Runs this git once the daemon part's git with the argument `after` ended. */
  meanwhile?: Meanwhile;
  gh: { args: string[]; repo?: string; maxAgeSeconds?: number; timeoutMs?: number; stdout?: string; error?: { code: number; stderr: string } }[];
  /** The git of the daemon part, sorted: "read" or "write" (which may take locks), its timeout in milliseconds, its arguments. */
  runs: string[];
  answer?: unknown;
  /** For the person. */
  error?: string;
  failed?: true;
  left: string[];
}
interface Meanwhile {
  after: string;
  git: [dir: string, ...args: string[]];
}

interface Pull {
  branch: string;
  fork?: boolean;
  /** Its head's commit: that of refs/pull/<number>/head or of the branch on GitHub when not given; null: GitHub says none. */
  head?: string | null;
}

class Stage {
  readonly steps: Step[] = [];
  readonly root: string;
  /** The folders Gasho can start sessions in. */
  folders = ["r/main"];
  pulls: Record<string, Pull> = {
    5: { branch: "feat/5-a" },
    6: { branch: "feat/6-b" },
    7: { branch: "main", fork: true },
    8: { branch: "main", fork: true },
  };
  /** GitHub says of any commit that it has it, or not; how gh fails when it is asked; undefined: as its repositories are. */
  has: boolean | Error | undefined;
  /** How gh fails when the pull request is asked for. */
  fails: Error | undefined;
  readonly #daemon: Awaited<ReturnType<typeof loadDaemon>>;
  readonly #dataDir: string;
  #started = false;
  #answer: Run = () => "";

  constructor(root: string, daemon: Awaited<ReturnType<typeof loadDaemon>>) {
    this.root = root;
    this.#daemon = daemon;
    this.#dataDir = path.join(root, "data-dir");
  }

  at(p: string): string {
    return path.join(this.root, p);
  }
  #out(s: string): string {
    return s.replaceAll(this.root, ROOT);
  }

  async #run(dir: string, args: string[]): Promise<string> {
    return (await promisify(execFile)("git", ["-C", this.at(dir), ...args], { env: { ...process.env, ...envOf(this.root) }, maxBuffer: 64 * 1024 * 1024 })).stdout;
  }

  /** Runs git in the folder `dir`: what it wrote, without the space around it. */
  async git(dir: string, ...args: string[]): Promise<string> {
    const out = await this.#run(dir, args.map((a) => a.replaceAll(ROOT, this.root)));
    this.steps.push({ git: [dir, ...args] });
    return out.trim();
  }
  /** Reads with git: no step. */
  async rev(dir: string, ref: string): Promise<string> {
    return (await this.#run(dir, ["rev-parse", "--verify", ref])).trim();
  }
  write(file: string, text = "x\n"): void {
    fs.mkdirSync(path.dirname(this.at(file)), { recursive: true });
    fs.writeFileSync(this.at(file), text);
    this.steps.push({ write: [file, text] });
  }
  folder(dir: string): void {
    fs.mkdirSync(this.at(dir), { recursive: true });
    this.steps.push({ folder: dir });
  }
  remove(p: string): void {
    fs.rmSync(this.at(p), { recursive: true });
    this.steps.push({ remove: p });
  }
  /** Writes a file and commits all there is in `dir`. */
  async commit(dir: string, file: string, text = `${file}\n`): Promise<void> {
    this.write(`${dir}/${file}`, text);
    await this.git(dir, "add", ".");
    await this.git(dir, "commit", "-q", "-m", file);
  }

  async #gh(args: string[]): Promise<string | Error> {
    const vars = Object.fromEntries(args.flatMap((a, i) => (args[i - 1] === "-f" ? [[a.slice(0, a.indexOf("=")), a.slice(a.indexOf("=") + 1)]] : [])));
    const query = vars.query as string;
    const origin = `github.com/${vars.owner}/${vars.name}.git`;
    if (query.includes("nameWithOwner }") && !query.startsWith("query($owner")) {
      const names = [...query.matchAll(/r(\d+): repository/g)].map(([, i]) => [`r${i}`, { nameWithOwner: `${vars[`o${i}`]}/${vars[`n${i}`]}` }]);
      return JSON.stringify({ data: Object.fromEntries(names) });
    }
    if (query.includes("object(oid: $oid)")) {
      if (this.has instanceof Error) return this.has;
      const has = this.has ?? (await this.#run(origin, ["cat-file", "-e", `${vars.oid}^{commit}`]).then(() => true, () => false));
      return JSON.stringify({ data: { repository: { object: has ? { oid: vars.oid } : null } } });
    }
    if (this.fails) return this.fails;
    const number = Number(/pullRequest\(number: (\d+)\)/.exec(query)?.[1]);
    const pull = this.pulls[number];
    if (!pull) return JSON.stringify({ data: { repository: { pullRequest: null } } });
    const head = pull.head === undefined ? await this.rev(origin, `refs/pull/${number}/head`).catch(() => this.rev(origin, `refs/heads/${pull.branch}`)).catch(() => null) : pull.head;
    const pullRequest = { number, title: `t${number}`, url: `https://github.com/o/r/pull/${number}`, state: "OPEN", headRefName: pull.branch, headRefOid: head, isCrossRepository: pull.fork === true, repository: { nameWithOwner: `${vars.owner}/${vars.name}` } };
    return JSON.stringify({ data: { repository: { pullRequest } } });
  }

  /** What there is of the clones after a call. */
  async #left(): Promise<string[]> {
    const lines: string[] = [];
    for (const dir of this.folders) {
      lines.push(...(await this.#run(dir, ["worktree", "list", "--porcelain"])).split("\n").filter(Boolean));
      lines.push(...(await this.#run(dir, ["for-each-ref", "--format=%(refname) %(objectname)"])).split("\n").filter(Boolean));
      lines.push(...(await this.#run(dir, ["config", "--local", "--list"])).split("\n").filter((l) => l.startsWith("branch.")));
      const beside = path.dirname(dir);
      lines.push(...fs.readdirSync(this.at(beside)).sort().map((f) => `folder ${beside}/${f}`));
    }
    return lines.map((l) => this.#out(l));
  }

  async call(method: string, params: unknown, o: { meanwhile?: Meanwhile } = {}): Promise<Record<string, unknown>> {
    const step: Call = { call: method, params, folders: [...this.folders], ...o, gh: [], runs: [], left: [] };
    // What the daemon part kept of the context it was started with is asked of the call that runs now.
    this.#answer = async ({ command, args, options }: Ran) => {
      const { env = {}, timeoutMs, maxBuffer: _, ...rest } = (options ?? {}) as { env?: Record<string, string>; timeoutMs?: number; maxBuffer?: number };
      if (command === "gh") {
        const a = await this.#gh(args);
        step.gh.push({ args, ...rest, ...(timeoutMs ? { timeoutMs } : {}), ...(a instanceof Error ? { error: { code: Number((a as ExecError).code), stderr: (a as ExecError).stderr } } : { stdout: a }) });
        return a;
      }
      if (command !== "git") throw new Error(`${command} is not of the plugin`);
      step.runs.push(this.#out(`${env.GIT_OPTIONAL_LOCKS === "0" ? "read" : "write"} ${timeoutMs} ${args.join(" ")}`));
      try {
        const done = await promisify(execFile)("git", args, { env: { ...process.env, ...envOf(this.root), ...env }, maxBuffer: 64 * 1024 * 1024 });
        const m = o.meanwhile;
        if (m && args.includes(m.after)) await this.#run(m.git[0], m.git.slice(1));
        return done;
      } catch (e) {
        const { code, stdout, stderr } = e as { code: number; stdout: string; stderr: string };
        const failed = execError({ code, stdout, stderr });
        // The words of gasho-daemon.
        failed.message = `Command failed: git ${args.join(" ")} (exit code ${code})\n${stderr}`;
        return failed;
      }
    };
    const { ctx } = fakeContext({ dataDir: this.#dataDir, run: (ran) => this.#answer(ran) });
    ctx.folders = () => this.folders.map((f) => this.at(f));
    if (!this.#started) {
      this.#started = true;
      fs.mkdirSync(this.#dataDir);
      await this.#daemon.start(ctx);
      // Once the folders are listed: what that runs is not of the call.
      await this.#daemon.call("options", null, ctx);
      step.runs = [];
    }
    try {
      step.answer = JSON.parse(this.#out(JSON.stringify(await this.#daemon.call(method, params, ctx)))) as unknown;
    } catch (e) {
      if (!(e instanceof CallError)) throw e;
      if (e.user) step.error = this.#out(e.message);
      else {
        console.log(`  ${method} failed: ${e.cause instanceof Error ? e.cause.message.split("\n")[0] : String(e.cause)}`);
        step.failed = true;
      }
    }
    step.runs.sort();
    step.left = await this.#left();
    this.steps.push(step);
    return (step.answer ?? {}) as Record<string, unknown>;
  }

  create = (number: number, o?: { meanwhile?: Meanwhile }) => this.call("create", { repo: "o/r", number }, o);
  /** "片付ける"; `agreed`: the token of the answer before, once the person agreed. */
  tidy = (number: number, over: object = {}) => this.call("remove", { repo: "o/r", number, ...over });
  files = (number: number) => this.call("projectFiles", { repo: "o/r", number });
}

/** A bare repository on GitHub, and a clone of it at `seed` that pushes to it, with one commit on main. */
async function repository(s: Stage, repo: string, seed: string, more: () => Promise<unknown> = async () => {}): Promise<string> {
  const origin = `github.com/${repo}.git`;
  s.folder(origin);
  await s.git(origin, "init", "-q", "--bare");
  // As GitHub does: a commit no branch ends at can be fetched by its id.
  await s.git(origin, "config", "uploadpack.allowAnySHA1InWant", "true");
  await s.git(".", "clone", "-q", `https://${origin}`, seed);
  s.write(`${seed}/.gitignore`, ".env.local\nnode_modules/\n");
  await more();
  await s.commit(seed, "f.txt");
  await s.git(seed, "push", "-q", "origin", "HEAD:main");
  return origin;
}

const ORIGIN = "github.com/o/r.git";

/** o/r with the branches feat/5-a and feat/6-b and the pull requests #7 and #8 from forks, and a clone of it at r/main. */
async function plain(s: Stage): Promise<void> {
  await repository(s, "o/r", "seed");
  for (const branch of ["feat/5-a", "feat/6-b"]) {
    await s.git("seed", "checkout", "-q", "-b", branch, "main");
    await s.commit("seed", "f.txt", `${branch}\n`);
    await s.git("seed", "push", "-q", "origin", branch);
  }
  for (const n of [7, 8]) {
    await s.git("seed", "checkout", "-q", "-b", `fork-${n}`, "main");
    await s.commit("seed", "f.txt", `from fork ${n}\n`);
    await s.git("seed", "push", "-q", "origin", `HEAD:refs/pull/${n}/head`);
  }
  s.folder("r");
  await s.git(".", "clone", "-q", `https://${ORIGIN}`, "r/main");
}

/**
 * plain(), whose feat/5-a has the submodule libs/sub (one commit behind its main), which has the submodule deep, both
 * checked out in the review worktree of #5 unless `checkOut` is false.
 */
async function withSubmodules(s: Stage, checkOut: string[] | false = [], at = "libs/sub"): Promise<void> {
  await plain(s);
  const deep = await repository(s, "o/deep", "seed-deep");
  const sub = await repository(s, "o/sub", "seed-sub", () => s.git("seed-sub", "submodule", "add", "-q", `https://${deep}`, "deep"));
  await s.git("seed", "checkout", "-q", "feat/5-a");
  await s.git("seed", "submodule", "add", "-q", "--name", "libs/sub", `https://${sub}`, at);
  await s.git("seed", "commit", "-q", "-m", "add the submodule");
  await s.git("seed", "push", "-q", "origin", "feat/5-a");
  await s.git("seed-sub", "commit", "-q", "--allow-empty", "-m", "newer");
  await s.git("seed-sub", "push", "-q", "origin", "HEAD:main");
  await s.git("r/main", "fetch", "-q", "origin");
  await s.create(5);
  if (checkOut) await s.git("r/review-r-5", "submodule", "--quiet", "update", "--init", "--recursive", ...checkOut);
}

const WT5 = "r/review-r-5";
const WT6 = "r/review-r-6";
const WT7 = "r/review-r-7";
const SUB = `${WT5}/libs/sub`;

/** The branch `ref` of origin moves to a commit of the same files on top of main, as after a rebase. */
async function rebased(s: Stage, ref: string): Promise<string> {
  const next = await s.git(ORIGIN, "commit-tree", `${await s.rev(ORIGIN, ref)}^{tree}`, "-p", await s.rev(ORIGIN, "main"), "-m", "rebased");
  await s.git(ORIGIN, "update-ref", ref, next);
  return next;
}

const scenes: Record<string, (s: Stage) => Promise<unknown>> = {
  "create-branch": async (s) => {
    await plain(s);
    await s.create(5);
    await s.create(5);
    await s.files(5);
    // A local branch of the name there already moves up to origin's.
    await s.git("r/main", "branch", "feat/6-b", "origin/main");
    await s.create(6);
  },
  "create-fork": async (s) => {
    await plain(s);
    // Another fetch in the clone writes FETCH_HEAD meanwhile.
    await s.create(7, { meanwhile: { after: "refs/pull/7/head", git: ["r/main", "fetch", "-q", "origin", "refs/pull/8/head"] } });
    await s.files(7);
    s.folder(`${WT7}/.claude`);
    s.write(`${WT7}/.mcp.json`, "{}");
    await s.files(7);
    for (const f of ["CLAUDE.md", "CLAUDE.local.md"]) s.write(`${WT7}/${f}`);
    await s.files(7);
    await s.files(8);
    // Pushed over after GitHub was read; and GitHub says no head.
    s.pulls[8]!.head = "1".repeat(40);
    await s.create(8);
    s.pulls[8]!.head = null;
    await s.create(8);
    s.pulls[8]!.head = "--help";
    await s.create(8);
  },
  "create-names-taken": async (s) => {
    await plain(s);
    s.folder("r/review-r-5");
    await s.create(5);
    s.folder("r/review-r-6");
    s.write("r/review-o-r-6");
    await s.create(6);
  },
  "create-local-commits": async (s) => {
    await plain(s);
    await s.git("r/main", "fetch", "-q", "origin", "feat/5-a:feat/5-a");
    await s.git("r/main", "checkout", "-q", "feat/5-a");
    await s.commit("r/main", "g.txt");
    // The primary checkout is on the branch: the pull request is there.
    await s.create(5);
    await s.tidy(5);
    await s.git("r/main", "checkout", "-q", "main");
    await s.create(5);
    await s.tidy(5);
  },
  "create-single-branch": async (s) => {
    await plain(s);
    s.folder("s");
    await s.git(".", "clone", "-q", "--single-branch", "--depth", "1", `https://${ORIGIN}`, "s/main");
    s.folders = ["s/main"];
    await s.create(5);
    await s.tidy(5);
  },
  "create-branch-gone": async (s) => {
    await plain(s);
    await s.create(6);
    s.remove(WT6);
    const head = await s.rev(ORIGIN, "feat/6-b");
    await s.git(ORIGIN, "branch", "-q", "-D", "feat/6-b");
    // Neither the branch nor the head can be fetched: what git has of the worktree stays.
    s.pulls[6]!.head = head;
    await s.create(6);
    s.pulls[6]!.head = null;
    await s.create(6);
    // GitHub keeps the head of a merged pull request.
    await s.git(ORIGIN, "update-ref", "refs/pull/6/head", head);
    s.pulls[6]!.head = head;
    await s.create(6);
    await s.tidy(6);
  },
  "create-refused": async (s) => {
    await plain(s);
    await s.git("r/main", "remote", "set-url", "origin", `${ROOT}/nowhere/github.com/o/r.git`);
    for (const n of [5, 7]) await s.create(n);
    for (const branch of ["-x", "a b", "a..b", "a@{b", "a//b", "a.lock", "/a", "a/", "a~1", "a^", "a:b", "a?", "a*", "a[b", "a\\b", "長".repeat(251), `${"あ".repeat(120)}..`]) {
      s.pulls[9] = { branch, head: null };
      await s.create(9);
    }
    s.pulls[9] = { branch: "長".repeat(250), head: null };
    await s.create(9);
    await s.create(10);
    await s.tidy(10);
    await s.call("create", { repo: "o/other", number: 5 });
    await s.call("projectFiles", { repo: "o/other", number: 5 });
    for (const params of [null, {}, { repo: "o/r" }, { repo: "o", number: 5 }, { repo: "o/r", number: 0 }, { repo: "o/r", number: 1.5 }, { repo: "o/r", number: "5" }, { repo: "-o/r", number: 5 }]) {
      for (const method of ["create", "projectFiles", "remove"]) await s.call(method, params);
    }
    s.fails = execError({ stderr: "gh: Bad credentials (HTTP 401)\n" });
    await s.create(5);
    await s.tidy(5);
  },
  "two-owners": async (s) => {
    await plain(s);
    s.folder("github.com/x");
    await s.git(".", "clone", "-q", "--mirror", `https://${ORIGIN}`, "github.com/x/r.git");
    await s.git(".", "clone", "-q", `https://github.com/x/r.git`, "r/other");
    s.folders = ["r/main", "r/other"];
    const x = { repo: "x/r", number: 5 };
    await s.create(5);
    await s.call("create", x);
    await s.call("create", x);
    await s.call("projectFiles", x);
    await s.call("remove", x);
    await s.call("remove", x);
  },
  "old-names": async (s) => {
    await plain(s);
    await s.git("r/main", "worktree", "add", "-q", "--track", "-b", "feat/5-a", `${ROOT}/r/review-5`, "origin/feat/5-a");
    // Not of a pull request: another repository's name, and one in another folder.
    await s.git("r/main", "worktree", "add", "-q", "--detach", `${ROOT}/r/review-other-8`, "HEAD");
    s.folder("elsewhere");
    await s.git("r/main", "worktree", "add", "-q", "--detach", `${ROOT}/elsewhere/review-r-8`, "HEAD");
    await s.create(5);
    await s.files(5);
    await s.tidy(5);
    await s.files(8);
    await s.tidy(8);
  },
  "remove-commits": async (s) => {
    await plain(s);
    await s.create(5);
    s.write(`${WT5}/f.txt`, "changed\n");
    await s.tidy(5);
    await s.git(WT5, "rm", "-q", "--cached", ".gitignore");
    await s.tidy(5, { check: true });
    await s.git(WT5, "reset", "-q", "--hard");
    await s.commit(WT5, "new.txt");
    await s.tidy(5);
    await s.git(WT5, "push", "-q", "origin", "HEAD:feat/5-a");
    // Merged and deleted on GitHub, and pruned here: only the pull request's head says the commit was pushed.
    const head = await s.rev(ORIGIN, "feat/5-a");
    await s.git(ORIGIN, "branch", "-q", "-D", "feat/5-a");
    await s.git("r/main", "fetch", "-q", "--prune", "origin");
    s.pulls[5]!.head = null;
    await s.tidy(5);
    s.pulls[5]!.head = head;
    await s.tidy(5, { check: true });
    await s.tidy(5);
  },
  "remove-files": async (s) => {
    await plain(s);
    await s.create(5);
    // Whatever the settings say of files git does not track.
    await s.git("r/main", "config", "status.showUntrackedFiles", "no");
    s.write(`${WT5}/.env.local`, "TOKEN=x\n");
    s.write(`${WT5}/node_modules/a/index.js`);
    let last = await s.tidy(5, { check: true });
    await s.tidy(5);
    await s.tidy(5, { agreed: "0".repeat(32) });
    await s.tidy(5, { agreed: 5 });
    // A name as it is, not quoted; those that UTF-16 and UTF-8 sort apart.
    for (const f of ["日本語 メモ.txt", 'a "b".txt', "tab\there.txt", "line\nbreak.txt", "～.txt", "😀.txt", " space "]) s.write(`${WT5}/${f}`);
    last = await s.tidy(5, { agreed: last.token });
    // A file added inside a folder that is one line is asked about again too; not so in one git ignores.
    s.write(`${WT5}/scratch/a.txt`);
    last = await s.tidy(5, { agreed: last.token });
    s.write(`${WT5}/scratch/added after listing.txt`);
    last = await s.tidy(5, { agreed: last.token });
    s.write(`${WT5}/node_modules/b/index.js`);
    // More than are shown.
    for (let i = 0; i < 45; i++) s.write(`${WT5}/n${i}.txt`);
    await s.tidy(5, { agreed: last.token });
    last = await s.tidy(5, { check: true, agreed: last.token });
    // The agreement is not to a commit.
    await s.git(WT5, "commit", "-q", "--allow-empty", "-m", "mine");
    await s.tidy(5, { agreed: last.token });
    await s.git(WT5, "reset", "-q", "--hard", "HEAD~1");
    await s.tidy(5, { agreed: last.token });
  },
  "remove-locked": async (s) => {
    await plain(s);
    await s.create(5);
    await s.git("r/main", "worktree", "lock", "--reason", "in use", `${ROOT}/${WT5}`);
    await s.tidy(5);
    // Its folder is gone and it is locked: git does not say that it is prunable.
    s.remove(WT5);
    await s.create(5);
    await s.files(5);
    await s.tidy(5);
  },
  "remove-moved-on": async (s) => {
    await plain(s);
    await s.create(7);
    // The worktree is on a later head than the one it was made at, and the pull request got one more after that.
    const old = await s.rev(ORIGIN, "refs/pull/7/head");
    const push = async (parent: string) => {
      const oid = await s.git(ORIGIN, "commit-tree", `${old}^{tree}`, "-p", parent, "-m", "more from the fork");
      await s.git(ORIGIN, "update-ref", "refs/pull/7/head", oid);
      return oid;
    };
    const later = await push(old);
    await s.git(WT7, "fetch", "-q", "origin", later);
    await s.git(WT7, "checkout", "-q", "--detach", later);
    const next = await push(later);
    s.pulls[7]!.head = next;
    await s.git("r/main", "remote", "set-url", "origin", `${ROOT}/nowhere/github.com/o/r.git`);
    await s.tidy(7);
    await s.git("r/main", "remote", "set-url", "origin", `https://${ORIGIN}`);
    await s.tidy(7);
  },
  "remove-rebased": async (s) => {
    await plain(s);
    await s.create(7);
    await rebased(s, "refs/pull/7/head");
    await s.commit(WT7, "review.txt");
    await s.tidy(7);
    await s.git(WT7, "reset", "-q", "--hard", "HEAD~1");
    // The commit it was made at counts only once GitHub is found to have it.
    s.has = execError({ stderr: "gh: Something went wrong (HTTP 502)\n" });
    await s.tidy(7);
    s.has = false;
    await s.tidy(7);
    s.has = undefined;
    await s.tidy(7);

    await s.create(6);
    await rebased(s, "refs/heads/feat/6-b");
    await s.git("r/main", "fetch", "-q", "origin");
    await s.tidy(6);
    // The reviewer's commit, pushed and then force-pushed away; the reflog lost its older entries.
    await s.create(6);
    await s.commit(WT6, "review.txt");
    await s.git(WT6, "push", "-q", "origin", "HEAD:feat/6-b");
    await rebased(s, "refs/heads/feat/6-b");
    await s.git("r/main", "fetch", "-q", "origin");
    await s.git(WT6, "reflog", "delete", "HEAD@{1}");
    await s.tidy(6);
  },
  "remove-by-hand": async (s) => {
    await plain(s);
    // Of a commit never pushed: GitHub does not have the one it was made at.
    await s.git("r/main", "switch", "-q", "-c", "wip");
    await s.commit("r/main", "wip.txt");
    await s.git("r/main", "switch", "-q", "main");
    await s.git("r/main", "worktree", "add", "-q", `${ROOT}/r/review-5`, "wip");
    await s.tidy(5);
    // One of any name goes only when a merge asked for it to be cleaned up, and the primary checkout never does.
    await s.git("r/main", "worktree", "add", "-q", `${ROOT}/r/issue-6`, "-b", "feat/6-b", "origin/feat/6-b");
    await s.create(6);
    await s.files(6);
    await s.tidy(6);
    await s.call("cleanup", { repo: "o/r", number: 6, action: "follow", kind: "sendBack" });
    await s.tidy(6);
    await s.call("cleanup", { repo: "O/R", number: 6, action: "follow", kind: "merge", sha: "0123456" });
    await s.tidy(6, { check: true });
    await s.tidy(6);
    await s.git("r/main", "checkout", "-q", "-b", "feat/6-b", "origin/feat/6-b");
    await s.tidy(6);
  },
  "folder-gone": async (s) => {
    await plain(s);
    await s.create(7);
    s.remove(WT7);
    await s.files(7);
    await s.create(7);
    // Its HEAD and its reflog are read in the primary checkout then.
    s.remove(WT7);
    await rebased(s, "refs/pull/7/head");
    s.has = false;
    await s.tidy(7);
    s.has = undefined;
    await s.tidy(7);

    // A commit made in it is only on its HEAD, which git forgets with it.
    await s.create(8);
    await s.commit("r/review-r-8", "review.txt");
    s.remove("r/review-r-8");
    await s.create(8);
    await s.tidy(8);

    await s.create(5);
    s.remove(WT5);
    await s.tidy(5, { check: true });
    await s.tidy(5);
  },
  "folder-gone-of-any-name": async (s) => {
    await plain(s);
    await s.git("r/main", "worktree", "add", "-q", `${ROOT}/r/issue-6`, "-b", "feat/6-b", "origin/feat/6-b");
    s.remove("r/issue-6");
    await s.create(6);
    await s.tidy(6);
    await s.git("r/main", "worktree", "add", "-q", `${ROOT}/r/issue-5`, "-b", "feat/5-a", "origin/feat/5-a");
    await s.commit("r/issue-5", "mine.txt");
    s.remove("r/issue-5");
    await s.create(5);
    await s.git("r/main", "push", "-q", "origin", "feat/5-a");
    await s.tidy(5);
  },
  "folder-gone-of-one-name": async (s) => {
    await plain(s);
    // Another of the same folder name: the records of the review worktree have another name than its folder.
    s.folder("elsewhere");
    await s.git("r/main", "worktree", "add", "-q", "--detach", `${ROOT}/elsewhere/review-r-5`);
    await s.create(5);
    s.remove(WT5);
    await s.tidy(5);
  },
  "submodule-clean": async (s) => {
    await withSubmodules(s);
    await s.tidy(5, { check: true });
    await s.tidy(5);
  },
  "submodule-files": async (s) => {
    await withSubmodules(s);
    s.write(`${SUB}/new.txt`);
    let last = await s.tidy(5);
    // A changed file, a renamed one, an ignored one, and those of the submodule inside it.
    s.write(`${SUB}/f.txt`, "changed\n");
    await s.git(SUB, "mv", ".gitmodules", "moved");
    s.write(`${SUB}/deep/.env.local`);
    s.write(`${SUB}/deep/メモ.txt`);
    last = await s.tidy(5, { agreed: last.token });
    // On another commit than its superproject says, one that is pushed.
    await s.git(SUB, "stash", "-q", "--include-untracked");
    await s.git(SUB, "stash", "drop", "-q");
    await s.git(`${SUB}/deep`, "clean", "-fdxq");
    await s.git(SUB, "checkout", "-q", "--detach", "origin/main");
    last = await s.tidy(5, { agreed: last.token });
    // Its superproject's own changes still keep it.
    s.write(`${WT5}/f.txt`, "changed\n");
    await s.tidy(5, { agreed: last.token });
    await s.git(WT5, "checkout", "-q", "--", "f.txt");
    await s.tidy(5, { agreed: last.token });
  },
  "submodule-not-checked-out": async (s) => {
    await withSubmodules(s, false);
    s.folder(`${SUB}/empty`);
    await s.tidy(5, { check: true });
    s.write(`${SUB}/mine.txt`);
    s.write(`${SUB}/in/side/a.txt`);
    let last = await s.tidy(5);
    s.write(`${SUB}/in/side/b.txt`);
    last = await s.tidy(5, { agreed: last.token });
    for (const f of ["mine.txt", "in", "empty"]) s.remove(`${SUB}/${f}`);
    // The one inside it is not checked out.
    await s.git(WT5, "submodule", "--quiet", "update", "--init");
    s.write(`${SUB}/deep/out/a.txt`);
    last = await s.tidy(5);
    s.write(`${SUB}/deep/out/b.txt`);
    last = await s.tidy(5, { agreed: last.token });
    await s.tidy(5, { agreed: last.token });
  },
  "submodule-commits": async (s) => {
    await withSubmodules(s);
    const pinned = await s.rev(SUB, "HEAD");
    await s.git(`${SUB}/deep`, "commit", "-q", "--allow-empty", "-m", "mine");
    await s.tidy(5);
    await s.git(`${SUB}/deep`, "push", "-q", "origin", "HEAD:refs/heads/mine");
    await s.git(SUB, "submodule", "--quiet", "update");
    // On a branch, in the stash, on its HEAD, in a worktree of its own.
    await s.git(SUB, "checkout", "-q", "-b", "mine");
    await s.git(SUB, "commit", "-q", "--allow-empty", "-m", "mine");
    await s.git(SUB, "checkout", "-q", "--detach", pinned);
    await s.tidy(5);
    await s.git(SUB, "branch", "-q", "-D", "mine");
    s.write(`${SUB}/f.txt`, "changed\n");
    await s.git(SUB, "stash", "-q");
    await s.tidy(5);
    await s.git(SUB, "stash", "drop", "-q");
    await s.git(SUB, "worktree", "add", "-q", "--detach", `${ROOT}/linked`);
    await s.git("linked", "commit", "-q", "--allow-empty", "-m", "linked");
    await s.tidy(5);
    await s.git(SUB, "worktree", "remove", `${ROOT}/linked`);
    await s.git(SUB, "commit", "-q", "--allow-empty", "-m", "mine");
    await s.tidy(5);
    // Its folder removed by hand: git still has the commit, until the worktree is removed.
    s.remove(WT5);
    await s.tidy(5);
    await s.create(5);
  },
  "submodule-gone-from-the-branch": async (s) => {
    // The git folder of a submodule that is not checked out any more holds its commits.
    await withSubmodules(s);
    await s.git(SUB, "checkout", "-q", "-b", "mine");
    await s.git(SUB, "commit", "-q", "--allow-empty", "-m", "mine");
    await s.git(SUB, "checkout", "-q", "--detach", "HEAD~1");
    await s.git(WT5, "submodule", "--quiet", "deinit", "-f", "--all");
    await s.tidy(5);
    await s.git(WT5, "submodule", "--quiet", "update", "--init");
    await s.git(SUB, "branch", "-q", "-D", "mine");
    await s.git(WT5, "submodule", "--quiet", "deinit", "-f", "--all");
    await s.tidy(5);
  },
  "submodule-shallow": async (s) => {
    await withSubmodules(s, ["--depth", "1"]);
    s.has = false;
    await s.tidy(5);
    s.has = execError({ stderr: "gh: Something went wrong (HTTP 502)\n" });
    await s.tidy(5);
    s.has = undefined;
    // No branch of its remote reaches its commit: GitHub has it.
    await s.tidy(5);
  },
  "submodule-own-git-folder": async (s) => {
    // Cloned by hand, its git folder is in itself; one with no origin on GitHub.
    await withSubmodules(s, false);
    await s.git(WT5, "clone", "-q", `https://github.com/o/sub.git`, "libs/sub");
    await s.git(SUB, "remote", "remove", "origin");
    await s.tidy(5);
    await s.git(SUB, "remote", "add", "origin", `https://github.com/o/sub.git`);
    await s.git(SUB, "fetch", "-q", "origin");
    const last = await s.tidy(5);
    await s.tidy(5, { agreed: last.token });
  },
  "submodule-broken": async (s) => {
    await withSubmodules(s);
    s.write("r/main/.git/worktrees/review-r-5/modules/libs/sub/HEAD", "nothing\n");
    await s.tidy(5);
  },
  "submodule-names": async (s) => {
    // A name git writes quoted.
    const at = 'libs/日本 "語"\\';
    await withSubmodules(s, false, at);
    s.write(`${WT5}/${at}/mine.txt`);
    const last = await s.tidy(5);
    s.remove(`${WT5}/${at}/mine.txt`);
    await s.git(WT5, "submodule", "--quiet", "update", "--init", "--recursive");
    s.write(`${WT5}/${at}/new.txt`);
    const next = await s.tidy(5, { agreed: last.token });
    await s.tidy(5, { agreed: next.token });
  },
};

async function record(name: string, play: (s: Stage) => Promise<unknown>): Promise<string> {
  const root = fs.mkdtempSync(path.join(fs.realpathSync(os.tmpdir()), "github-review-"));
  const daemon = await loadDaemon("github-review", `worktrees-${name}`);
  const s = new Stage(root, daemon);
  try {
    await play(s);
    return `${format({ scene: name, steps: s.steps })}\n`;
  } catch (e) {
    const last = s.steps.findLast((x) => "call" in x);
    throw new Error(`${name}: ${e instanceof Error ? e.message : String(e)}\nafter ${JSON.stringify({ ...last, gh: undefined })}`, { cause: e });
  } finally {
    await daemon.stop();
    fs.rmSync(root, { recursive: true, force: true });
  }
}

const check = process.argv.includes("--check");
const named = process.argv.slice(2).filter((a) => !a.startsWith("--"));
const chosen = Object.entries(scenes).filter(([name]) => named.length === 0 || named.includes(name));
if (!check) fs.mkdirSync(DIR, { recursive: true });
await Promise.all(
  chosen.map(async ([name, play]) => {
    const [file, text] = [path.join(DIR, `${name}.json`), await record(name, play)];
    if (!check) fs.writeFileSync(file, text);
    else if (!fs.existsSync(file) || fs.readFileSync(file, "utf8") !== text) {
      console.error(`${name}.json is not what is recorded now`);
      process.exitCode = 1;
    }
  }),
);
console.log(`${chosen.length} scenes`);
