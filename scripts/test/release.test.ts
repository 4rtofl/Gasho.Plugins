// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import url from "node:url";
import { report } from "../check.ts";
import { buildComponents } from "../component.ts";
import { checkManifest } from "../manifest.ts";
import {
  annotation,
  checkBuilt,
  checkPlugins,
  entryOf,
  fileOf,
  pack,
  readGenres,
  readGitlink,
  readPlugins,
  release,
  releaseOf,
  REPO,
  sameCatalog,
  unreleasedWarning,
  type Catalog,
  type CatalogEntry,
  type CheckedManifest,
  type Manifest,
} from "../release.ts";

const manifest: CheckedManifest = { id: "hello", name: "Hello", version: "1.2.0", genre: "devtools", api: "1.1", permissions: ["session.input"], daemon: { js: "daemon.js" } };
const genres = [
  { id: "integration", name: "連携", description: "ほかのサービスとつなぐ" },
  { id: "devtools", name: "開発ツール", description: "開発の道具" },
];

/**
 * A repository of plugins in a temporary folder: package.json, genres.json, and a gasho-plugin.json and a package.json
 * with a typecheck script per folder.
 */
function repo(plugins: Record<string, object>, opts: { workspaces?: string[]; genres?: unknown } = {}): string {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "gasho-plugins-"));
  fs.writeFileSync(path.join(root, "package.json"), JSON.stringify({ workspaces: opts.workspaces ?? Object.keys(plugins) }));
  fs.writeFileSync(path.join(root, "genres.json"), JSON.stringify(opts.genres ?? genres));
  for (const [folder, m] of Object.entries(plugins)) {
    fs.mkdirSync(path.join(root, folder));
    fs.writeFileSync(path.join(root, folder, "gasho-plugin.json"), JSON.stringify(m));
    fs.writeFileSync(path.join(root, folder, "package.json"), JSON.stringify({ scripts: { typecheck: "tsc -p tsconfig.json" } }));
  }
  return root;
}

const problems = (root: string) => checkPlugins(root).problems.map((p) => `${p.file}: ${p.message}`);

test("a plugin's release, file and catalog entry are named after its version, with its genre", () => {
  assert.equal(releaseOf(manifest), "hello-v1.2.0");
  assert.equal(fileOf(manifest), "hello-1.2.0.tgz");
  assert.deepEqual(entryOf(manifest, { sha256: "ab".repeat(32), size: 10 }), {
    id: "hello",
    name: "Hello",
    version: "1.2.0",
    genre: "devtools",
    api: "1.1",
    permissions: ["session.input"],
    daemon: true,
    release: "hello-v1.2.0",
    file: "hello-1.2.0.tgz",
    sha256: "ab".repeat(32),
    size: 10,
  });
  assert.equal(entryOf({ ...manifest, daemon: undefined, permissions: undefined }, { sha256: "", size: 1 }).daemon, false);
});

test("the catalog is uploaded again only when its genres or plugins change", () => {
  const plugins = [entryOf(manifest, { sha256: "ab".repeat(32), size: 10 })];
  const a = { repo: "o/p", updatedAt: "2026-11-14T00:00:00Z", genres: [{ id: "devtools", name: "開発ツール" }], plugins };
  assert.equal(sameCatalog(undefined, a), false);
  assert.equal(sameCatalog(a, { ...a, updatedAt: "2026-11-15T00:00:00Z" }), true);
  assert.equal(sameCatalog(a, { ...a, plugins: [{ ...plugins[0]!, version: "1.3.0" }] }), false);
  assert.equal(sameCatalog(a, { ...a, genres: [{ id: "devtools", name: "道具" }] }), false);
  // A catalog made before genres had none.
  const { genres: _, ...old } = a;
  assert.equal(sameCatalog(old as typeof a, a), false);
});

test("genres.json lists genres with an id of the right form, a name and a description, each id once", () => {
  assert.deepEqual(readGenres(repo({})), genres);
  assert.throws(() => readGenres(repo({}, { genres: [] })), /in an array/);
  assert.throws(() => readGenres(repo({}, { genres: { devtools: "開発ツール" } })), /in an array/);
  assert.throws(() => readGenres(repo({}, { genres: [{ ...genres[0], id: "Dev Tools" }] })), /genre 1 \(Dev Tools\): id must be/);
  assert.throws(() => readGenres(repo({}, { genres: [genres[0], genres[0]] })), /genre 2 \(integration\): the id is there twice/);
  assert.throws(() => readGenres(repo({}, { genres: [{ ...genres[0], name: "" }] })), /name must be 1-40 characters/);
  assert.throws(() => readGenres(repo({}, { genres: [{ ...genres[0], description: undefined }] })), /give a description/);
});

