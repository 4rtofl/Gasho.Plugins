// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Releases the plugins whose version has no release yet, and remakes the catalog that Gasho's plugins screen reads
// (Gasho's docs/plugins.md, P10). For each plugin (a workspace with a gasho-plugin.json), the release
// <id>-v<version> holds <id>-<version>.tgz, the files of its dist/ (and its LICENSE, when its folder has one). The
// release "catalog" holds catalog.json, the newest version of every plugin with the SHA-256 of its file, and the genres
// of genres.json, which the plugins screen lists the plugins by. Releases of older versions stay. Every plugin names one
// of the genres (checkPlugins, which scripts/check.ts runs on every pull request).
//
// A version released before keeps its file: its entry in the catalog is made from the gasho-plugin.json in that file,
// apart from its genre, which is the one gasho-plugin.json names now (a new genre needs no new version). When the
// plugin's folder has changed since that release, the change is not released until the version goes up, and it says so
// (a warning). A version older than one released already is an error, so that the catalog never goes back.
//
// Plugins are released only from the commit that Gasho.Epic's main points at (its submodule Gasho.Plugins, the gitlink),
// so that a pull request merged into main is released once the pull request of Gasho.Epic that takes it in is merged.
// `node scripts/release.ts gitlink` prints that commit, read from $GASHO_GITLINK_URL (readGitlink).
// .github/workflows/release.yml, when started (workflow_dispatch, every 15 minutes by the Worker of Gasho.Epic's
// infra/release-trigger), checks out that commit, checks and builds it, and runs this script of main on it with --root,
// with gh logged in (GH_TOKEN). It reads the gitlink again: once it has moved on from the commit checked out, or when
// it cannot be read, nothing is released. The releases are tagged at that commit; nothing is pushed to main. Whether a
// released plugin changed since is told from its tag to that commit; a plugin whose newest release is tagged at a
// commit that is not one of its ancestors (a release made before this way, from a commit of main that Gasho.Epic does
// not point at yet) is not released from it, and the catalog keeps that release. On pull requests and pushes to main it
// runs with --dry-run: it then changes nothing, and only says what it would release. Run it by hand with --dry-run to
// see what it would do.
//
// `node scripts/release.ts pack <out>` writes, from a built tree (npm ci and npm run build), what the releases would hold
// if every plugin were released at its version now, for Gasho.Epic's staging (its scripts/staging/build.sh), whose
// stand-in for gh answers `gh release download <release> --pattern <file>` with <out>/<release>/<file> (pack). It uses
// neither gh, the network nor git.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { isDeepStrictEqual } from "node:util";
import { crateFeatures, crateVersion, hasWasmTools, inspectComponent, PARTS, workspaceMembers, type Inspected } from "./component.ts";
import { checkManifest, compareVersions, ID_RE, VERSION_RE } from "./manifest.ts";

export interface Manifest {
  id: string;
  name: string;
  version: string;
  description?: string;
  /** The id of its genre, one of genres.json. */
  genre?: string;
  api: string;
  permissions?: string[];
  web?: { js: string; css?: string };
  daemon?: { js: string };
  /** Its parts of plugin API 2 (WebAssembly components), beside those of plugin API 1 while plugins move to it. */
  wasm?: WasmSpec;
}

/** gasho-plugin.json `wasm` (Gasho.Daemon's PluginWasmSpec). */
export interface WasmSpec {
  /** The plugin API 2 its components are built for ("2.1"). */
  api: string;
  /** Its components, relative to its dist/. */
  daemon?: string;
  hub?: string;
  app?: string;
  /** The permissions of plugin API 2 only ("process"). */
  permissions?: string[];
  /** The commands "process" may run. */
  commands?: string[];
  contributes?: Record<string, { id: string; label?: string; icon?: string; parts?: string[]; extensions?: string[]; machines?: "pick" | "each"; hideSessionTabs?: boolean }[]>;
  /** The settings of scope "hub", which the hub part reads (hub-host.settings): apart from `settings`, whose scopes a Gasho server of plugin API 1 checks. */
  settings?: Record<string, unknown>;
}

/** A manifest that passed checkPlugins: it names a genre of genres.json. */
export type CheckedManifest = Manifest & { genre: string };

/** A genre of genres.json. Gasho's plugins screen shows its name on the cards and lists the plugins by genre. */
export interface Genre {
  /** Like a plugin's id: 2-32 of a-z, 0-9 and "-", starting with a letter. */
  id: string;
  /** Its name on the plugins screen (up to 40 characters). */
  name: string;
  /** Which plugins it is for, for those who write one. */
  description: string;
}

/** One plugin of catalog.json (Gasho's CatalogPlugin). */
export interface CatalogEntry {
  id: string;
  name: string;
  version: string;
  description?: string;
  genre: string;
  api: string;
  permissions: string[];
  /** Whether it has a part that runs on the working servers: a daemon.js or a daemon.wasm. */
  daemon: boolean;
  release: string;
  file: string;
  sha256: string;
  size: number;
  /** Its parts of plugin API 2, for the screen to show before it is installed (what "process" may run). */
  wasm?: { api: string; permissions?: string[]; commands?: string[] };
}

