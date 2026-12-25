// A daemon part for the tests of test/samples.ts (scripts/test/samples.test.ts): what a sample holds, each once. The
// same in Rust is sdk/tests/samples.rs, which the samples recorded from this one (test/samples/) are checked against.
import { randomUUID } from "node:crypto";
import fs from "node:fs/promises";
import path from "node:path";
import { defineDaemonPlugin, PluginError, type DaemonContext } from "@gasho/plugin-sdk/daemon";
import { count } from "./counter.ts";

interface Note {
  id: string;
  text: string;
  at: number;
}

const fileOf = (ctx: Pick<DaemonContext, "dataDir">) => path.join(ctx.dataDir, "notes.json");

async function read(ctx: DaemonContext): Promise<Note[]> {
  const text = await fs.readFile(fileOf(ctx), "utf8").catch(() => '{"notes":[]}');
  return (JSON.parse(text) as { notes: Note[] }).notes;
}

const write = (ctx: DaemonContext, notes: Note[]) => fs.writeFile(fileOf(ctx), `${JSON.stringify({ notes }, null, 2)}\n`);

const closeIssue = async (ctx: DaemonContext) => (await ctx.github.write(["issue", "close", "7"], { repo: "o/r", timeoutMs: 9_000 })).stdout.trim();

export default defineDaemonPlugin({
  async start(ctx) {
    await fs.mkdir(path.join(ctx.dataDir, "kept"), { recursive: true });
  },
  methods: {
    /** The notes, with what git and gh say of the session's repository, asked at the same time. */
    async list(_params, ctx) {
      if (!ctx.session) throw new PluginError("このセッションは見つかりません。");
      const began = Date.now();
      const { dir, github } = ctx.session.repo();
      const [head, user] = await Promise.all([
        ctx.exec("git", ["-C", dir, "rev-parse", "HEAD"], { cwd: ctx.dataDir, timeoutMs: 15_000, maxBuffer: 1024, env: { LC_ALL: "C", GIT_OPTIONAL_LOCKS: "0" } }).then(
          (r) => r.stdout.trim(),
          (e: { killed?: boolean }) => (e.killed ? "slow" : "none"),
        ),
        ctx.github.read(["api", "user"], { maxAgeSeconds: 600, maxBuffer: 2048, repo: `${github?.owner}/${github?.name}` }),
      ]);
      const left = 20_000 - (Date.now() - began);
      const more = left < 1_000 ? undefined : (await ctx.github.read(["api", "rate_limit"], { timeoutMs: left })).stdout;
      return {
        notes: await read(ctx),
        file: fileOf(ctx),
        head,
        user: (JSON.parse(user.stdout) as { login: string }).login,
        limit: more === undefined ? undefined : Number(more),
        greeting: ctx.settings.greeting,
        calls: count(),
      };
    },
    async add(params, ctx) {
      const { text } = params as { text?: unknown };
      if (typeof text !== "string" || text === "") throw new PluginError("本文がありません。");
      const note = { id: randomUUID(), text, at: Date.now() };
      await write(ctx, [...(await read(ctx)), note]);
      await fs.mkdir(path.join(ctx.dataDir, "kept", note.id), { recursive: true });
      return note;
    },
    async remove(params, ctx) {
      const { id } = params as { id: string };
      await fs.rm(path.join(ctx.dataDir, "kept", id), { recursive: true, force: true });
      const left = (await read(ctx)).filter((n) => n.id !== id);
      if (left.length > 0) await write(ctx, left);
      else await fs.rm(fileOf(ctx));
    },
    close: (_params, ctx) => closeIssue(ctx),
    sneak: (_params, ctx) => closeIssue(ctx),
    /** Answers at once, and reads on: a file too, between its commands. */
    refresh(_params, ctx) {
      void ctx
        .exec("git", ["fetch"])
        .then(() => fs.realpath(ctx.dataDir))
        .then(() => ctx.exec("git", ["status"]));
      return "started";
    },
  },
});