test("the plugins are the workspaces with a gasho-plugin.json named after them, each naming a genre of genres.json", () => {
  const root = repo({ hello: manifest }, { workspaces: ["hello", "tools"] });
  assert.deepEqual(readPlugins(root), [{ folder: "hello", manifest }]);
  const write = (m: object) => fs.writeFileSync(path.join(root, "hello", "gasho-plugin.json"), JSON.stringify(m));
  write({ ...manifest, id: "other" });
  assert.throws(() => readPlugins(root), /hello\/gasho-plugin\.json: its id \(other\) is not the folder's name/);
  write({ ...manifest, version: "1.2" });
  assert.throws(() => readPlugins(root), /not like 1\.2\.0/);
  write({ ...manifest, genre: undefined });
  assert.throws(() => readPlugins(root), /it names no genre: give "genre", one of genres\.json \(integration, devtools\)/);
  write({ ...manifest, genre: "tools" });
  assert.throws(() => readPlugins(root), /genre "tools" is not in genres\.json \(integration, devtools\)/);
  write({ ...manifest, genre: ["devtools"] });
  assert.throws(() => readPlugins(root), /genre \["devtools"\] is not in genres\.json/);
});

test("a plugin inside another folder is a sample: it is checked as the others are, and never released", () => {
  const root = repo({ hello: manifest });
  const folder = "sdk/sample";
  const write = (m: object) => fs.writeFileSync(path.join(root, folder, "gasho-plugin.json"), JSON.stringify(m));
  fs.mkdirSync(path.join(root, folder), { recursive: true });
  fs.writeFileSync(path.join(root, "package.json"), JSON.stringify({ workspaces: ["hello", folder] }));
  fs.writeFileSync(path.join(root, folder, "package.json"), JSON.stringify({ scripts: { typecheck: "tsc" } }));
  const sample = { ...manifest, id: "sample" };
  write(sample);
  assert.deepEqual(checkPlugins(root), { plugins: [{ folder: "hello", manifest }], samples: [{ folder, manifest: sample }], problems: [] });
  assert.deepEqual(readPlugins(root), [{ folder: "hello", manifest }]);
  write({ ...sample, id: "other", version: "1" });
  assert.deepEqual(problems(root), [`${folder}/gasho-plugin.json: its id (other) is not the folder's name`, `${folder}/gasho-plugin.json: version 1 is not like 1.2.0`]);
});

test("checkPlugins names every problem, a plugin folder left out of the workspaces, and a broken genres.json", () => {
  const { genre: _, ...noGenre } = manifest;
  const root = repo({ hello: { ...noGenre, version: "x" }, ok: { ...manifest, id: "ok" }, stray: { ...manifest, id: "stray" } }, { workspaces: ["hello", "ok"] });
  fs.mkdirSync(path.join(root, "broken"));
  fs.writeFileSync(path.join(root, "broken", "gasho-plugin.json"), "{");
  const pkg = JSON.parse(fs.readFileSync(path.join(root, "package.json"), "utf8")) as { workspaces: string[] };
  fs.writeFileSync(path.join(root, "package.json"), JSON.stringify({ workspaces: [...pkg.workspaces, "broken"] }));
  assert.deepEqual(
    checkPlugins(root).plugins.map((p) => p.folder),
    ["ok"],
  );
  const found = problems(root);
  assert.equal(found.length, 4);
  assert.equal(found[0], "hello/gasho-plugin.json: version x is not like 1.2.0");
  assert.equal(found[1], 'hello/gasho-plugin.json: it names no genre: give "genre", one of genres.json (integration, devtools)');
  assert.match(found[2] ?? "", /^broken\/gasho-plugin\.json: it is not JSON \(/);
  assert.equal(found[3], "stray/gasho-plugin.json: stray is not in the workspaces of package.json, so it is neither built nor released");
  fs.writeFileSync(path.join(root, "genres.json"), "[]");
  assert.deepEqual(problems(root), ["genres.json: list the genres in an array"]);
});

test("in GitHub Actions, each problem is an error annotation on its file", () => {
  const found = [{ file: "hello/gasho-plugin.json", message: 'genre "tools" is not in genres.json (integration, devtools)\n100%' }];
  assert.deepEqual(report(found, false), ['hello/gasho-plugin.json: genre "tools" is not in genres.json (integration, devtools)\n100%']);
  assert.deepEqual(report(found, true), ['::error file=hello/gasho-plugin.json,title=gasho-plugin.json::genre "tools" is not in genres.json (integration, devtools)%0A100%25']);
  assert.equal(annotation("warning", { file: "a,b/package.json", message: "x" }), "::warning file=a%2Cb/package.json,title=package.json::x");
});

test("checkManifest refuses what a Gasho server refuses", () => {
  const web = { id: "hello", name: "Hello", version: "1.2.0", api: "1.6", web: { js: "web.js" } };
  const wrong = (m: object) => checkManifest({ ...web, ...m });
  assert.deepEqual(wrong({}), []);
  assert.deepEqual(wrong({ name: "n".repeat(41) }), ["name must be 1-40 characters"]);
  assert.deepEqual(wrong({ description: "d".repeat(301) }), ["description must be up to 300 characters"]);
  assert.deepEqual(wrong({ api: "1" }), ['api "1" is not like 1.0']);
  assert.deepEqual(wrong({ api: "2.0" }), ["web is of the plugin API 1: with it, api must be 1.N"]);
  assert.deepEqual(wrong({ permissions: ["session.read"] }), ["permissions can name only session.input, session.launch, session.remove, worktree.remove, session.notification, terminal"]);
  // The terminal: from the plugin API 1.22.
  assert.deepEqual(wrong({ api: "1.22", permissions: ["terminal"] }), []);
  assert.deepEqual(wrong({ api: "1.21", permissions: ["terminal"] }), ["permissions' terminal needs api 1.22 or later"]);
  assert.deepEqual(wrong({ web: undefined }), ["give web, daemon, theme or wasm (or several)"]);
  assert.deepEqual(wrong({ web: { js: "../web.js" } }), ["web.js must name a file inside the plugin's folder"]);
  assert.deepEqual(wrong({ methods: { list: { kind: "read" } } }), ["methods needs daemon, wasm.daemon or wasm.hub"]);
  assert.deepEqual(wrong({ daemon: { js: "daemon.js" }, methods: { list: { kind: "read", timeoutSeconds: 180 }, "2x": { kind: "read" }, get: { kind: "get" } } }), [
    "methods.list.timeoutSeconds must be a number of seconds up to 120",
    "methods has a name that is not right (2x)",
    "methods.get.kind must be read or write",
  ]);
  assert.deepEqual(wrong({ settings: { mode: { type: "boolean", label: "Mode", scope: "page" } } }), ["settings.mode.scope must be browser or server"]);
  assert.deepEqual(wrong({ settings: { mode: { type: "select", label: "Mode", scope: "server", options: [{ value: "a", label: "A" }], default: "b" } } }), [
    "settings.mode.default must be one of the options",
  ]);
  // A theme: from the plugin API 1.6, with names the SDK knows, each value staying in its declaration.
  const theme = { ...web, web: undefined, theme: { background: "#000" } };
  assert.deepEqual(checkManifest(theme), []);
  assert.deepEqual(checkManifest({ ...theme, api: "1.5" }), ["theme needs api 1.6 or later"]);
  assert.deepEqual(checkManifest({ ...theme, theme: { backdrop: "#000" } }), ["theme has no name backdrop"]);
  assert.deepEqual(checkManifest({ ...theme, theme: { background: "#000; color: red" } }), ["theme.background must be a value of up to 64 characters without ; { }"]);
  // In dist/, the files it names are there.
  assert.deepEqual(checkManifest({ ...web, web: { js: "web.js", css: "web.css" } }, { files: new Set(["gasho-plugin.json", "web.js"]) }), [
    "web.css names web.css, which is not there: run npm run build first",
  ]);
});

test("a plugin with sources has a typecheck script, so that npm run typecheck checks its types; a theme needs none", () => {
  const theme = { id: "dark", name: "Dark", version: "1.0.0", genre: "devtools", api: "1.6", theme: { background: "#000" } };
  const root = repo({ hello: manifest, dark: theme });
  fs.rmSync(path.join(root, "hello", "package.json"));
  fs.writeFileSync(path.join(root, "dark", "package.json"), JSON.stringify({ scripts: { build: "gasho-plugin build" } }));
  assert.deepEqual(problems(root), ['hello/package.json: it has no "typecheck" script, so npm run typecheck does not check the types of hello']);
});

test("every plugin of this repository names a genre of genres.json", () => {
  const root = path.resolve(import.meta.dirname, "..", "..");
  assert.deepEqual(checkPlugins(root).problems, []);
});

const sha = (data: Buffer) => createHash("sha256").update(data).digest("hex");
const run = (cmd: string, args: string[], cwd?: string) =>
  execFileSync(cmd, args, { cwd, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], env: { ...process.env, GIT_CONFIG_GLOBAL: os.devNull, GIT_CONFIG_NOSYSTEM: "1" } });

/** Writes files, by their path from `root`. */
function write(root: string, files: Record<string, string>): void {
  for (const [file, text] of Object.entries(files)) {
    fs.mkdirSync(path.dirname(path.join(root, file)), { recursive: true });
    fs.writeFileSync(path.join(root, file), text);
  }
}

/** Commits every file of `root` but dist/, and tags the commit with `tags`; the first time, makes it a git repository. */
function commit(root: string, ...tags: string[]): void {
  if (!fs.existsSync(path.join(root, ".git"))) {
    fs.writeFileSync(path.join(root, ".gitignore"), "dist/\n");
    run("git", ["init", "-q", "-b", "main"], root);
  }
  run("git", ["add", "-A"], root);
  run("git", ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", "commit", "-q", "--allow-empty", "-m", "change"], root);
  for (const tag of tags) run("git", ["tag", tag], root);
}

/** What `npm run build` would write into `folder`/dist: its gasho-plugin.json and the files it names. */
function build(root: string, folder: string): void {
  const m = JSON.parse(fs.readFileSync(path.join(root, folder, "gasho-plugin.json"), "utf8")) as Manifest;
  const files = Object.fromEntries([m.web?.js, m.web?.css, m.daemon?.js].flatMap((f) => (f ? [[`${folder}/dist/${f}`, `/* ${folder} */\n`]] : [])));
  write(root, { ...files, [`${folder}/dist/gasho-plugin.json`]: JSON.stringify(m) });
}

/** A released file: the tgz of `files`. */
function tgz(files: Record<string, string>): Buffer {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "gasho-plugins-"));
  write(dir, files);
  const out = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "gasho-plugins-")), "file.tgz");
  run("tar", ["-czf", out, "-C", dir, "."]);
  return fs.readFileSync(out);
}

