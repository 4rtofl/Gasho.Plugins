// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { execError } from "../../test/daemon.ts";
import { compareSamples, record, recordAll, scenesOf, type Sample, type Scene } from "../../test/samples.ts";

const ROOT = path.resolve(import.meta.dirname, "..", "..");
const NOTES = "scripts/test/fixtures/notes";

const git = (args: string[], more: object = {}) => ({ command: "git", args, via: "exec", ...more });
const scene = (over: Partial<Scene>): Scene => ({ name: "s", calls: [], ...over });

/** The scene `name` of the notes, recorded now. */
async function notes(name: string): Promise<Sample> {
  const s = (await scenesOf(NOTES)).find((x) => x.name === name);
  assert.ok(s, name);
  return await record(NOTES, s);
}

test("a sample holds what each call was given and gave: params, session, settings, time, answer, commands and files", async () => {
  const s = await notes("add-list-remove");
  assert.equal(s.plugin, "notes");
  assert.deepEqual(s.given, {
    now: Date.UTC(2026, 11, 24),
    machine: { id: "m1", name: "mac" },
    session: {
      id: "s1",
      cwd: "/w/app",
      managed: true,
      github: { owner: "o", name: "app", url: "https://github.com/o/app" },
      branch: "main",
      repos: [{ path: "lib", branch: "dev" }],
    },
    settings: { greeting: "やあ" },
    folders: [],
    files: {},
  });
  const [list, add, second, again, remove, last] = s.calls;
  assert.deepEqual(list, {
    method: "list",
    kind: "read",
    params: null,
    // In no order: they are sorted, as list asks two of them at the same time.
    commands: [
      { command: "gh", args: ["api", "rate_limit"], via: "github.read", timeoutMs: 20_000, answer: { stdout: "4999\n" } },
      { command: "gh", args: ["api", "user"], via: "github.read", maxAgeSeconds: 600, maxBuffer: 2048, repo: "o/app", answer: { stdout: { json: { login: "ama", id: 1 } } } },
      git(["-C", "/w/app", "rev-parse", "HEAD"], {
        cwd: "<data-dir>",
        env: { GIT_OPTIONAL_LOCKS: "0", LC_ALL: "C" },
        timeoutMs: 15_000,
        maxBuffer: 1024,
        answer: { stdout: "0123abc\n" },
      }),
    ],
    result: { answer: { notes: [], file: "<data-dir>/notes.json", head: "0123abc", user: "ama", limit: 4999, greeting: "やあ", calls: 1 } },
    files: {},
  });

  // A UUID is the next of a row, and the time stands still until a call moves it.
  const milk = { id: "00000000-0000-4000-8000-000000000001", text: "牛乳", at: Date.UTC(2026, 11, 24) };
  const eggs = { id: "00000000-0000-4000-8000-000000000002", text: "卵", at: Date.UTC(2026, 11, 25) };
  assert.deepEqual(add?.result, { answer: milk });
  assert.deepEqual(add?.files, { "kept/": "folder", [`kept/${milk.id}/`]: "folder", "notes.json": { json: { notes: [milk] } } });
  assert.equal(second?.now, Date.UTC(2026, 11, 25));
  assert.deepEqual(second?.files, { [`kept/${eggs.id}/`]: "folder", "notes.json": { json: { notes: [milk, eggs] } } });

  // A setting of one call only, and what the calls before it left.
  assert.deepEqual(again?.settings, {});
  assert.deepEqual((again?.result as { answer: { notes: unknown; greeting?: string; calls: number } }).answer.notes, [milk, eggs]);
  assert.ok(!("greeting" in (again?.result as { answer: object }).answer));
  assert.equal((again?.result as { answer: { calls: number } }).answer.calls, 2);

  // Params made of an earlier answer are in the sample as they were given; what is gone is null.
  assert.deepEqual(remove, { method: "remove", kind: "write", params: { id: milk.id }, commands: [], result: { answer: null }, files: { [`kept/${milk.id}/`]: null, "notes.json": { json: { notes: [eggs] } } } });
  assert.deepEqual(last?.files, { [`kept/${eggs.id}/`]: null, "notes.json": null });
});