export interface Catalog {
  repo: string;
  updatedAt: string;
  /** The genres in the order of genres.json, by id and name (Gasho's PluginGenre). */
  genres: { id: string; name: string }[];
  plugins: CatalogEntry[];
}

/** A plugin's folder, from the root of the repository, and its manifest. */
export interface PluginFolder {
  folder: string;
  manifest: CheckedManifest;
}

/** Something not right in a file (from the root of the repository), for scripts/check.ts to point at. */
export interface Problem {
  file: string;
  message: string;
}

/** A plugin whose folder changed since its version was released: the change is not released until the version goes up. */
export interface Unreleased {
  folder: string;
  id: string;
  version: string;
  /** The files that changed, from the root of the repository. */
  files: string[];
}

/** Where the gitlink is read from when $GASHO_GITLINK_URL is not set: GitHub's API gives it as the submodule's sha. */
export const GITLINK_URL = "https://api.github.com/repos/4rtofl/Gasho.Epic/contents/Gasho.Plugins";
const SHA_RE = /^[0-9a-f]{40}$/;

/**
 * The commit that Gasho.Epic's main points at, read from `url`: http(s) (GitHub's API, the sha of the JSON it gives;
 * with `token`, sent as its Authorization), or file: (a file holding the sha, or JSON with the sha). Throws when it
 * cannot be read or is not a commit's sha.
 */
export async function readGitlink(url: string, token?: string): Promise<string> {
  const u = new URL(url);
  let text: string;
  if (u.protocol === "file:") text = fs.readFileSync(u, "utf8");
  else if (u.protocol === "http:" || u.protocol === "https:") {
    const res = await fetch(u, {
      headers: { accept: "application/vnd.github+json", "user-agent": "gasho-plugins-release", ...(token ? { authorization: `Bearer ${token}` } : {}) },
    });
    if (!res.ok) throw new Error(`the gitlink: ${url} gave ${res.status} ${res.statusText}`);
    text = await res.text();
  } else throw new Error(`the gitlink: ${url} is neither http(s) nor file:`);
  const trimmed = text.trim();
  let sha: unknown = trimmed;
  if (!SHA_RE.test(trimmed)) {
    try {
      sha = (JSON.parse(trimmed) as { sha?: unknown } | null)?.sha;
    } catch {
      sha = undefined;
    }
  }
  if (typeof sha !== "string" || !SHA_RE.test(sha)) throw new Error(`the gitlink: ${url} gave no commit's sha`);
  return sha;
}

export const CATALOG_RELEASE = "catalog";
const CATALOG_FILE = "catalog.json";
/** A new catalog.json is uploaded under this name first, and takes the name catalog.json once it is there. */
const NEXT_CATALOG_FILE = "catalog-next.json";
export const releaseOf = (m: Manifest) => `${m.id}-v${m.version}`;
export const fileOf = (m: Manifest) => `${m.id}-${m.version}.tgz`;

/** The catalog's entry for a plugin's file. */
export function entryOf(m: CheckedManifest, file: { sha256: string; size: number }): CatalogEntry {
  return {
    id: m.id,
    name: m.name,
    version: m.version,
    ...(m.description ? { description: m.description } : {}),
    genre: m.genre,
    api: m.api,
    permissions: m.permissions ?? [],
    daemon: Boolean(m.daemon || m.wasm?.daemon),
    release: releaseOf(m),
    file: fileOf(m),
    sha256: file.sha256,
    size: file.size,
    ...(m.wasm
      ? {
          wasm: {
            api: m.wasm.api,
            ...(m.wasm.permissions ? { permissions: m.wasm.permissions } : {}),
            ...(m.wasm.commands ? { commands: m.wasm.commands } : {}),
          },
        }
      : {}),
  };
}

/** Whether two catalogs list the same genres and plugins (when they were made aside). */
export function sameCatalog(a: Catalog | undefined, b: Catalog): boolean {
  return (
    a !== undefined &&
    a.repo === b.repo &&
    // A catalog made before genres has none.
    JSON.stringify(a.genres ?? []) === JSON.stringify(b.genres) &&
    JSON.stringify(a.plugins) === JSON.stringify(b.plugins)
  );
}

/** A workflow command's message, escaped (GitHub Actions' ::error and ::warning). */
const escape = (s: string) => s.replace(/%/g, "%25").replace(/\r/g, "%0D").replace(/\n/g, "%0A");

/** A problem as an annotation of GitHub Actions on its file, titled with the file's name. */
export function annotation(level: "error" | "warning", p: Problem): string {
  const property = (s: string) => escape(s).replace(/:/g, "%3A").replace(/,/g, "%2C");
  return `::${level} file=${property(p.file)},title=${property(path.posix.basename(p.file))}::${escape(p.message)}`;
}