/** The files in a tgz, sorted. */
function tgzFiles(data: Buffer): string[] {
  const file = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "gasho-plugins-")), "file.tgz");
  fs.writeFileSync(file, data);
  return run("tar", ["-tzf", file]).split("\n").filter((f) => f && !f.endsWith("/")).map((f) => f.replace(/^\.\//, "")).sort();
}

interface FakeRelease {
  id: number;
  tag: string;
  draft: boolean;
  assets: { id: number; name: string; data: Buffer }[];
}

/** gh on the repository o/p, which has `releases`: it reads and changes them as GitHub does. */
function github(releases: { tag: string; draft?: boolean; files?: Record<string, Buffer | string> }[]) {
  let ids = 1;
  const state: FakeRelease[] = releases.map((r) => ({
    id: ids++,
    tag: r.tag,
    draft: r.draft ?? false,
    assets: Object.entries(r.files ?? {}).map(([name, data]) => ({ id: ids++, name, data: Buffer.from(data) })),
  }));
  const calls: string[][] = [];
  const published = (tag: string | undefined) => state.find((r) => r.tag === tag && !r.draft);
  const asApi = (r: FakeRelease) => ({ id: r.id, tag_name: r.tag, draft: r.draft, assets: r.assets.map(({ id, name }) => ({ id, name })) });
  const add = (r: FakeRelease | undefined, file: string) => {
    const name = path.basename(file);
    assert.ok(r, `no release for ${name}`);
    if (r.assets.some((a) => a.name === name)) throw new Error(`asset ${name} already exists`);
    r.assets.push({ id: ids++, name, data: fs.readFileSync(file) });
  };
  const gh = (args: string[]): string => {
    calls.push(args);
    const arg = (name: string) => args[args.indexOf(name) + 1] ?? "";
    if (args[0] === "api") {
      const method = args[1] === "-X" ? (args[2] ?? "") : "GET";
      const url = (method === "GET" ? args[1] : args[3]) ?? "";
      if (url === "repos/o/p/releases?per_page=100") return JSON.stringify([state.map(asApi)]);
      const tag = /^repos\/o\/p\/releases\/tags\/(.+)$/.exec(url)?.[1];
      const r = published(tag);
      if (r) return JSON.stringify(asApi(r));
      const id = Number(/\/(\d+)$/.exec(url)?.[1]);
      if (url.includes("/assets/")) {
        const of = state.find((x) => x.assets.some((a) => a.id === id));
        assert.ok(of, `no asset ${id}`);
        if (method === "DELETE") of.assets = of.assets.filter((a) => a.id !== id);
        else for (const a of of.assets) if (a.id === id) a.name = arg("-f").replace(/^name=/, "");
        return "";
      }
      if (method === "DELETE" && state.some((x) => x.id === id)) {
        state.splice(state.findIndex((x) => x.id === id), 1);
        return "";
      }
    }
    if (args[0] === "release") {
      assert.deepEqual(args.slice(-2), ["--repo", "o/p"]);
      const tag = args[2];
      if (args[1] === "download") {
        const a = published(tag)?.assets.find((x) => x.name === arg("--pattern"));
        if (!a) throw new Error("no assets match the file pattern");
        fs.writeFileSync(path.join(arg("--dir"), a.name), a.data);
        return "";
      }
      if (args[1] === "create") {
        if (published(tag)) throw new Error("a release with the same tag name already exists");
        const made: FakeRelease = { id: ids++, tag: tag ?? "", draft: false, assets: [] };
        state.push(made);
        if (args[3] && !args[3].startsWith("--")) add(made, args[3]);
        return "";
      }
      if (args[1] === "upload") {
        add(published(tag), args[3] ?? "");
        return "";
      }
    }
    throw new Error(`gh ${args.join(" ")}: not known`);
  };
  return {
    gh,
    /** The gh commands, without --repo o/p, with "<tmp>" for the temporary folder of release(). */
    commands: () => calls.map((args) => (args[0] === "release" ? args.slice(0, -2) : args).map((a) => a.replace(/^.*\/gasho-plugins-release-[^/]+/, "<tmp>"))),
    file: (tag: string, name: string) => published(tag)?.assets.find((a) => a.name === name)?.data,
    assets: (tag: string) => published(tag)?.assets.map((a) => a.name) ?? [],
  };
}

const catalogOf = (plugins: CatalogEntry[]): Catalog => ({ repo: "o/p", updatedAt: "2026-11-14T00:00:00Z", genres: genres.map(({ id, name }) => ({ id, name })), plugins });
const headOf = (root: string) => run("git", ["rev-parse", "HEAD"], root).trim();
/** release()'s options; a release is of the commit Gasho.Epic's main points at, HEAD. */
const options = (root: string, github: { gh: (args: string[]) => string }, log: string[] = [], dry = false) => ({
  root,
  repo: "o/p",
  gitlink: dry ? undefined : headOf(root),
  dry,
  gh: github.gh,
  log: (line: string) => log.push(line),
});

test("a new version is released with the files of its dist/, tagged at the gitlink, and the catalog has that file's SHA-256; without the gitlink, nothing is released", () => {
  const hello: CheckedManifest = { ...manifest, description: "あいさつする" };
  const old: CheckedManifest = { ...manifest, id: "old", name: "Old", version: "1.0.0" };
  const root = repo({ hello, old });
  build(root, "hello");
  commit(root, "old-v1.0.0");
  const oldFile = tgz({ "gasho-plugin.json": JSON.stringify(old), "daemon.js": "" });
  const oldEntry = entryOf(old, { sha256: sha(oldFile), size: oldFile.length });
  const released = (): Parameters<typeof github>[0] => [
    { tag: "old-v1.0.0", files: { "old-1.0.0.tgz": oldFile } },
    { tag: "catalog", files: { "catalog.json": JSON.stringify(catalogOf([oldEntry])) } },
  ];
  const gh = github(released());
  // The files released are kept there, for release.yml to attest their build.
  const keep = fs.mkdtempSync(path.join(os.tmpdir(), "gasho-plugins-kept-"));
  release({ ...options(root, gh), keep });

  assert.deepEqual(fs.readdirSync(keep), ["hello-1.2.0.tgz"]);
  assert.deepEqual(
    gh.commands().find((c) => c[1] === "create"),
    ["release", "create", "hello-v1.2.0", "<tmp>/hello-1.2.0.tgz", "--title", "Hello 1.2.0", "--notes", "あいさつする", "--latest=false", "--target", headOf(root)],
  );
  const archive = gh.file("hello-v1.2.0", "hello-1.2.0.tgz") ?? Buffer.alloc(0);
  assert.deepEqual(tgzFiles(archive), ["daemon.js", "gasho-plugin.json"]);
  assert.deepEqual(fs.readFileSync(path.join(keep, "hello-1.2.0.tgz")), archive);
  const catalog = JSON.parse(gh.file("catalog", "catalog.json")?.toString() ?? "") as Catalog;
  assert.deepEqual(catalog.plugins, [entryOf(hello, { sha256: sha(archive), size: archive.length }), oldEntry]);
  assert.deepEqual(catalog.genres, catalogOf([]).genres);

  const unread = github(released());
  assert.throws(() => release({ ...options(root, unread), gitlink: undefined }), /nothing is released without the commit Gasho\.Epic's main points at/);
  assert.deepEqual(unread.commands().map((c) => c[1]), ["repos/o/p/releases?per_page=100"]);
});

test("a released version is in the catalog as its file has it, with the genre named now; the old catalog.json goes once the new one is there", () => {
  const now: CheckedManifest = { ...manifest, api: "1.3", permissions: ["session.input", "session.launch"] };
  const root = repo({ hello: now });
  commit(root, "hello-v1.2.0");
  const { genre: _, ...was } = manifest;
  const file = tgz({ "gasho-plugin.json": JSON.stringify(was), "daemon.js": "" });
  const gh = github([
    { tag: "hello-v1.2.0", files: { "hello-1.2.0.tgz": file } },
    { tag: "catalog", files: { "catalog.json": JSON.stringify(catalogOf([entryOf(now, { sha256: sha(file), size: file.length })])) } },
  ]);
  const { unreleased } = release(options(root, gh));

  const entry = entryOf({ ...was, genre: "devtools" }, { sha256: sha(file), size: file.length });
  assert.deepEqual([entry.api, entry.permissions], ["1.1", ["session.input"]]);
  assert.deepEqual(gh.assets("catalog"), ["catalog.json"]);
  assert.deepEqual((JSON.parse(gh.file("catalog", "catalog.json")?.toString() ?? "") as Catalog).plugins, [entry]);
  assert.deepEqual(
    gh.commands().slice(-4).map((c) => c.slice(0, 4)),
    [
      ["release", "upload", "catalog", "<tmp>/catalog-next.json"],
      ["api", "repos/o/p/releases/tags/catalog"],
      ["api", "-X", "DELETE", "repos/o/p/releases/assets/4"],
      ["api", "-X", "PATCH", "repos/o/p/releases/assets/5"],
    ],
  );
  // Its gasho-plugin.json is not the released one (api, permissions): that change is not released.
  assert.deepEqual(unreleased, [{ folder: "hello", id: "hello", version: "1.2.0", files: ["hello/gasho-plugin.json"] }]);
});

test("a plugin changed since its version was released is named, and not released; its README.md, tests and genre do not count, but other .md and tests, which a build can take in, do", () => {
  const root = repo({ hello: manifest });
  write(root, { "hello/src/index.ts": "export {};\n" });
  commit(root, "hello-v1.2.0");
  const file = tgz({ "gasho-plugin.json": JSON.stringify({ ...manifest, genre: "integration" }), "daemon.js": "" });
  const released = [{ tag: "hello-v1.2.0", files: { "hello-1.2.0.tgz": file } }];
  write(root, { "hello/README.md": "# Hello\n", "hello/test/index.test.ts": "", "hello/src/index.test.ts": "" });
  commit(root);
  const log: string[] = [];
  assert.deepEqual(release(options(root, github(released), log, true)).unreleased, []);
  assert.equal(log[0], "hello 1.2.0: released before");

  write(root, { "hello/src/index.ts": "export const changed = true;\n", "hello/plugins/AGENTS.md": "# Agents\n", "hello/plugins/example/index.test.ts": "" });
  commit(root);
  const { unreleased } = release(options(root, github(released), [], true));
  const [changed] = unreleased;
  const files = ["hello/plugins/AGENTS.md", "hello/plugins/example/index.test.ts", "hello/src/index.ts"];
  assert.deepEqual(unreleased, [{ folder: "hello", id: "hello", version: "1.2.0", files }]);
  assert.ok(changed);
  assert.deepEqual(unreleasedWarning(changed), {
    file: "hello/gasho-plugin.json",
    message: `hello 1.2.0 is released, and 3 file(s) of hello changed since (${files.join(", ")}): they are not released until its version goes up`,
  });

  run("git", ["tag", "-d", "hello-v1.2.0"], root);
  const untagged: string[] = [];
  assert.deepEqual(release(options(root, github(released), untagged, true)).unreleased, []);
  assert.match(untagged[0] ?? "", /git has no tag hello-v1\.2\.0/);
});

test("a version older than one released already stops it, before anything is released; a dry run, only when the commit lowers it", () => {
  const root = repo({ other: { ...manifest, id: "other", name: "Other" }, hello: manifest });
  build(root, "other");
  commit(root);
  const released: Parameters<typeof github>[0] = [
    { tag: "hello-v1.10.0", files: { "hello-1.10.0.tgz": "" } },
    { tag: "hello-v1.2.0-beta.1", files: { "hello-1.2.0-beta.1.tgz": "" } },
  ];
  const gh = github(released);
  assert.throws(() => release(options(root, gh)), /hello\/gasho-plugin\.json: version 1\.2\.0 is older than 1\.10\.0, released already: give a version above it/);
  assert.deepEqual(
    gh.commands().map((c) => c[1]),
    ["repos/o/p/releases?per_page=100"],
  );

  // A commit whose first parent has the same version: a pull request whose base is behind the releases (a run started again).
  commit(root);
  assert.deepEqual(release(options(root, github(released), [], true)).warnings, [
    { file: "hello/gasho-plugin.json", message: "hello 1.2.0 is older than 1.10.0, released after the commit this one is based on: merge main to check it again" },
  ]);
  write(root, { "hello/gasho-plugin.json": JSON.stringify({ ...manifest, version: "1.1.0" }) });
  commit(root);
  assert.throws(() => release(options(root, github(released), [], true)), /hello\/gasho-plugin\.json: version 1\.1\.0 is older than 1\.10\.0/);
});

test("a draft, or a release without its file, is not a released version: the draft goes, and the file, with LICENSE, is put in place", () => {
  const root = repo({ hello: { ...manifest, web: { js: "web.js" } }, other: { ...manifest, id: "other", name: "Other" } });
  write(root, { "hello/LICENSE": "MIT\n" });
  build(root, "hello");
  build(root, "other");
  commit(root);
  const gh = github([{ tag: "hello-v1.2.0", draft: true, files: { "hello-1.2.0.tgz": "half" } }, { tag: "other-v1.2.0" }]);
  release(options(root, gh));
  assert.deepEqual(
    gh.commands().map((c) => c.slice(0, 4)),
    [
      ["api", "repos/o/p/releases?per_page=100", "--paginate", "--slurp"],
      ["api", "-X", "DELETE", "repos/o/p/releases/1"],
      ["release", "create", "hello-v1.2.0", "<tmp>/hello-1.2.0.tgz"],
      ["release", "upload", "other-v1.2.0", "<tmp>/other-1.2.0.tgz"],
      ["release", "create", "catalog", "--title"],
      ["release", "upload", "catalog", "<tmp>/catalog-next.json"],
      ["api", "repos/o/p/releases/tags/catalog"],
      ["api", "-X", "PATCH", "repos/o/p/releases/assets/8"],
    ],
  );
  assert.deepEqual(tgzFiles(gh.file("hello-v1.2.0", "hello-1.2.0.tgz") ?? Buffer.alloc(0)), ["LICENSE", "daemon.js", "gasho-plugin.json", "web.js"]);
  assert.deepEqual(gh.assets("catalog"), ["catalog.json"]);
});

test("a run of a commit that Gasho.Epic's main has moved on from releases nothing", () => {
  const root = repo({ hello: manifest });
  build(root, "hello");
  commit(root);
  const checkedOut = headOf(root);
  const gh = github([]);
  const log: string[] = [];
  const moved = "d".repeat(40);
  assert.deepEqual(release({ ...options(root, gh, log), gitlink: moved }).unreleased, []);
  assert.equal(gh.commands().length, 1);
  assert.deepEqual(log, [`Gasho.Epic's main points at ${moved} now, not ${checkedOut}: nothing is released from ${checkedOut}`]);
});

test("a plugin whose newest release is tagged at a commit after the gitlink is not released from it, and the catalog keeps that release", () => {
  const root = repo({ hello: manifest, other: { ...manifest, id: "other", name: "Other" } });
  build(root, "hello");
  build(root, "other");
  commit(root);
  const gitlink = headOf(root);
  // main moved on: hello 1.3.0 was released from a commit after the gitlink, before releases were made from it.
  const newer: CheckedManifest = { ...manifest, version: "1.3.0" };
  write(root, { "hello/gasho-plugin.json": JSON.stringify(newer) });
  commit(root, "hello-v1.3.0");
  run("git", ["checkout", "-q", "--detach", gitlink], root);
  build(root, "hello");
  const file = tgz({ "gasho-plugin.json": JSON.stringify(newer), "daemon.js": "" });
  const gh = github([{ tag: "hello-v1.3.0", files: { "hello-1.3.0.tgz": file } }]);
  const log: string[] = [];
  const { unreleased } = release(options(root, gh, log));

  assert.deepEqual(unreleased, []);
  assert.equal(log[0], `hello 1.2.0: hello-v1.3.0 is tagged at a commit after ${gitlink}: not released from it`);
  assert.ok(!gh.commands().some((c) => c[1] === "create" && c[2] === "hello-v1.2.0"));
  assert.deepEqual(gh.assets("other-v1.2.0"), ["other-1.2.0.tgz"]);
  const catalog = JSON.parse(gh.file("catalog", "catalog.json")?.toString() ?? "") as Catalog;
  assert.deepEqual(catalog.plugins.map((p) => `${p.id} ${p.version}`), ["hello 1.3.0", "other 1.2.0"]);
  assert.deepEqual(catalog.plugins[0], entryOf(newer, { sha256: sha(file), size: file.length }));

  // Once the gitlink takes it in, the plugin is compared with that release again.
  run("git", ["checkout", "-q", "main"], root);
  const again: string[] = [];
  release(options(root, github([{ tag: "hello-v1.3.0", files: { "hello-1.3.0.tgz": file } }]), again));
  assert.equal(again[0], "hello 1.3.0: released before");
});

test("the gitlink is read from GitHub's API, with the token, or from a file of its sha or of JSON; anything else stops it", async () => {
  const sha1 = "a".repeat(40);
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "gasho-plugins-"));
  const file = (name: string, text: string) => {
    fs.writeFileSync(path.join(dir, name), text);
    return url.pathToFileURL(path.join(dir, name)).href;
  };
  assert.equal(await readGitlink(file("plain", `${sha1}\n`)), sha1);
  assert.equal(await readGitlink(file("json", JSON.stringify({ sha: sha1, type: "submodule" }))), sha1);
  await assert.rejects(readGitlink(file("short", "abc123")), /gave no commit's sha/);
  await assert.rejects(readGitlink(file("none", JSON.stringify({ type: "file" }))), /gave no commit's sha/);
  await assert.rejects(readGitlink(url.pathToFileURL(path.join(dir, "missing")).href), /ENOENT/);
  await assert.rejects(readGitlink("ftp://example.com/sha"), /neither http\(s\) nor file:/);

  const seen: (string | undefined)[] = [];
  const server = http.createServer((req, res) => {
    seen.push(req.headers.authorization);
    if (req.url === "/repos/4rtofl/Gasho.Epic/contents/Gasho.Plugins") res.end(JSON.stringify({ name: "Gasho.Plugins", type: "submodule", sha: sha1 }));
    else {
      res.statusCode = 404;
      res.end("{}");
    }
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  try {
    const base = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
    assert.equal(await readGitlink(`${base}/repos/4rtofl/Gasho.Epic/contents/Gasho.Plugins`, "t0ken"), sha1);
    assert.equal(await readGitlink(`${base}/repos/4rtofl/Gasho.Epic/contents/Gasho.Plugins`), sha1);
    assert.deepEqual(seen, ["Bearer t0ken", undefined]);
    await assert.rejects(readGitlink(`${base}/repos/4rtofl/Gasho.Epic/contents/Gasho.Daemon`), /gave 404/);
  } finally {
    server.close();
  }
});

test("node scripts/release.ts gitlink prints the gitlink of $GASHO_GITLINK_URL, and fails when it cannot be read", () => {
  const script = path.resolve(import.meta.dirname, "..", "release.ts");
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "gasho-plugins-"));
  fs.writeFileSync(path.join(dir, "sha"), `${"b".repeat(40)}\n`);
  const env = { ...process.env, GASHO_GITLINK_URL: url.pathToFileURL(path.join(dir, "sha")).href };
  assert.equal(execFileSync(process.execPath, ["--disable-warning=ExperimentalWarning", script, "gitlink"], { encoding: "utf8", env }), `${"b".repeat(40)}\n`);
  const missing = { ...process.env, GASHO_GITLINK_URL: url.pathToFileURL(path.join(dir, "missing")).href };
  assert.throws(() => execFileSync(process.execPath, ["--disable-warning=ExperimentalWarning", script, "gitlink"], { encoding: "utf8", env: missing, stdio: "pipe" }), /ENOENT/);
  // A release that cannot read the gitlink releases nothing: it stops before it reads GitHub.
  assert.throws(() => execFileSync(process.execPath, ["--disable-warning=ExperimentalWarning", script, "--root", dir], { encoding: "utf8", env: { ...missing, GH_TOKEN: "" }, stdio: "pipe" }), /ENOENT/);
});

test("--dry-run reads GitHub and makes the files, and changes nothing; a plugin not built, or built without its files, stops it", () => {
  const root = repo({ hello: manifest });
  commit(root);
  const gh = github([]);
  assert.throws(() => release(options(root, gh, [], true)), /hello\/dist is not the build of hello\/gasho-plugin\.json: run npm run build first/);
  build(root, "hello");
  const log: string[] = [];
  release(options(root, gh, log, true));
  assert.deepEqual(new Set(gh.commands().map((c) => c.join(" "))), new Set(["api repos/o/p/releases?per_page=100 --paginate --slurp"]));
  assert.match(log[0] ?? "", /^hello 1\.2\.0: would release hello-1\.2\.0\.tgz \(\d+ bytes\) as hello-v1\.2\.0$/);
  assert.match(log[1] ?? "", /^catalog\.json: would be\n\{/);
  fs.rmSync(path.join(root, "hello", "dist", "daemon.js"));
  assert.throws(() => release(options(root, gh, [], true)), /hello\/dist\/gasho-plugin\.json: daemon\.js names daemon\.js, which is not there/);
});

test("a catalog-next.json left by a run that stopped is the catalog until it takes the name catalog.json; the same catalog is not uploaded again", () => {
  const root = repo({ hello: manifest });
  commit(root, "hello-v1.2.0");
  const file = tgz({ "gasho-plugin.json": JSON.stringify(manifest), "daemon.js": "" });
  const catalog = JSON.stringify(catalogOf([entryOf(manifest, { sha256: sha(file), size: file.length })]));
  const left = github([{ tag: "hello-v1.2.0", files: { "hello-1.2.0.tgz": file } }, { tag: "catalog", files: { "catalog-next.json": catalog } }]);
  release(options(root, left));
  assert.deepEqual(left.assets("catalog"), ["catalog.json"]);
  assert.deepEqual(JSON.parse(left.file("catalog", "catalog.json")?.toString() ?? "").plugins, JSON.parse(catalog).plugins);

  const same = github([{ tag: "hello-v1.2.0", files: { "hello-1.2.0.tgz": file } }, { tag: "catalog", files: { "catalog.json": catalog } }]);
  const log: string[] = [];
  release(options(root, same, log));
  assert.equal(log.at(-1), "catalog.json: no change");
  assert.ok(!same.commands().some((c) => c[1] === "upload"));
});

test("node scripts/release.ts refuses a command it does not have, such as pack, before it asks gh or git anything or writes a file", () => {
  const script = path.resolve(import.meta.dirname, "..", "release.ts");
  const root = repo({ hello: manifest });
  build(root, "hello");
  // A gh and a git that leave a mark and fail, first on PATH, and a gitlink that cannot be read.
  const bin = fs.mkdtempSync(path.join(os.tmpdir(), "gasho-plugins-bin-"));
  const mark = path.join(bin, "called");
  for (const name of ["gh", "git"]) fs.writeFileSync(path.join(bin, name), `#!/bin/sh\necho ${name} >> "${mark}"\nexit 1\n`, { mode: 0o755 });
  const env = { ...process.env, GASHO_GITLINK_URL: url.pathToFileURL(path.join(bin, "missing")).href, PATH: `${bin}${path.delimiter}${process.env.PATH ?? ""}` };
  const out = path.join(bin, "out");
  assert.throws(
    () => execFileSync(process.execPath, ["--disable-warning=ExperimentalWarning", script, "pack", out, "--root", root], { encoding: "utf8", env, stdio: "pipe" }),
    /release\.ts has no command "pack"/,
  );
  assert.equal(fs.existsSync(out), false);
  assert.equal(fs.existsSync(mark), false);
});

/** The files in a tgz, by name, with what they hold. */
function tgzContents(data: Buffer): Record<string, string> {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "gasho-plugins-"));
  fs.writeFileSync(path.join(dir, "file.tgz"), data);
  fs.mkdirSync(path.join(dir, "files"));
  run("tar", ["-xzf", path.join(dir, "file.tgz"), "-C", path.join(dir, "files")]);
  return Object.fromEntries(tgzFiles(data).map((f) => [f, fs.readFileSync(path.join(dir, "files", f), "utf8")]));
}

test("pack writes every plugin's file, as a release makes it, and catalog.json of them, by the names gh release download takes", () => {
  const theme: CheckedManifest = { id: "dark", name: "Dark", version: "1.0.0", genre: "devtools", api: "1.6", theme: { background: "#000" } } as CheckedManifest;
  const root = repo({ hello: manifest, dark: theme });
  write(root, { "dark/LICENSE": "MIT\n" });
  build(root, "hello");
  build(root, "dark");
  commit(root);
  const out = fs.mkdtempSync(path.join(os.tmpdir(), "gasho-plugins-out-"));
  const log: string[] = [];
  const catalog = pack({ root, out, log: (line) => log.push(line) });

  const written = JSON.parse(fs.readFileSync(path.join(out, "catalog", "catalog.json"), "utf8")) as Catalog;
  assert.deepEqual(written, catalog);
  assert.equal(written.repo, REPO);
  assert.deepEqual(written.genres, catalogOf([]).genres);
  assert.deepEqual(written.plugins.map((p) => [p.id, p.release, p.file]), [
    ["dark", "dark-v1.0.0", "dark-1.0.0.tgz"],
    ["hello", "hello-v1.2.0", "hello-1.2.0.tgz"],
  ]);
  // Each entry is the one a release makes of the file written.
  for (const [m, p] of [[theme, written.plugins[0]], [manifest, written.plugins[1]]] as const) {
    const data = fs.readFileSync(path.join(out, p!.release, p!.file));
    assert.deepEqual(p, entryOf(m, { sha256: sha(data), size: data.length }));
  }
  assert.deepEqual(fs.readdirSync(out).sort(), ["catalog", "dark-v1.0.0", "hello-v1.2.0"]);
  assert.match(log.at(-1) ?? "", /^catalog\/catalog\.json: dark 1\.0\.0, hello 1\.2\.0$/);

  // The files hold what the releases of the same commit hold.
  const gh = github([]);
  release(options(root, gh));
  for (const p of written.plugins) {
    const released = gh.file(p.release, p.file) ?? Buffer.alloc(0);
    assert.deepEqual(tgzContents(fs.readFileSync(path.join(out, p.release, p.file))), tgzContents(released));
  }
  assert.deepEqual(Object.keys(tgzContents(fs.readFileSync(path.join(out, "dark-v1.0.0", "dark-1.0.0.tgz")))), ["LICENSE", "gasho-plugin.json"]);
});

test("pack stops, writing nothing, when a plugin is not right or not built", () => {
  const root = repo({ hello: manifest });
  const out = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "gasho-plugins-out-")), "out");
  assert.throws(() => pack({ root, out, log: () => {} }), /hello\/dist is not the build of hello\/gasho-plugin\.json: run npm run build first/);
  build(root, "hello");
  fs.rmSync(path.join(root, "hello", "dist", "daemon.js"));
  assert.throws(() => pack({ root, out, log: () => {} }), /hello\/dist\/gasho-plugin\.json: daemon\.js names daemon\.js, which is not there/);
  fs.writeFileSync(path.join(root, "hello", "gasho-plugin.json"), JSON.stringify({ ...manifest, genre: "tools" }));
  assert.throws(() => pack({ root, out, log: () => {} }), /genre "tools" is not in genres\.json/);
  assert.equal(fs.existsSync(out), false);
});