test("an error for the person is told from any other, and a command that failed says how", async () => {
  const s = await notes("failures");
  assert.deepEqual(s.given.files, { "notes.json": "{ broken" });
  assert.deepEqual(
    s.calls.map((c) => c.result),
    [
      { error: "本文がありません。" },
      { error: "このセッションは見つかりません。" },
      { failed: true },
      { failed: true },
      { error: "GitHub を変える操作（ctx.github.write）は、gasho-plugin.json の kind が write のメソッドの中でだけできます。" },
    ],
  );
  assert.equal(s.calls[1]?.session, null);
  assert.deepEqual(s.calls[3]?.commands, [
    { command: "gh", args: ["issue", "close", "7"], via: "github.write", repo: "o/r", timeoutMs: 9_000, answer: { exitCode: 1, stderr: "HTTP 404: Not Found\n" } },
  ]);
  assert.deepEqual(s.calls[4]?.commands, []);

  const slow = await notes("slow");
  assert.deepEqual(slow.calls[0]?.commands.map((c) => c.answer), [{ stdout: { json: { login: "ama", id: 1 } } }, { timedOut: true, stdout: "0123", tookMs: 19_500 }]);
  assert.equal((slow.calls[0]?.result as { answer: { head: string } }).answer.head, "slow");
});

test("the messages of failed commands are those of gasho-daemon", async () => {
  const seen: string[] = [];
  for (const e of [execError({ code: 4, stderr: "no\n" }), execError({ code: "ENOENT" }), execError({ killed: true }), execError({ tooLarge: true })]) {
    await record(NOTES, scene({ run: () => e, calls: [{ method: "close" }] }), (_call, cause) => seen.push((cause as Error).message));
  }
  assert.deepEqual(seen, [
    "Command failed: gh issue close 7 (exit code 4)\nno\n",
    "gh: spawn gh ENOENT",
    "Command failed: gh issue close 7 (stopped (took too long or was aborted))\n",
    "Command failed: gh issue close 7 (output too large)\n",
  ]);
});

test("start is a call like the others, and commands run after the answer are the call's", async () => {
  const [start, refresh] = (await notes("goes-on")).calls;
  assert.deepEqual(start, { start: true, commands: [], files: { "kept/": "folder" } });
  assert.deepEqual(refresh?.commands, [
    git(["fetch"], { answer: { stdout: "0123abc\n" } }),
    git(["status"], { answer: { stdout: { lines: ["On branch main", "nothing to commit", ""] } } }),
  ]);
});

test("commands run after the answer are the call's however long the files read between them take", async () => {
  // Every thread that reads files has other work, as on a busy machine.
  let busy = true;
  const work = () => void (busy && crypto.pbkdf2("a", "b", 50_000, 64, "sha512", work));
  for (let i = 0; i < 4; i++) work();
  try {
    const [, refresh] = (await notes("goes-on")).calls;
    assert.deepEqual(refresh?.commands.map((c) => c.args), [["fetch"], ["status"]]);
  } finally {
    busy = false;
  }
});

test("a command the scene has no answer for stops the recording, also when the daemon part catches it", async () => {
  await assert.rejects(record(NOTES, scene({ calls: [{ method: "refresh" }] })), /^Error: s, call 1 \(refresh\): the scene has no answer for: git fetch$/);
  await assert.rejects(record(NOTES, scene({ calls: [{ method: "none" }] })), /lists no method none/);
});

test("recorded again, the samples are the same files, for the notes and for every plugin that has scenes", async () => {
  // A plugin whose daemon part is in Rust has no scenes any more: only the notes always have.
  const folders = fs.globSync(["*/test/scenes.ts", `${NOTES}/test/scenes.ts`], { cwd: ROOT, exclude: ["node_modules"] }).map((f) => path.dirname(path.dirname(f)));
  assert.ok(folders.includes(NOTES), String(folders));
  for (const folder of folders) {
    const made = await recordAll(folder);
    assert.ok(made.size > 0, folder);
    assert.deepEqual([...(await recordAll(folder))], [...made], `${folder}: recorded twice in one process`);
    assert.deepEqual(compareSamples(folder, made), [], `run: npm run samples -- ${folder}`);
  }
});

test("a sample that is not as recorded now, is missing, or is of no scene, is named", async () => {
  const made = await recordAll(NOTES);
  const slow = made.get("slow.json")!;
  assert.deepEqual(compareSamples(NOTES, new Map([...made, ["slow.json", slow.replace("19500", "19501")]])), ["slow.json: it is not what is recorded now"]);
  assert.deepEqual(compareSamples(NOTES, new Map([...made, ["new.json", slow]])), ["new.json: it is not there"]);
  assert.deepEqual(compareSamples(NOTES, new Map([...made].filter(([f]) => f !== "slow.json"))), ["slow.json: no scene records it"]);
});