/** The warning on a plugin changed since its release, on its gasho-plugin.json. */
export function unreleasedWarning(u: Unreleased): Problem {
  const shown = u.files.slice(0, 5).join(", ") + (u.files.length > 5 ? ` and ${u.files.length - 5} more` : "");
  return {
    file: `${u.folder}/gasho-plugin.json`,
    message: `${u.id} ${u.version} is released, and ${u.files.length} file(s) of ${u.folder} changed since (${shown}): they are not released until its version goes up`,
  };
}

/** The table of the plugins changed since their release, for the summary of the job (GITHUB_STEP_SUMMARY). */
export function unreleasedSummary(list: Unreleased[]): string {
  return [
    "## 公開していない変更",
    "",
    "次のプラグインは、公開した版のあとにフォルダーのファイルが変わっていますが、版が同じなので公開しません。公開するときは、`gasho-plugin.json` の `version` を上げます。",
    "",
    "| プラグイン | 公開済みの版 | 変わったファイル |",
    "|---|---|---|",
    ...list.map((u) => `| ${u.id} | ${u.version} | ${u.files.map((f) => `\`${f}\``).join("<br>")} |`),
    "",
  ].join("\n");
}

/** The genres of genres.json, in its order; throws when it is not right. */
export function readGenres(root: string): Genre[] {
  const raw = JSON.parse(fs.readFileSync(path.join(root, "genres.json"), "utf8")) as unknown;
  if (!Array.isArray(raw) || raw.length === 0) throw new Error("genres.json: list the genres in an array");
  const seen = new Set<string>();
  return raw.map((g: Partial<Genre> | null, i) => {
    const where = `genres.json: genre ${i + 1}${typeof g?.id === "string" ? ` (${g.id})` : ""}`;
    if (typeof g?.id !== "string" || !ID_RE.test(g.id)) throw new Error(`${where}: id must be 2-32 of a-z, 0-9 and -, starting with a letter`);
    if (seen.has(g.id)) throw new Error(`${where}: the id is there twice`);
    seen.add(g.id);
    if (typeof g.name !== "string" || !g.name.trim() || g.name.length > 40) throw new Error(`${where}: name must be 1-40 characters`);
    if (typeof g.description !== "string" || !g.description.trim()) throw new Error(`${where}: give a description of the plugins it is for`);
    return { id: g.id, name: g.name, description: g.description };
  });
}

/** Whether a plugin's package.json has the script that `npm run typecheck` runs in every workspace that has it. */
function hasTypecheck(root: string, folder: string): boolean {
  try {
    const pkg = JSON.parse(fs.readFileSync(path.join(root, folder, "package.json"), "utf8")) as { scripts?: Record<string, unknown> };
    return typeof pkg.scripts?.typecheck === "string";
  } catch {
    return false;
  }
}

/**
 * Checks the plugins of the workspace, each folder of `workspaces` that has a gasho-plugin.json: by the rules of the Gasho
 * server (checkManifest), its id is the folder's name, and it names a genre of genres.json. A plugin with sources (web or
 * daemon) has a typecheck script. A folder with a gasho-plugin.json that is not a workspace is a problem too: it would be
 * neither built nor checked. A plugin in a folder inside another (sdk/gallery) is a sample: it is built and checked the
 * same, and never released, nor in the catalog. Gives the plugins, the samples and every problem found.
 */
export function checkPlugins(root: string): { plugins: PluginFolder[]; samples: PluginFolder[]; problems: Problem[] } {
  let genres: Genre[];
  try {
    genres = readGenres(root);
  } catch (e) {
    return { plugins: [], samples: [], problems: [{ file: "genres.json", message: e instanceof Error ? e.message.replace(/^genres\.json: /, "") : String(e) }] };
  }
  const ids = genres.map((g) => g.id);
  const pkg = JSON.parse(fs.readFileSync(path.join(root, "package.json"), "utf8")) as { workspaces?: string[] };
  const workspaces = pkg.workspaces ?? [];
  const problems: Problem[] = [];
  const all = workspaces.flatMap((folder): PluginFolder[] => {
    const file = `${folder}/gasho-plugin.json`;
    if (!fs.existsSync(path.join(root, file))) return [];
    let manifest: Manifest;
    try {
      manifest = JSON.parse(fs.readFileSync(path.join(root, file), "utf8")) as Manifest;
    } catch (e) {
      problems.push({ file, message: `it is not JSON (${e instanceof Error ? e.message : String(e)})` });
      return [];
    }
    const found = checkManifest(manifest, { folder: path.basename(folder), genres: ids });
    problems.push(...found.map((message) => ({ file, message })));
    if (found.length === 0) problems.push(...crateProblems(root, folder, manifest));
    if ((manifest.web !== undefined || manifest.daemon !== undefined) && !hasTypecheck(root, folder)) {
      problems.push({ file: `${folder}/package.json`, message: `it has no "typecheck" script, so npm run typecheck does not check the types of ${folder}` });
    }
    return found.length === 0 ? [{ folder, manifest: manifest as CheckedManifest }] : [];
  });
  for (const entry of fs.readdirSync(root, { withFileTypes: true })) {
    if (!entry.isDirectory() || entry.name.startsWith(".") || entry.name === "node_modules" || workspaces.includes(entry.name)) continue;
    if (fs.existsSync(path.join(root, entry.name, "gasho-plugin.json"))) {
      problems.push({ file: `${entry.name}/gasho-plugin.json`, message: `${entry.name} is not in the workspaces of package.json, so it is neither built nor released` });
    }
  }
  const isSample = (p: PluginFolder) => p.folder.includes("/");
  return { plugins: all.filter((p) => !isSample(p)), samples: all.filter(isSample), problems };
}

/**
 * What keeps the components of a plugin (gasho-plugin.json `wasm`) from being built: each is built from the crate of
 * its folder, a member of the root's Cargo workspace, with the feature of its part (scripts/component.ts), and the
 * crate's version is the plugin's.
 */
function crateProblems(root: string, folder: string, m: Manifest): Problem[] {
  const parts = PARTS.filter((p) => m.wasm?.[p]);
  if (parts.length === 0) return [];
  const cargo = path.join(root, folder, "Cargo.toml");
  if (!fs.existsSync(cargo)) {
    return parts.map((p) => ({ file: `${folder}/gasho-plugin.json`, message: `wasm.${p} names ${m.wasm?.[p]}, but ${folder} has no Cargo.toml to build it from` }));
  }
  const text = fs.readFileSync(cargo, "utf8");
  const problems: Problem[] = [];
  let workspace = "";
  try {
    workspace = fs.readFileSync(path.join(root, "Cargo.toml"), "utf8");
  } catch {
    // No workspace: the problem below.
  }
  if (!workspaceMembers(workspace).includes(folder)) {
    problems.push({ file: `${folder}/Cargo.toml`, message: `${folder} is not in the members of the workspace of Cargo.toml, so it is neither built nor checked` });
  }
  const features = crateFeatures(text);
  for (const p of parts) {
    if (!features.includes(p)) problems.push({ file: `${folder}/Cargo.toml`, message: `it has no feature ${p}, so wasm.${p} (${m.wasm?.[p]}) is not built` });
  }
  const version = crateVersion(text);
  if (version !== undefined && version !== m.version) {
    problems.push({ file: `${folder}/Cargo.toml`, message: `its version ${version} is not that of gasho-plugin.json (${m.version}): give both the same` });
  }
  return problems;
}

/** The plugins of the workspace (checkPlugins); throws when any of them is not right. */
export function readPlugins(root: string): PluginFolder[] {
  const { plugins, problems } = checkPlugins(root);
  if (problems.length > 0) throw new Error(problems.map((p) => `${p.file}: ${p.message}`).join("\n"));
  return plugins;
}

const sha256 = (data: Buffer) => createHash("sha256").update(data).digest("hex");

/** The files of a folder, relative to it, with "/". */
function filesOf(dir: string): string[] {
  return fs
    .readdirSync(dir, { recursive: true, withFileTypes: true })
    .filter((d) => d.isFile())
    .map((d) => path.relative(dir, path.join(d.parentPath, d.name)).split(path.sep).join("/"));
}

/**
 * tar's arguments for `out`, the files of `dir`, named alike on every run. GNU tar (GitHub Actions) also sorts them;
 * the tar of macOS (bsdtar) takes neither --sort nor --owner, and makes only the archive of --dry-run.
 */
function tarArgs(gnu: boolean, out: string, dir: string): string[] {
  return gnu
    ? ["-czf", out, "-C", dir, "--sort=name", "--owner=0", "--group=0", "--numeric-owner", "."]
    : ["-czf", out, "-C", dir, "--uid", "0", "--gid", "0", "--numeric-owner", "--no-mac-metadata", "."];
}

/** Whether tar is GNU tar, found on the first file made. */
interface Tar {
  gnu?: boolean;
}

/** The components of a plugin's dist/, as inspectComponent found them. */
type Components = (Inspected & { file: string })[];

/**
 * Checks what npm run build made of a plugin, its dist/: it is the build of its gasho-plugin.json, `m`, the files that
 * names are there, and each component is of its part's world, and of no newer plugin API than wasm.api. Gives the
 * components, or the problems.
 */
export function checkBuilt(
  root: string,
  folder: string,
  m: CheckedManifest,
  /** Without wasm-tools, the components are not checked (pack, for Gasho.Epic's staging); a release needs it. */
  check: "always" | "with-wasm-tools" = "always",
): { components: Components } | { problems: string[] } {
  const dist = path.join(root, folder, "dist");
  let built: unknown;
  try {
    built = JSON.parse(fs.readFileSync(path.join(dist, "gasho-plugin.json"), "utf8"));
  } catch {
    built = undefined;
  }
  if (!isDeepStrictEqual(built, m)) return { problems: [`${folder}/dist is not the build of ${folder}/gasho-plugin.json: run npm run build first`] };
  const wrong = checkManifest(built, { folder: path.basename(folder), files: new Set(filesOf(dist)) });
  if (wrong.length > 0) return { problems: wrong.map((w) => `${folder}/dist/gasho-plugin.json: ${w}`) };
  const components: Components = [];
  const problems: string[] = [];
  const inspect = check === "always" || hasWasmTools();
  for (const part of PARTS) {
    const file = m.wasm?.[part];
    if (!m.wasm || !file || !inspect) continue;
    const inspected = inspectComponent(path.join(dist, file), part, m.wasm.api, path.join(root, "wit"), m.wasm.permissions);
    if ("problem" in inspected) problems.push(`${folder}/dist/${file}: ${inspected.problem}`);
    else components.push({ ...inspected, file });
  }
  return problems.length > 0 ? { problems } : { components };
}

/**
 * Makes the file of a plugin, `out`: the tgz of its dist/, and of its LICENSE when its folder has one. `work` is a
 * temporary folder to gather the files in. Gives the SHA-256 and size of the file, or the problems that keep it from being
 * made (checkBuilt).
 */
function makeFile(
  root: string,
  folder: string,
  m: CheckedManifest,
  work: string,
  out: string,
  tar: Tar,
  check: "always" | "with-wasm-tools" = "always",
): { sha256: string; size: number; components: Components } | { problems: string[] } {
  const checked = checkBuilt(root, folder, m, check);
  if ("problems" in checked) return checked;
  const files = path.join(work, "files", m.id);
  fs.cpSync(path.join(root, folder, "dist"), files, { recursive: true });
  // An upstream license (the themes') goes with the files.
  if (fs.existsSync(path.join(root, folder, "LICENSE"))) fs.copyFileSync(path.join(root, folder, "LICENSE"), path.join(files, "LICENSE"));
  tar.gnu ??= execFileSync("tar", ["--version"], { encoding: "utf8" }).includes("GNU tar");
  execFileSync("tar", tarArgs(tar.gnu, out, files));
  const data = fs.readFileSync(out);
  return { sha256: sha256(data), size: data.length, components: checked.components };
}

/** The components of a file, as the log says them. */
const componentsOf = (components: Components) =>
  components.length === 0 ? "" : `, with ${components.map((c) => `${c.file} (world ${c.world}, ${c.size} bytes)`).join(", ")}`;

/**
 * The files of `folder` that changed from its release `tag` (the commit it was made at) to HEAD, but for its README.md,
 * test/ and the tests of src/, which are not in its file. Only those: a build can take in other files as text (the
 * kanban's daemon.js has kanban/plugins/, with its .md and tests). Its gasho-plugin.json counts when it is not the one in
 * the released file, but for its genre, which only the catalog has. Undefined when git does not have the tag.
 */
function changesSince(root: string, folder: string, tag: string, released: Manifest, current: Manifest): string[] | undefined {
  const git = (args: string[]) => execFileSync("git", ["-C", root, ...args], { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
  try {
    git(["rev-parse", "--verify", "--quiet", `refs/tags/${tag}^{commit}`]);
  } catch {
    return undefined;
  }
  const files = git([
    "diff", "--name-only", `refs/tags/${tag}`, "HEAD", "--", folder,
    `:(exclude)${folder}/gasho-plugin.json`,
    `:(exclude)${folder}/README.md`,
    `:(exclude)${folder}/test`,
    `:(exclude,glob)${folder}/src/**/*.test.ts`,
  ]).split("\n").filter(Boolean);
  const { genre: _a, ...was } = released;
  const { genre: _b, ...now } = current;
  return isDeepStrictEqual(was, now) ? files : [`${folder}/gasho-plugin.json`, ...files];
}

/**
 * Whether HEAD gives `folder` a lower version than its first parent does: for a pull request's merge commit, its base.
 * True without a first parent, or when it has no such plugin: the version is then HEAD's own.
 */
function lowersVersion(root: string, folder: string, version: string): boolean {
  let parent: unknown;
  try {
    parent = JSON.parse(execFileSync("git", ["-C", root, "show", `HEAD^1:${folder}/gasho-plugin.json`], { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }));
  } catch {
    return true;
  }
  const was = (parent as Manifest).version;
  return typeof was !== "string" || !VERSION_RE.test(was) || compareVersions(version, was) < 0;
}

/** A release as GitHub's REST API gives it (GET /repos/{owner}/{repo}/releases). */
interface ApiRelease {
  id: number;
  tag_name: string;
  draft: boolean;
  assets: { id: number; name: string }[];
}

export interface ReleaseOptions {
  /** The root of the repository of plugins. */
  root: string;
  /** owner/name, given to gh as --repo. */
  repo: string;
  /**
   * The commit Gasho.Epic's main points at now (readGitlink), which a release needs: it releases only when `root` is
   * checked out at it, and tags the new releases there.
   */
  gitlink?: string;
  /** Says what it would release and how the catalog would be, and changes nothing. */
  dry: boolean;
  /**
   * A folder to copy the files it releases into, for release.yml to attest their build (actions/attest-build-provenance)
   * once they are released.
   */
  keep?: string;
  /** Runs gh with these arguments and gives its stdout; throws when gh fails. */
  gh: (args: string[]) => string;
  log: (line: string) => void;
}

/**
 * Releases the plugins whose version has no release yet, and uploads catalog.json again when it changes. Gives the
 * plugins changed since their release, and the warnings of a dry run. Throws, before releasing anything, when a plugin
 * cannot be released.
 */
export function release(o: ReleaseOptions): { unreleased: Unreleased[]; warnings: Problem[] } {
  const { root, repo, gitlink, dry, log } = o;
  const git = (args: string[]) => execFileSync("git", ["-C", root, ...args], { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
  // gh api takes the repository in its path.
  const gh = (args: string[]) => o.gh(args[0] === "api" ? args : [...args, "--repo", repo]);
  const releases = (JSON.parse(gh(["api", `repos/${repo}/releases?per_page=100`, "--paginate", "--slurp"])) as ApiRelease[][]).flat();
  if (!dry) {
    if (!gitlink) throw new Error("nothing is released without the commit Gasho.Epic's main points at (the gitlink)");
    // A run started again, or one that waited for another: the next run releases from the commit it points at now.
    const head = git(["rev-parse", "HEAD"]).trim();
    if (head !== gitlink) {
      log(`Gasho.Epic's main points at ${gitlink} now, not ${head}: nothing is released from ${head}`);
      return { unreleased: [], warnings: [] };
    }
  }
  /** Whether git has the tag, and it is not at HEAD or one of its ancestors. */
  const tagAfterHead = (tag: string) => {
    try {
      git(["rev-parse", "--verify", "--quiet", `refs/tags/${tag}^{commit}`]);
    } catch {
      return false;
    }
    try {
      git(["merge-base", "--is-ancestor", `refs/tags/${tag}`, "HEAD"]);
      return false;
    } catch {
      return true;
    }
  };
  // A draft is what a run that stopped halfway leaves: it has no tag, and no one can download its file.
  const published = releases.filter((r) => !r.draft);
  const has = (r: ApiRelease | undefined, file: string) => r?.assets.some((a) => a.name === file) ?? false;
  /** The versions of a plugin released with their file. */
  const versionsOf = (id: string) =>
    published.flatMap((r) => {
      const v = r.tag_name.startsWith(`${id}-v`) ? r.tag_name.slice(id.length + 2) : "";
      return VERSION_RE.test(v) && has(r, `${id}-${v}.tgz`) ? [v] : [];
    });

  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "gasho-plugins-release-"));
  const tar: Tar = {};
  try {
    const catalogRelease = published.find((r) => r.tag_name === CATALOG_RELEASE);
    // catalog-next.json alone: a run stopped before it took the name catalog.json.
    const beforeFile = [CATALOG_FILE, NEXT_CATALOG_FILE].find((f) => has(catalogRelease, f));
    let before: Catalog | undefined;
    if (beforeFile) {
      gh(["release", "download", CATALOG_RELEASE, "--pattern", beforeFile, "--dir", tmp]);
      before = JSON.parse(fs.readFileSync(path.join(tmp, beforeFile), "utf8")) as Catalog;
      fs.rmSync(path.join(tmp, beforeFile));
    }

    const genres = readGenres(root).map(({ id, name }) => ({ id, name }));
    const problems: string[] = [];
    const unreleased: Unreleased[] = [];
    const warnings: Problem[] = [];
    const entries: CatalogEntry[] = [];
    const made: { m: CheckedManifest; out: string; size: number; components: (Inspected & { file: string })[] }[] = [];
    /** The manifest in the released file of `m`'s version, and its catalog entry with `m`'s genre; undefined on a problem. */
    const releasedFile = (m: CheckedManifest) => {
      const dir = path.join(tmp, "released", m.id, m.version);
      fs.mkdirSync(dir, { recursive: true });
      gh(["release", "download", releaseOf(m), "--pattern", fileOf(m), "--dir", dir]);
      const data = fs.readFileSync(path.join(dir, fileOf(m)));
      const files = path.join(dir, "files");
      fs.mkdirSync(files);
      execFileSync("tar", ["-xzf", path.join(dir, fileOf(m)), "-C", files]);
      const released = JSON.parse(fs.readFileSync(path.join(files, "gasho-plugin.json"), "utf8")) as Manifest;
      if (released.id !== m.id || released.version !== m.version) {
        problems.push(`${releaseOf(m)}: ${fileOf(m)} holds ${released.id} ${released.version}`);
        return undefined;
      }
      return { released, entry: entryOf({ ...released, genre: m.genre }, { sha256: sha256(data), size: data.length }) };
    };
    for (const { folder, manifest: m } of readPlugins(root)) {
      const versions = versionsOf(m.id);
      const newest = versions.sort(compareVersions).at(-1);
      if (!dry && newest !== undefined && tagAfterHead(releaseOf({ ...m, version: newest }))) {
        // Released from a commit after this one: this commit has nothing to give it, and the catalog keeps that release.
        const got = releasedFile({ ...m, version: newest });
        if (got) entries.push(got.entry);
        log(`${m.id} ${m.version}: ${releaseOf({ ...m, version: newest })} is tagged at a commit after ${gitlink}: not released from it`);
        continue;
      }
      if (newest !== undefined && compareVersions(m.version, newest) < 0) {
        const file = `${folder}/gasho-plugin.json`;
        // A dry run of a commit behind the releases (a run started again, a branch behind main) fails only when the commit
        // itself lowers the version: otherwise the pull request has no version to give.
        if (dry && !lowersVersion(root, folder, m.version)) {
          warnings.push({ file, message: `${m.id} ${m.version} is older than ${newest}, released after the commit this one is based on: merge main to check it again` });
          log(`${m.id} ${m.version}: older than ${newest}, released already, but not lowered by this commit`);
          continue;
        }
        problems.push(`${file}: version ${m.version} is older than ${newest}, released already: give a version above it`);
        continue;
      }
      if (versions.includes(m.version)) {
        const got = releasedFile(m);
        if (!got) continue;
        const { released, entry } = got;
        entries.push(entry);
        const changed = changesSince(root, folder, releaseOf(m), released, m);
        if (changed === undefined) log(`${m.id} ${m.version}: released before; git has no tag ${releaseOf(m)} to tell what changed since (git fetch --tags)`);
        else if (changed.length > 0) {
          unreleased.push({ folder, id: m.id, version: m.version, files: changed });
          log(`${m.id} ${m.version}: released before; ${changed.length} file(s) changed since are not released`);
        } else log(`${m.id} ${m.version}: released before`);
        continue;
      }
      const out = path.join(tmp, fileOf(m));
      const packed = makeFile(root, folder, m, tmp, out, tar);
      if ("problems" in packed) {
        problems.push(...packed.problems);
        continue;
      }
      entries.push(entryOf(m, packed));
      made.push({ m, out, size: packed.size, components: packed.components });
    }
    if (problems.length > 0) throw new Error(problems.join("\n"));

    for (const { m, out, size, components } of made) {
      if (dry) {
        log(`${m.id} ${m.version}: would release ${fileOf(m)} (${size} bytes) as ${releaseOf(m)}${componentsOf(components)}`);
        continue;
      }
      for (const draft of releases.filter((r) => r.draft && r.tag_name === releaseOf(m))) {
        gh(["api", "-X", "DELETE", `repos/${repo}/releases/${draft.id}`]);
      }
      if (published.some((r) => r.tag_name === releaseOf(m))) gh(["release", "upload", releaseOf(m), out]);
      else {
        gh([
          "release", "create", releaseOf(m), out,
          "--title", `${m.name} ${m.version}`,
          "--notes", m.description ?? m.name,
          "--latest=false",
          ...(gitlink ? ["--target", gitlink] : []),
        ]);
      }
      if (o.keep) {
        fs.mkdirSync(o.keep, { recursive: true });
        fs.copyFileSync(out, path.join(o.keep, fileOf(m)));
      }
      log(`${m.id} ${m.version}: released as ${releaseOf(m)}${componentsOf(components)}`);
    }

    const catalog: Catalog = { repo, updatedAt: new Date().toISOString(), genres, plugins: entries.sort((a, b) => (a.id < b.id ? -1 : 1)) };
    if (beforeFile === CATALOG_FILE && sameCatalog(before, catalog)) {
      log("catalog.json: no change");
      return { unreleased, warnings };
    }
    const text = `${JSON.stringify(catalog, null, 2)}\n`;
    if (dry) {
      log(`catalog.json: would be\n${text}`);
      return { unreleased, warnings };
    }
    if (!catalogRelease) {
      gh([
        "release", "create", CATALOG_RELEASE,
        "--title", "カタログ",
        "--notes", "Gasho のプラグインの画面が読む、プラグインの一覧（catalog.json）。Gasho.Epic の main が指すコミットから、GitHub Actions が作り直す。",
        "--latest=false",
        ...(gitlink ? ["--target", gitlink] : []),
      ]);
    }
    // Gasho servers read catalog.json at any time: the old one goes only once the new one is uploaded.
    const stale = catalogRelease?.assets.find((a) => a.name === NEXT_CATALOG_FILE);
    if (stale) gh(["api", "-X", "DELETE", `repos/${repo}/releases/assets/${stale.id}`]);
    const file = path.join(tmp, NEXT_CATALOG_FILE);
    fs.writeFileSync(file, text);
    gh(["release", "upload", CATALOG_RELEASE, file]);
    const assets = (JSON.parse(gh(["api", `repos/${repo}/releases/tags/${CATALOG_RELEASE}`])) as ApiRelease).assets;
    const next = assets.find((a) => a.name === NEXT_CATALOG_FILE);
    if (!next) throw new Error(`the release ${CATALOG_RELEASE} has no ${NEXT_CATALOG_FILE} after it was uploaded`);
    const old = assets.find((a) => a.name === CATALOG_FILE);
    if (old) gh(["api", "-X", "DELETE", `repos/${repo}/releases/assets/${old.id}`]);
    gh(["api", "-X", "PATCH", `repos/${repo}/releases/assets/${next.id}`, "-f", `name=${CATALOG_FILE}`]);
    log(`catalog.json: ${catalog.plugins.map((p) => `${p.id} ${p.version}`).join(", ")}`);
    return { unreleased, warnings };
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
}