test("node scripts/release.ts pack <out> uses neither gh nor git, nor a token, and fails when it cannot write the plugins", () => {
  const script = path.resolve(import.meta.dirname, "..", "release.ts");
  const root = repo({ hello: manifest });
  build(root, "hello");
  // A gh and a git that leave a mark and fail, first on PATH.
  const bin = fs.mkdtempSync(path.join(os.tmpdir(), "gasho-plugins-bin-"));
  const mark = path.join(bin, "called");
  for (const name of ["gh", "git"]) {
    fs.writeFileSync(path.join(bin, name), `#!/bin/sh\necho ${name} >> "${mark}"\nexit 1\n`, { mode: 0o755 });
  }
  const { GH_TOKEN: _a, GITHUB_TOKEN: _b, ...env } = process.env;
  const cli = (out: string) =>
    execFileSync(process.execPath, ["--disable-warning=ExperimentalWarning", script, "pack", out, "--root", root], {
      encoding: "utf8",
      env: { ...env, PATH: `${bin}${path.delimiter}${process.env.PATH ?? ""}` },
      stdio: "pipe",
    });
  const out = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "gasho-plugins-out-")), "out");
  assert.match(cli(out), /catalog\/catalog\.json: hello 1\.2\.0/);
  assert.ok(fs.existsSync(path.join(out, "hello-v1.2.0", "hello-1.2.0.tgz")));
  assert.ok(fs.existsSync(path.join(out, "catalog", "catalog.json")));
  assert.equal(fs.existsSync(mark), false);
  fs.rmSync(path.join(root, "hello", "dist"), { recursive: true });
  assert.throws(() => cli(path.join(out, "again")), /run npm run build first/);
  assert.throws(() => execFileSync(process.execPath, ["--disable-warning=ExperimentalWarning", script, "pack"], { encoding: "utf8", stdio: "pipe" }), /usage: node scripts\/release\.ts pack <out>/);
});

// Plugin API 2 (4rtofl/Gasho.Epic#1174): the parts of a plugin that are WebAssembly components, in gasho-plugin.json
// `wasm`, beside those of plugin API 1 while plugins move.

const WIT = path.resolve(import.meta.dirname, "..", "..", "wit");
/** word-meaning's gasho-plugin.json, the first plugin with a component. */
const wordMeaning = JSON.parse(fs.readFileSync(path.resolve(import.meta.dirname, "..", "..", "word-meaning", "gasho-plugin.json"), "utf8")) as CheckedManifest;
const wasmSpec = { api: "2.0", daemon: "daemon.wasm", permissions: ["process"], commands: ["claude"], contributes: { answerSelection: [{ id: "meaning", label: "意味を調べる", parts: ["daemon"] }] } };

/**
 * A component of `world` of wit/ that does nothing (wasm-tools' dummy), or a core module when `world` is undefined. It
 * imports all of the world but the interfaces `without`: those that need a permission, when not said.
 */
function component(world: string | undefined, without: string[] = ["github", "files", "sessions"]): Buffer {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "gasho-plugins-wasm-"));
  const core = path.join(dir, "core.wasm");
  if (!world) {
    fs.writeFileSync(path.join(dir, "core.wat"), "(module)");
    run("wasm-tools", ["parse", path.join(dir, "core.wat"), "-o", core]);
    return fs.readFileSync(core);
  }
  const wit = path.join(dir, "wit");
  fs.cpSync(WIT, wit, { recursive: true });
  const worlds = path.join(wit, "plugin.wit");
  const left = without.reduce((text, name) => text.replace(new RegExp(`^(?:  @since\\(.*\\)\\n)?  import ${name};\\n`, "gm"), ""), fs.readFileSync(worlds, "utf8"));
  fs.writeFileSync(worlds, left);
  run("wasm-tools", ["component", "embed", "--dummy", wit, "-w", world, "-o", core]);
  const out = path.join(dir, "component.wasm");
  run("wasm-tools", ["component", "new", core, "-o", out]);
  return fs.readFileSync(out);
}

/** A plugin with components alone: no web.js, no daemon.js. */
const rustOnly = (wasm: object = {}): CheckedManifest => {
  const { web: _web, daemon: _daemon, methods: _methods, ...rest } = wordMeaning as CheckedManifest & { methods?: unknown };
  return { ...rest, genre: "devtools", wasm: { api: "2.2", daemon: "daemon.wasm", hub: "hub.wasm", ...wasm } };
};

/** A repository of plugins with wit/ and the Cargo workspace of the plugins with components: each such folder a crate with a feature for each of its parts. */
function wasmRepo(plugins: Record<string, CheckedManifest>): string {
  const root = repo(plugins);
  fs.cpSync(WIT, path.join(root, "wit"), { recursive: true });
  const crates = Object.entries(plugins).filter(([, m]) => m.wasm);
  write(root, { "Cargo.toml": `[workspace]\nmembers = [${["sdk", ...crates.map(([f]) => f)].map((f) => JSON.stringify(f)).join(", ")}]\n` });
  for (const [folder, m] of crates) {
    const features = (["daemon", "hub", "app"] as const).filter((p) => m.wasm?.[p]).map((p) => `${p} = []`);
    write(root, { [`${folder}/Cargo.toml`]: `[package]\nname = "gasho-plugin-${folder}"\n\n[features]\n${features.join("\n")}\n` });
  }
  return root;
}