/** This repository, as release.yml releases it: the repo of the catalog that pack writes. */
export const REPO = "4rtofl/Gasho.Plugins";

export interface PackOptions {
  /** The root of the repository of plugins, built. */
  root: string;
  /** The folder to write into. */
  out: string;
  log: (line: string) => void;
}

/**
 * Writes what the releases would hold if every plugin were released at the version of its gasho-plugin.json now:
 * `out`/<id>-v<version>/<id>-<version>.tgz, made as release() makes it, and `out`/catalog/catalog.json, listing every
 * plugin with the SHA-256 and size of that file. Whether a version was released already is not asked: it uses neither gh,
 * the network nor git. Throws, before writing anything, when a plugin is not right (checkPlugins) or not built. Gives the
 * catalog.
 */
export function pack(o: PackOptions): Catalog {
  const { root, log } = o;
  const plugins = readPlugins(root);
  const genres = readGenres(root).map(({ id, name }) => ({ id, name }));
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "gasho-plugins-pack-"));
  const tar: Tar = {};
  try {
    const problems: string[] = [];
    const entries: CatalogEntry[] = [];
    for (const { folder, manifest: m } of plugins) {
      const packed = makeFile(root, folder, m, tmp, path.join(tmp, fileOf(m)), tar, "with-wasm-tools");
      if ("problems" in packed) problems.push(...packed.problems);
      else entries.push(entryOf(m, packed));
    }
    if (problems.length > 0) throw new Error(problems.join("\n"));
    const catalog: Catalog = { repo: REPO, updatedAt: new Date().toISOString(), genres, plugins: entries.sort((a, b) => (a.id < b.id ? -1 : 1)) };
    for (const e of catalog.plugins) {
      fs.mkdirSync(path.join(o.out, e.release), { recursive: true });
      fs.copyFileSync(path.join(tmp, e.file), path.join(o.out, e.release, e.file));
      log(`${e.release}/${e.file} (${e.size} bytes)`);
    }
    fs.mkdirSync(path.join(o.out, CATALOG_RELEASE), { recursive: true });
    fs.writeFileSync(path.join(o.out, CATALOG_RELEASE, CATALOG_FILE), `${JSON.stringify(catalog, null, 2)}\n`);
    log(`${CATALOG_RELEASE}/${CATALOG_FILE}: ${catalog.plugins.map((p) => `${p.id} ${p.version}`).join(", ")}`);
    return catalog;
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
}