test("checkManifest checks wasm: its api is 2.N, its components are files in the folder, commands only with process, contributes' ids of the right form", () => {
  const wm = (wasm: object) => checkManifest({ ...wordMeaning, wasm: { ...wasmSpec, ...wasm } });
  assert.deepEqual(wm({}), []);
  assert.deepEqual(wm({ api: "1.21" }), ['wasm.api "1.21" is not like 2.0']);
  assert.deepEqual(wm({ api: "2" }), ['wasm.api "2" is not like 2.0']);
  assert.deepEqual(wm({ daemon: "../daemon.wasm" }), ["wasm.daemon must name a .wasm file inside the plugin's folder"]);
  assert.deepEqual(wm({ daemon: undefined, contributes: undefined }), ["wasm must give daemon, hub or app (or several)", "wasm.permissions' process needs a daemon part (wasm.daemon)"]);
  assert.deepEqual(wm({ permissions: undefined }), ["wasm.commands needs the permission process (wasm.permissions)"]);
  assert.deepEqual(wm({ permissions: ["session.input"] }), ["wasm.permissions can name only process", "wasm.commands needs the permission process (wasm.permissions)"]);
  assert.deepEqual(wm({ commands: ["/usr/bin/claude", "claude", "claude"] }), ["wasm.commands has a name that is not a command's (/usr/bin/claude)", "wasm.commands names claude twice"]);
  assert.deepEqual(wm({ contributes: { answerSelection: [{ id: "Meaning" }, { id: "x".repeat(65) }] } }), [
    "wasm.contributes.answerSelection has an id that is not 1-64 of a-z, 0-9 and - (Meaning)",
    `wasm.contributes.answerSelection has an id that is not 1-64 of a-z, 0-9 and - (${"x".repeat(40)})`,
  ]);
  assert.deepEqual(wm({ contributes: { answerSelection: [{ id: "a" }, { id: "a" }] } }), ["wasm.contributes.answerSelection has the id a twice"]);
  assert.deepEqual(wm({ contributes: { popup: [{ id: "a" }] } }), ["wasm.contributes has a place Gasho does not have (popup)"]);
  assert.deepEqual(wm({ contributes: { answerSelection: [{ id: "a", parts: ["app", "daemon"] }] } }), ["wasm.contributes.answerSelection.a names the part app, which wasm does not give"]);
  assert.deepEqual(wm({ contributes: { page: [{ id: "a" }] } }), ["wasm.contributes.page.a is drawn by the part hub, which wasm does not give"]);
  assert.deepEqual(wm({ contributes: { page: [{ id: "a", parts: ["daemon"], machines: "all" }] } }), ['wasm.contributes.page.a.machines must be "pick" or "each"']);
  assert.deepEqual(wm({ contributes: { fileViewer: [{ id: "a", extensions: [".md"] }] } }), ["wasm.contributes.fileViewer.a.extensions must be extensions without ."]);
  // In dist/, its components are there.
  assert.deepEqual(checkManifest({ ...wordMeaning, wasm: wasmSpec }, { files: new Set(["gasho-plugin.json", "web.js", "web.css", "daemon.js"]) }), [
    "wasm.daemon names daemon.wasm, which is not there: run npm run build first",
  ]);
});

test("checkManifest takes the permissions of plugin API 2.1 from wasm.api 2.1 on, for a daemon part, and says to raise an older wasm.api", () => {
  const wm = (wasm: object) => checkManifest({ ...wordMeaning, wasm: { ...wasmSpec, ...wasm } });
  const added = ["github.read", "github.write", "files.read", "session.read", "session.ask"];
  for (const api of ["2.1", "2.2", "2.10"]) assert.deepEqual(wm({ api, permissions: ["process", ...added] }), []);
  for (const p of added) {
    assert.deepEqual(wm({ api: "2.0", permissions: ["process", p] }), [`wasm.permissions の ${p} は、プラグインの API 2.1 からの権限です。wasm.api を 2.1 以上にしてください。`]);
    assert.deepEqual(checkManifest({ ...sessionListRewind, wasm: { ...sessionListRewind.wasm, api: "2.1", permissions: [p] } }), [`wasm.permissions' ${p} needs a daemon part (wasm.daemon)`]);
  }
  assert.deepEqual(wm({ api: "2.1", permissions: ["process", "session.write"] }), [
    "wasm.permissions can name only process, github.read, github.write, files.read, session.read, session.ask",
    "wasm.commands needs the permission process (wasm.permissions)",
  ]);
});

test("checkManifest takes no gh in wasm.commands: GitHub is read and written with github.read and github.write", () => {
  for (const api of ["2.0", "2.1"]) {
    assert.deepEqual(checkManifest({ ...wordMeaning, wasm: { ...wasmSpec, api, commands: ["claude", "gh"] } }), ["wasm.commands cannot name gh: use gasho:plugin/github (the SDK's daemon::github)"]);
  }
});

test("checkManifest takes the places and the items of plugin API 2.2 from wasm.api 2.2 on, and says to raise an older wasm.api", () => {
  const wm = (api: string, contributes: object) => checkManifest({ ...wordMeaning, wasm: { api, daemon: "daemon.wasm", hub: "hub.wasm", contributes } });
  const added = {
    sessionHeader: [{ id: "session-header" }],
    worktreeTabs: [{ id: "worktree-tabs" }],
    sessionPanel: [
      { id: "issue", order: 510, title: "Issue を読む", when: "github", opens: "list", agents: ["claude"] },
      { id: "list", order: -1.5 },
    ],
    page: [{ id: "board", layout: "full" }],
    homeTile: ["stat", "small", "medium", "large"].map((size, i) => ({ id: `t${i}`, after: "sessions", size, tall: i % 2 === 0 })),
  };
  for (const api of ["2.2", "2.3", "2.10"]) assert.deepEqual(wm(api, added), []);
  const place = (p: string) => `wasm.contributes.${p} は、プラグインの API 2.2 からの場所です。wasm.api を 2.2 以上にしてください。`;
  const item = (i: string) => `wasm.contributes.${i} は、プラグインの API 2.2 からの項目です。wasm.api を 2.2 以上にしてください。`;
  for (const api of ["2.0", "2.1"]) {
    assert.deepEqual(wm(api, { sessionHeader: added.sessionHeader, worktreeTabs: added.worktreeTabs }), [place("sessionHeader"), place("worktreeTabs")]);
    assert.deepEqual(wm(api, { sessionPanel: added.sessionPanel, page: added.page, homeTile: [{ id: "t", after: "sessions", size: "small", tall: true }] }), [
      ...["order", "title", "when", "opens", "agents"].map((i) => item(`sessionPanel.issue.${i}`)),
      item("sessionPanel.list.order"),
      item("page.board.layout"),
      ...["after", "size", "tall"].map((i) => item(`homeTile.t.${i}`)),
    ]);
  }
});

test("checkManifest refuses the values the items of plugin API 2.2 do not have, and a list of Gasho's own with another item", () => {
  const wm = (contributes: object) => checkManifest({ ...wordMeaning, wasm: { api: "2.2", daemon: "daemon.wasm", hub: "hub.wasm", contributes } });
  const at = "wasm.contributes";
  assert.deepEqual(wm({ sessionPanel: [{ id: "a", order: "1", title: "", when: "gitlab", opens: "b" }] }), [
    `${at}.sessionPanel.a.order must be a number`,
    `${at}.sessionPanel.a.title must be 1-80 characters`,
    `${at}.sessionPanel.a.when must be "github"`,
    `${at}.sessionPanel.a.opens must be the id of a sessionPanel of the plugin`,
  ]);
  const agents = (list: unknown) => wm({ sessionPanel: [{ id: "a", agents: list }] });
  for (const right of [["codex"], ["claude", "codex"], ["a".repeat(32)], Array.from({ length: 16 }, (_, i) => `a${i}`)]) assert.deepEqual(agents(right), []);
  for (const wrong of ["codex", [], ["Codex"], ["1st"], ["codex", "codex"], ["a".repeat(33)], [1], Array.from({ length: 17 }, (_, i) => `a${i}`)]) {
    assert.deepEqual(agents(wrong), [`${at}.sessionPanel.a.agents must be 1-16 names of agents (a-z, 0-9 and -, starting with a letter), each once`]);
  }
  assert.deepEqual(wm({ page: [{ id: "a", agents: ["codex"] }] }), [`${at}.page.a.agents is only for sessionPanel`]);
  assert.deepEqual(wm({ page: [{ id: "a", layout: "wide" }] }), [`${at}.page.a.layout must be "full"`]);
  assert.deepEqual(wm({ homeTile: [{ id: "a", after: "", size: "huge", tall: 1 }] }), [
    `${at}.homeTile.a.after must be the id of a tile`,
    `${at}.homeTile.a.size must be "stat", "small", "medium" or "large"`,
    `${at}.homeTile.a.tall must be true or false`,
  ]);
  assert.deepEqual(wm({ page: [{ id: "a", size: "small" }] }), [`${at}.page.a.size is only for homeTile`]);
  assert.deepEqual(wm({ sessionHeader: [{ id: "x" }] }), [`${at}.sessionHeader must have one item, of the id session-header`]);
  assert.deepEqual(wm({ worktreeTabs: [] }), [`${at}.worktreeTabs must have one item, of the id worktree-tabs`]);
  // An item Gasho does not know yet stays as it is: the Gasho server gives it to the apps as it was written.
  assert.deepEqual(wm({ page: [{ id: "a", later: true }] }), []);
});

test("check.ts fails a plugin whose wasm names a permission of plugin API 2.1 with wasm.api 2.0, or the command gh", () => {
  const plugin = (wasm: object) => ({ ...wordMeaning, id: "wm", genre: "devtools", wasm: { ...wasmSpec, ...wasm } });
  assert.deepEqual(problems(wasmRepo({ wm: plugin({ permissions: ["process", "files.read"] }) })), [
    "wm/gasho-plugin.json: wasm.permissions の files.read は、プラグインの API 2.1 からの権限です。wasm.api を 2.1 以上にしてください。",
  ]);
  assert.deepEqual(problems(wasmRepo({ wm: plugin({ commands: ["gh"] }) })), ["wm/gasho-plugin.json: wasm.commands cannot name gh: use gasho:plugin/github (the SDK's daemon::github)"]);
});

test("a component of wasm.api 2.1 or later that imports gasho:plugin/github without github.read or github.write stops the release", () => {
  const release21 = (permissions: string[]) => {
    const root = wasmRepo({ "word-meaning": { ...wordMeaning, genre: "devtools", wasm: { ...wordMeaning.wasm!, api: "2.2", permissions } } });
    commit(root);
    build(root, "word-meaning");
    fs.writeFileSync(path.join(root, "word-meaning", "dist", "daemon.wasm"), component("daemon-plugin", ["files", "sessions"]));
    fs.writeFileSync(path.join(root, "word-meaning", "dist", "app.wasm"), component("app-plugin"));
    const log: string[] = [];
    release(options(root, github([]), log, true));
    return log;
  };
  assert.throws(() => release21(["process"]), /word-meaning\/dist\/daemon\.wasm: it uses gasho:plugin\/github, which needs github\.read or github\.write in wasm\.permissions/);
  for (const p of ["github.read", "github.write"]) assert.match(release21(["process", p])[0] ?? "", /would release word-meaning/);
});

test("check.ts fails a plugin whose wasm names no file there, an api not 2.N, or commands without process", () => {
  const root = wasmRepo({ wm: { ...wordMeaning, id: "wm", genre: "devtools", wasm: wasmSpec } });
  assert.deepEqual(problems(root), []);
  const rewrite = (wasm: object) => fs.writeFileSync(path.join(root, "wm", "gasho-plugin.json"), JSON.stringify({ ...wordMeaning, id: "wm", genre: "devtools", wasm: { ...wasmSpec, ...wasm } }));
  rewrite({ api: "1.0" });
  assert.deepEqual(problems(root), ['wm/gasho-plugin.json: wasm.api "1.0" is not like 2.0']);
  rewrite({ permissions: [] });
  assert.deepEqual(problems(root), ["wm/gasho-plugin.json: wasm.commands needs the permission process (wasm.permissions)"]);
  // The component is built from the plugin's crate, with the feature of its part: without them, there is no file.
  rewrite({ hub: "hub.wasm" });
  assert.deepEqual(problems(root), ["wm/Cargo.toml: it has no feature hub, so wasm.hub (hub.wasm) is not built"]);
  rewrite({});
  fs.rmSync(path.join(root, "wm", "Cargo.toml"));
  assert.deepEqual(problems(root), ["wm/gasho-plugin.json: wasm.daemon names daemon.wasm, but wm has no Cargo.toml to build it from"]);
  write(root, { "wm/Cargo.toml": '[package]\nname = "gasho-plugin-wm"\n\n[features]\ndaemon = []\n', "Cargo.toml": '[workspace]\nmembers = ["sdk"]\n' });
  assert.deepEqual(problems(root), ["wm/Cargo.toml: wm is not in the members of the workspace of Cargo.toml, so it is neither built nor checked"]);
});

test("--dry-run says it would put word-meaning's daemon.wasm and app.wasm, of the worlds daemon-plugin@2.2 and app-plugin@2.2, in its file, and lists its wasm's api, permissions and commands in the catalog", () => {
  // The selection's popup is drawn by the app part where an app runs it (Gasho.GPUI), and by the daemon part elsewhere.
  assert.deepEqual(wordMeaning.wasm?.contributes?.answerSelection?.[0]?.parts, ["app", "daemon"]);
  const root = wasmRepo({ "word-meaning": { ...wordMeaning, genre: "devtools" } });
  commit(root);
  build(root, "word-meaning");
  fs.writeFileSync(path.join(root, "word-meaning", "dist", "daemon.wasm"), component("daemon-plugin"));
  fs.writeFileSync(path.join(root, "word-meaning", "dist", "app.wasm"), component("app-plugin"));
  const log: string[] = [];
  release(options(root, github([]), log, true));
  const m = wordMeaning.version.replaceAll(".", "\\.");
  assert.match(
    log[0] ?? "",
    new RegExp(`^word-meaning ${m}: would release word-meaning-${m}\\.tgz \\(\\d+ bytes\\) as word-meaning-v${m}, with daemon\\.wasm \\(world gasho:plugin/daemon-plugin@2\\.2, \\d+ bytes\\), app\\.wasm \\(world gasho:plugin/app-plugin@2\\.2, \\d+ bytes\\)$`),
  );
  const catalog = JSON.parse(log[1]?.replace(/^catalog\.json: would be\n/, "") ?? "") as Catalog;
  assert.deepEqual(catalog.plugins[0]?.wasm, { api: "2.2", permissions: ["process"], commands: ["claude"] });
  assert.equal(catalog.plugins[0]?.api, wordMeaning.api);
  // Without its app part, or with one of another world, nothing is released.
  fs.writeFileSync(path.join(root, "word-meaning", "dist", "app.wasm"), component("daemon-plugin"));
  assert.throws(() => release(options(root, github([]), [], true)), /word-meaning\/dist\/app\.wasm: it is not a component of the world gasho:plugin\/app-plugin/);
  fs.rmSync(path.join(root, "word-meaning", "dist", "app.wasm"));
  assert.throws(() => release(options(root, github([]), [], true)), /wasm\.app names app\.wasm, which is not there: run npm run build first/);
});

test("check.ts fails a plugin whose wasm.app names no file there: one not built from its crate's feature app, or not a .wasm", () => {
  const appSpec = { ...wasmSpec, app: "app.wasm", contributes: { answerSelection: [{ id: "meaning", parts: ["app", "daemon"] }] } };
  const plugin = { ...wordMeaning, id: "wm", genre: "devtools", wasm: appSpec };
  const root = wasmRepo({ wm: plugin });
  assert.deepEqual(problems(root), []);
  // The crate has no feature app: app.wasm is never built.
  write(root, { "wm/Cargo.toml": '[package]\nname = "gasho-plugin-wm"\n\n[features]\ndaemon = []\n' });
  assert.deepEqual(problems(root), ["wm/Cargo.toml: it has no feature app, so wasm.app (app.wasm) is not built"]);
  // Not a component's file.
  const rewrite = (wasm: object) => fs.writeFileSync(path.join(root, "wm", "gasho-plugin.json"), JSON.stringify({ ...plugin, wasm: { ...appSpec, ...wasm } }));
  rewrite({ app: "app.js" });
  assert.deepEqual(problems(root), ["wm/gasho-plugin.json: wasm.app must name a .wasm file inside the plugin's folder"]);
  rewrite({ app: "../app.wasm" });
  assert.deepEqual(problems(root), ["wm/gasho-plugin.json: wasm.app must name a .wasm file inside the plugin's folder"]);
  // No app part, while a view names it.
  rewrite({ app: undefined });
  assert.deepEqual(problems(root), ["wm/gasho-plugin.json: wasm.contributes.answerSelection.meaning names the part app, which wasm does not give"]);
  // In dist/, app.wasm is there.
  assert.deepEqual(checkManifest(plugin, { files: new Set(["gasho-plugin.json", "web.js", "web.css", "daemon.js", "daemon.wasm"]) }), [
    "wasm.app names app.wasm, which is not there: run npm run build first",
  ]);
});

test("a component that is not of its part's world, or not a component, stops the release", () => {
  const root = wasmRepo({ "word-meaning": { ...wordMeaning, genre: "devtools" } });
  commit(root);
  build(root, "word-meaning");
  fs.writeFileSync(path.join(root, "word-meaning", "dist", "app.wasm"), component("app-plugin"));
  const dist = path.join(root, "word-meaning", "dist", "daemon.wasm");
  fs.writeFileSync(dist, component("hub-plugin"));
  assert.throws(() => release(options(root, github([]), [], true)), /word-meaning\/dist\/daemon\.wasm: it is not a component of the world gasho:plugin\/daemon-plugin/);
  fs.writeFileSync(dist, component(undefined));
  assert.throws(() => release(options(root, github([]), [], true)), /word-meaning\/dist\/daemon\.wasm: it is not a component/);
  fs.writeFileSync(dist, "not wasm");
  assert.throws(() => release(options(root, github([]), [], true)), /word-meaning\/dist\/daemon\.wasm: it is not a component/);
});

// The hub part (4rtofl/Gasho.Epic#1176): session-list-rewind, the first plugin with a hub.wasm.

/** session-list-rewind's gasho-plugin.json, the first plugin with a hub part. */
const sessionListRewind = JSON.parse(fs.readFileSync(path.resolve(import.meta.dirname, "..", "..", "session-list-rewind", "gasho-plugin.json"), "utf8")) as CheckedManifest;

test("session-list-rewind has a hub part only, which draws the sidebar's session list, beside its web.js", () => {
  assert.equal(sessionListRewind.web?.js, "web.js");
  assert.deepEqual(sessionListRewind.wasm && { api: sessionListRewind.wasm.api, daemon: sessionListRewind.wasm.daemon, hub: sessionListRewind.wasm.hub, app: sessionListRewind.wasm.app }, {
    api: "2.2",
    daemon: undefined,
    hub: "hub.wasm",
    app: undefined,
  });
  assert.deepEqual(Object.keys(sessionListRewind.wasm?.contributes ?? {}), ["sessionCategories"]);
  assert.deepEqual(checkManifest(sessionListRewind), []);
});

test("check.ts fails a plugin whose wasm.hub names no file there, or whose hub contributions have no wasm.hub", () => {
  const slr = { ...sessionListRewind, id: "slr", genre: "devtools" };
  const root = wasmRepo({ slr });
  assert.deepEqual(problems(root), []);
  const rewrite = (wasm: object) => fs.writeFileSync(path.join(root, "slr", "gasho-plugin.json"), JSON.stringify({ ...slr, wasm: { ...slr.wasm, ...wasm } }));
  rewrite({ hub: "hub.js" });
  assert.deepEqual(problems(root), ["slr/gasho-plugin.json: wasm.hub must name a .wasm file inside the plugin's folder"]);
  rewrite({ hub: "../hub.wasm" });
  assert.deepEqual(problems(root), ["slr/gasho-plugin.json: wasm.hub must name a .wasm file inside the plugin's folder"]);
  // The sidebar's lists belong to the hub part: without it, nothing draws them.
  rewrite({ hub: undefined, daemon: "daemon.wasm" });
  assert.deepEqual(problems(root), ["slr/gasho-plugin.json: wasm.contributes.sessionCategories.session-categories is drawn by the part hub, which wasm does not give"]);
  // The component is built from the plugin's crate, with the feature hub: without it, there is no file.
  rewrite({});
  write(root, { "slr/Cargo.toml": '[package]\nname = "gasho-plugin-slr"\n\n[features]\ndaemon = []\n' });
  assert.deepEqual(problems(root), ["slr/Cargo.toml: it has no feature hub, so wasm.hub (hub.wasm) is not built"]);
  // In dist/, hub.wasm is there.
  assert.deepEqual(checkManifest(sessionListRewind, { files: new Set(["gasho-plugin.json", "web.js"]) }), ["wasm.hub names hub.wasm, which is not there: run npm run build first"]);
});