if (import.meta.main) {
  const actions = process.env.GITHUB_ACTIONS === "true";
  const argv = process.argv.slice(2);
  const dry = argv.includes("--dry-run");
  // The plugins to release: by default this repository; release.yml runs the script of main on the commit checked out.
  const rootAt = argv.indexOf("--root");
  const root = path.resolve(rootAt >= 0 ? (argv[rootAt + 1] ?? ".") : path.join(import.meta.dirname, ".."));
  const gitlink = () => readGitlink(process.env.GASHO_GITLINK_URL || GITLINK_URL, process.env.GH_TOKEN || process.env.GITHUB_TOKEN || undefined);
  try {
    if (argv[0] === "gitlink") console.log(await gitlink());
    else if (argv[0] === "pack") {
      const out = argv[1];
      if (!out || out.startsWith("--")) throw new Error("usage: node scripts/release.ts pack <out> [--root <root>]");
      pack({ root, out: path.resolve(out), log: (line) => console.log(line) });
    } else {
      const { unreleased, warnings } = release({
        root,
        repo: process.env.GITHUB_REPOSITORY ?? REPO,
        // Read again just before releasing: a run that waited for another may be of a commit it has moved on from.
        gitlink: dry ? undefined : await gitlink(),
        dry,
        keep: process.env.GASHO_RELEASED_DIR || undefined,
        // The list of releases grows by about 4 KB a release, past execFileSync's 1 MiB at about 270 releases.
        gh: (args) => execFileSync("gh", args, { encoding: "utf8", stdio: ["ignore", "pipe", "inherit"], maxBuffer: 256 * 1024 * 1024 }),
        log: (line) => console.log(line),
      });
      for (const w of [...warnings, ...unreleased.map(unreleasedWarning)]) console.log(actions ? annotation("warning", w) : `warning: ${w.file}: ${w.message}`);
      if (unreleased.length > 0 && process.env.GITHUB_STEP_SUMMARY) fs.appendFileSync(process.env.GITHUB_STEP_SUMMARY, unreleasedSummary(unreleased));
    }
  } catch (e) {
    console.error(e instanceof Error ? e.message : String(e));
    process.exitCode = 1;
  }
}