test("checkManifest checks the hub part's lists, one item each of the place's id, and its settings of scope hub only", () => {
  const slr = (wasm: object) => checkManifest({ ...sessionListRewind, wasm: { ...sessionListRewind.wasm, ...wasm } });
  assert.deepEqual(slr({ contributes: { sessionCategories: [{ id: "sessions" }] } }), ["wasm.contributes.sessionCategories must have one item, of the id session-categories"]);
  assert.deepEqual(slr({ contributes: { worktreeGroupings: [{ id: "worktree-groupings" }, { id: "b" }] } }), ["wasm.contributes.worktreeGroupings must have one item, of the id worktree-groupings"]);
  assert.deepEqual(slr({ contributes: { sidebarBadges: [{ id: "sidebar-badges" }] } }), []);
  assert.deepEqual(slr({ contributes: { sessionCategories: [{ id: "session-categories", hideSessionTabs: "yes" }] } }), [
    "wasm.contributes.sessionCategories.session-categories.hideSessionTabs is true or false, only for sessionCategories",
  ]);
  assert.deepEqual(slr({ contributes: { sidebarBadges: [{ id: "sidebar-badges", hideSessionTabs: true }] } }), [
    "wasm.contributes.sidebarBadges.sidebar-badges.hideSessionTabs is true or false, only for sessionCategories",
  ]);
  const setting = (scope: string) => ({ type: "boolean", scope, label: "x" });
  assert.deepEqual(slr({ settings: { flat: setting("hub") } }), []);
  assert.deepEqual(slr({ settings: { flat: setting("server") } }), ["wasm.settings.flat.scope must be hub"]);
  assert.deepEqual(slr({ hub: undefined, daemon: "daemon.wasm", contributes: undefined, settings: { flat: setting("hub") } }), ["wasm.settings is read by the hub part, which wasm does not give (wasm.hub)"]);
  assert.deepEqual(checkManifest({ ...sessionListRewind, settings: { flat: setting("server") }, wasm: { ...sessionListRewind.wasm, settings: { flat: setting("hub") } } }), [
    "wasm.settings.flat is in settings too: give the settings names of their own",
  ]);
  // A Gasho server of plugin API 1 refuses a scope it does not know in the settings it reads.
  assert.deepEqual(checkManifest({ ...sessionListRewind, settings: { flat: setting("hub") } }), ["settings.flat.scope must be browser or server"]);
});

test("--dry-run says it would put session-list-rewind's hub.wasm of the world hub-plugin@2.2 in its file, with its web.js", () => {
  const root = wasmRepo({ "session-list-rewind": { ...sessionListRewind, genre: "devtools" } });
  commit(root);
  build(root, "session-list-rewind");
  const dist = path.join(root, "session-list-rewind", "dist", "hub.wasm");
  fs.writeFileSync(dist, component("hub-plugin"));
  const log: string[] = [];
  release(options(root, github([]), log, true));
  const v = sessionListRewind.version.replaceAll(".", "\\.");
  assert.match(log[0] ?? "", new RegExp(`^session-list-rewind ${v}: would release session-list-rewind-${v}\\.tgz \\(\\d+ bytes\\) as session-list-rewind-v${v}, with hub\\.wasm \\(world gasho:plugin/hub-plugin@2\\.2, \\d+ bytes\\)$`));
  const catalog = JSON.parse(log[1]?.replace(/^catalog\.json: would be\n/, "") ?? "") as Catalog;
  assert.deepEqual(catalog.plugins[0]?.wasm, { api: "2.2" });
  // A hub.wasm of another world stops it.
  fs.writeFileSync(dist, component("daemon-plugin"));
  assert.throws(() => release(options(root, github([]), [], true)), /session-list-rewind\/dist\/hub\.wasm: it is not a component of the world gasho:plugin\/hub-plugin/);
});

test("entryOf lists the api, permissions and commands of wasm, and nothing of it without wasm", () => {
  const e = entryOf({ ...manifest, wasm: { ...wasmSpec, permissions: undefined, commands: undefined } } as CheckedManifest, { sha256: "", size: 1 });
  assert.deepEqual(e.wasm, { api: "2.0" });
  assert.equal("wasm" in entryOf(manifest, { sha256: "", size: 1 }), false);
});

test("the catalog says a plugin has a daemon part when it has a daemon.js or a wasm.daemon, not when it has a hub part or a theme alone", () => {
  const daemon = (m: CheckedManifest) => entryOf(m, { sha256: "", size: 1 }).daemon;
  assert.equal(daemon(manifest), true);
  assert.equal(daemon(rustOnly({ hub: undefined })), true);
  assert.equal(daemon(rustOnly()), true);
  assert.equal(daemon(rustOnly({ daemon: undefined })), false);
  assert.equal(daemon({ id: "dark", name: "Dark", version: "1.0.0", genre: "devtools", api: "1.6", theme: { background: "#000" } } as CheckedManifest), false);
});

test("a plugin may have components alone, and methods for its daemon part or its hub part", () => {
  const methods = { list: { kind: "read" } };
  assert.deepEqual(checkManifest(rustOnly()), []);
  assert.deepEqual(checkManifest({ ...rustOnly(), methods }), []);
  assert.deepEqual(checkManifest({ ...rustOnly({ daemon: undefined }), methods }), []);
  assert.deepEqual(checkManifest({ ...rustOnly({ daemon: undefined, hub: undefined, app: "app.wasm" }), methods }), ["methods needs daemon, wasm.daemon or wasm.hub"]);
  const root = wasmRepo({ "word-meaning": rustOnly() });
  // There is no TypeScript in it, and so no types to check.
  fs.writeFileSync(path.join(root, "word-meaning", "package.json"), JSON.stringify({ scripts: { build: "node ../scripts/wasm.ts build" } }));
  assert.deepEqual(problems(root), []);
});

test("the api of a plugin without a web.js or a daemon.js may be 2.N: that of its wasm, or any of a theme's; the catalog has the same", () => {
  const rust = (api: string, more: object = {}) => checkManifest({ ...rustOnly({ api: "2.2" }), api, ...more });
  assert.deepEqual(rust("2.2"), []);
  assert.deepEqual(rust("1.30"), []);
  assert.deepEqual(rust("2.2", { methods: { list: { kind: "read" } } }), []);
  for (const other of ["2.1", "2.3"]) assert.deepEqual(rust(other), [`api ${other} must be that of wasm (2.2)`]);
  assert.deepEqual(rust("3.0"), ["api 3.0 is not of the plugin API 1 or 2"]);
  // The permissions of the plugin API 1 have their place here too: terminal, of 1.22, is before 2.0.
  assert.deepEqual(rust("2.2", { permissions: ["terminal", "session.launch"] }), []);
  const old = { web: { js: "web.js" }, daemon: { js: "daemon.js" } };
  for (const [name, value] of Object.entries(old)) assert.deepEqual(rust("2.2", { [name]: value }), [`${name} is of the plugin API 1: with it, api must be 1.N`]);
  // A theme alone: 2.0 is later than 1.6, which brought themes.
  const theme = { id: "dark", name: "Dark", version: "1.0.0", api: "2.0", theme: { background: "#000" } };
  assert.deepEqual(checkManifest(theme), []);
  assert.deepEqual(checkManifest({ ...theme, theme: undefined }), ["give web, daemon, theme or wasm (or several)"]);
  assert.equal(entryOf({ ...rustOnly({ api: "2.2" }), api: "2.2" } as CheckedManifest, { sha256: "", size: 1 }).api, "2.2");
});

test("npm run build makes the dist/ of a plugin with components alone by itself, without a .js, and it passes the checks of a release", () => {
  const m = rustOnly();
  const root = wasmRepo({ "word-meaning": m });
  // cargo: gives the component of the part it is asked for.
  const bin = fs.mkdtempSync(path.join(os.tmpdir(), "gasho-plugins-bin-"));
  for (const part of ["daemon", "hub"]) fs.writeFileSync(path.join(bin, `${part}.wasm`), component(`${part}-plugin`));
  const out = path.join(root, "target", "wasm32-wasip3", "release");
  const script = `#!/bin/sh\nfor part; do :; done\nmkdir -p "${out}" && cp "${bin}/$part.wasm" "${out}/gasho_plugin_word_meaning.wasm"\n`;
  fs.writeFileSync(path.join(bin, "cargo"), script, { mode: 0o755 });
  const dist = path.join(root, "word-meaning", "dist");
  // What a build before left.
  write(root, { "word-meaning/dist/web.js": "old", "word-meaning/dist/assets/old.js": "old", "word-meaning/dist/gasho-plugin.json": "{}" });
  const before = process.env.PATH;
  process.env.PATH = `${bin}${path.delimiter}${before ?? ""}`;
  try {
    buildComponents(root, "word-meaning");
  } finally {
    process.env.PATH = before;
  }
  assert.deepEqual(fs.readdirSync(dist, { recursive: true }).sort(), ["daemon.wasm", "gasho-plugin.json", "hub.wasm"]);
  // As gasho-plugin build writes it.
  assert.equal(fs.readFileSync(path.join(dist, "gasho-plugin.json"), "utf8"), `${JSON.stringify(m, null, 2)}\n`);
  const built = checkBuilt(root, "word-meaning", m);
  assert.ok("components" in built, JSON.stringify(built));
  assert.deepEqual(built.components.map((c) => c.file), ["daemon.wasm", "hub.wasm"]);
});
