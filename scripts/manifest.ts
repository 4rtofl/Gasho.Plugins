// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The rules a Gasho server checks a plugin's gasho-plugin.json by (checkManifest in apps/hub/src/plugins.ts of
// 4rtofl/Gasho.Legacy), so that what it would refuse fails here first: scripts/check.ts checks every plugin's
// gasho-plugin.json, and release.ts the one of dist/ with its files, before releasing it. Keep them in line with the
// hub's by hand: no test here fails when the hub's change.
//
// It runs before anything is installed (scripts/check.ts): it imports only types of the SDK.
import type { PluginInfo } from "@gasho/plugin-sdk";

type PluginManifest = PluginInfo["manifest"];
type Permission = NonNullable<PluginManifest["permissions"]>[number];
type ThemeName = keyof NonNullable<PluginManifest["theme"]>;

export const ID_RE = /^[a-z][a-z0-9-]{1,31}$/;
export const VERSION_RE = /^\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$/;
const API_RE = /^(\d+)\.(\d+)$/;
const KEY_RE = /^[A-Za-z][\w-]{0,63}$/;
/** 2.N is of a plugin without what only the plugin API 1 has (OLD_FIELDS). */
const API_MAJORS = [1, 2];
const OLD_FIELDS = ["web", "daemon"] as const;
/** The plugin API that brought themes. */
const THEME_API_MINOR = 6;
/** The plugin API that brought the permission terminal. */
const TERMINAL_API_MINOR = 22;
const THEME_VALUE_MAX = 64;
const MAX_TIMEOUT_SECONDS = 120;

// Checked against the SDK's types: a permission or a theme's name that the SDK adds or takes away fails npm run typecheck.
const PERMISSIONS = { "session.input": true, "session.launch": true, "session.remove": true, "worktree.remove": true, "session.notification": true, terminal: true } satisfies Record<Permission, true>;
const THEME_NAMES = {
  background: true,
  foreground: true,
  card: true,
  "card-foreground": true,
  popover: true,
  "popover-foreground": true,
  surface: true,
  "surface-raised": true,
  "surface-hover": true,
  primary: true,
  "primary-foreground": true,
  secondary: true,
  "secondary-foreground": true,
  muted: true,
  "muted-foreground": true,
  accent: true,
  "accent-foreground": true,
  destructive: true,
  border: true,
  "border-hover": true,
  input: true,
  ring: true,
  sidebar: true,
  "sidebar-foreground": true,
  "sidebar-primary": true,
  "sidebar-primary-foreground": true,
  "sidebar-accent": true,
  "sidebar-accent-foreground": true,
  "sidebar-border": true,
  "sidebar-ring": true,
  "chart-1": true,
  "chart-2": true,
  "chart-3": true,
  "chart-4": true,
  "chart-5": true,
  "neutral-50": true,
  "neutral-100": true,
  "neutral-200": true,
  "neutral-300": true,
  "neutral-400": true,
  "neutral-500": true,
  "neutral-600": true,
  "neutral-700": true,
  "neutral-800": true,
  "neutral-900": true,
  "neutral-950": true,
  radius: true,
} satisfies Record<ThemeName, true>;

/** Plugin API 2 (gasho-plugin.json `wasm`): its permissions besides those of plugin API 1, its parts, and its places. */
const WASM_API_RE = /^2\.(\d+)$/;
const WASM_PERMISSIONS = ["process"];
/** Those of plugin API 2.1, for a wasm.api of 2.1 or later. */
const WASM_PERMISSIONS_2_1 = ["github.read", "github.write", "files.read", "session.read", "session.ask"];
const WASM_PARTS = ["daemon", "hub", "app"] as const;
const COMMAND_RE = /^[A-Za-z0-9][\w.+-]{0,63}$/;
const CONTRIBUTION_ID_RE = /^[a-z0-9-]{1,64}$/;
const EXTENSION_RE = /^[A-Za-z0-9]{1,16}$/;
/** The places of `contributes`, and the part each belongs to: the one that draws a view whose `parts` are left out (none draws a group). */
const PLACES: Record<string, (typeof WASM_PARTS)[number] | undefined> = {
  answerSelection: "daemon",
  sessionPanel: "daemon",
  conversationEnd: "daemon",
  replyCardEnd: "daemon",
  composerFooter: "daemon",
  sessionFooter: "daemon",
  worktreeView: "daemon",
  fileViewer: "daemon",
  attachmentViewer: "daemon",
  page: "hub",
  pagePanel: "hub",
  homeTile: "hub",
  settings: "hub",
  sessionCategories: "hub",
  worktreeGroupings: "hub",
  sidebarBadges: "hub",
  sessionHeader: "daemon",
  worktreeTabs: "daemon",
  sessionPanelGroups: undefined,
};
/** The places that came after plugin API 2.0, and the minor version that brought each: for a wasm.api of it or later. */
const PLACES_SINCE: Record<string, number> = { sessionHeader: 2, worktreeTabs: 2, sessionPanelGroups: 3 };
const VIEWERS = ["fileViewer", "attachmentViewer"];
/** The places of Gasho's own lists, which a part adds to (ui-2.contributions): one item each, of the place's id. */
const LISTS: Record<string, string> = {
  sessionCategories: "session-categories",
  worktreeGroupings: "worktree-groupings",
  sidebarBadges: "sidebar-badges",
  sessionHeader: "session-header",
  worktreeTabs: "worktree-tabs",
};
interface Item {
  /** The place it is for. */
  place: string;
  right: (v: unknown, views: unknown[]) => boolean;
  /** What is wrong with a value that is not right. */
  must: string;
}
/** The items of a view that plugin API 2.2 added. */
const ITEMS_2_2: Record<string, Item> = {
  order: { place: "sessionPanel", right: (v) => typeof v === "number", must: "be a number" },
  title: { place: "sessionPanel", right: (v) => isText(v, 80), must: "be 1-80 characters" },
  when: { place: "sessionPanel", right: (v) => v === "github", must: 'be "github"' },
  opens: { place: "sessionPanel", right: (v, views) => views.some((o) => isRecord(o) && o.id === v), must: "be the id of a sessionPanel of the plugin" },
  agents: { place: "sessionPanel", right: isAgents, must: "be 1-16 names of agents (a-z, 0-9 and -, starting with a letter), each once" },
  layout: { place: "page", right: (v) => v === "full", must: 'be "full"' },
  after: { place: "homeTile", right: (v) => isText(v, 80), must: "be the id of a tile" },
  size: { place: "homeTile", right: (v) => ["stat", "small", "medium", "large"].includes(v as string), must: 'be "stat", "small", "medium" or "large"' },
  tall: { place: "homeTile", right: (v) => typeof v === "boolean", must: "be true or false" },
};
/** Those that plugin API 2.3 added. Another plugin may declare the group: whether it is there is not checked. */
const ITEMS_2_3: Record<string, Item> = {
  group: { place: "sessionPanel", right: isContributionId, must: "be the id of a group (1-64 of a-z, 0-9 and -)" },
};
/** The items of a view that came after plugin API 2.0, with the minor version that brought each. */
const ITEMS_SINCE = [
  ...Object.entries(ITEMS_2_2).map(([name, item]) => ({ name, minor: 2, ...item })),
  ...Object.entries(ITEMS_2_3).map(([name, item]) => ({ name, minor: 3, ...item })),
];
/** The items of ITEMS_2_2 that a group of sessionPanelGroups has too, of the same form. */
const GROUP_ITEMS = ["order", "title"];

function isContributionId(v: unknown): v is string {
  return typeof v === "string" && CONTRIBUTION_ID_RE.test(v);
}

/** The agents whose sessions have the panel's button ("claude", "codex", …). */
function isAgents(v: unknown): boolean {
  return Array.isArray(v) && v.length >= 1 && v.length <= 16 && new Set(v).size === v.length && v.every((a) => typeof a === "string" && a.length <= 32 && /^[a-z][a-z0-9-]*$/.test(a));
}

const isRecord = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
const isText = (v: unknown, max: number): v is string => typeof v === "string" && v.trim().length > 0 && v.length <= max;

/** Orders two plugin versions ("1.2.0", "1.2.0-beta.1"), as the Gasho server does: negative when `a` is older than `b`. */
export function compareVersions(a: string, b: string): number {
  const parse = (v: string) => {
    const m = /^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?/.exec(v);
    return m ? { nums: [Number(m[1]), Number(m[2]), Number(m[3])], pre: m[4] } : { nums: [0, 0, 0], pre: undefined };
  };
  const x = parse(a);
  const y = parse(b);
  for (let i = 0; i < 3; i++) if ((x.nums[i] ?? 0) !== (y.nums[i] ?? 0)) return (x.nums[i] ?? 0) - (y.nums[i] ?? 0);
  // A pre-release comes before its release.
  if (x.pre === y.pre) return 0;
  if (x.pre === undefined) return 1;
  if (y.pre === undefined) return -1;
  return x.pre < y.pre ? -1 : 1;
}

/** A file of the plugin, relative to its folder ("web.js", "assets/x.js"): never one outside it. */
function safeRelative(p: unknown): string | undefined {
  if (typeof p !== "string" || !p || p.length > 300 || p.includes("\0") || p.includes("\\")) return undefined;
  const parts = p.split("/");
  return parts.every((s) => s !== "" && s !== "." && s !== "..") ? parts.join("/") : undefined;
}

function settingProblem(key: string, spec: unknown, scopes: readonly string[] = ["browser", "server"], at = "settings"): string | undefined {
  const where = `${at}.${key}`;
  if (!isRecord(spec)) return `${where} must be an object`;
  if (!isText(spec.label, 80)) return `${where}.label must be 1-80 characters`;
  if (spec.description !== undefined && (typeof spec.description !== "string" || spec.description.length > 300)) return `${where}.description must be up to 300 characters`;
  if (typeof spec.scope !== "string" || !scopes.includes(spec.scope)) return `${where}.scope must be ${scopes.join(" or ")}`;
  const d = spec.default;
  switch (spec.type) {
    case "boolean":
      return d === undefined || typeof d === "boolean" ? undefined : `${where}.default must be true or false`;
    case "number":
      for (const k of ["default", "min", "max", "step"] as const) {
        if (spec[k] !== undefined && (typeof spec[k] !== "number" || !Number.isFinite(spec[k]))) return `${where}.${k} must be a number`;
      }
      return undefined;
    case "string":
      if (spec.maxLength !== undefined && (!Number.isInteger(spec.maxLength) || (spec.maxLength as number) < 1)) return `${where}.maxLength must be an integer of 1 or more`;
      return d === undefined || typeof d === "string" ? undefined : `${where}.default must be a string`;
    case "select": {
      const options = spec.options;
      if (!Array.isArray(options) || options.length === 0) return `${where}.options must list the choices`;
      if (!options.every((o) => isRecord(o) && typeof o.value === "string" && isText(o.label, 80))) return `${where}.options must each have a value and a label of 1-80 characters`;
      if (d !== undefined && !options.some((o) => (o as { value: string }).value === d)) return `${where}.default must be one of the options`;
      return undefined;
    }
    default:
      return `${where}.type must be boolean, number, string or select`;
  }
}

function themeProblem(theme: unknown): string | undefined {
  if (!isRecord(theme) || Object.keys(theme).length === 0) return "theme must give one name and value or more";
  for (const [key, value] of Object.entries(theme)) {
    if (!Object.hasOwn(THEME_NAMES, key)) return `theme has no name ${key.slice(0, 40)}`;
    // One CSS value: it cannot end the declaration, or the rule, it is put in.
    if (!isText(value, THEME_VALUE_MAX) || /[;{}]/.test(value)) return `theme.${key} must be a value of up to ${THEME_VALUE_MAX} characters without ; { }`;
  }
  return undefined;
}

/** What is wrong with gasho-plugin.json `wasm`: the parts of plugin API 2, beside those of plugin API 1. */
function wasmProblems(wasm: unknown, file: (v: unknown, what: string, ext?: string) => void, topSettings?: unknown): string[] {
  if (!isRecord(wasm)) return ["wasm must be an object"];
  const problems: string[] = [];
  const { api, permissions, commands, contributes, settings } = wasm;
  if (typeof api !== "string" || !WASM_API_RE.test(api)) problems.push(`wasm.api ${JSON.stringify(api)} is not like 2.0`);
  const parts = WASM_PARTS.filter((p) => wasm[p] !== undefined);
  for (const p of parts) file(wasm[p], `wasm.${p}`, ".wasm");
  if (parts.length === 0) problems.push("wasm must give daemon, hub or app (or several)");
  let process = false;
  const minor = typeof api === "string" ? Number(WASM_API_RE.exec(api)?.[1] ?? 0) : 0;
  if (permissions !== undefined) {
    if (!Array.isArray(permissions) || !permissions.every((p) => WASM_PERMISSIONS.includes(p) || WASM_PERMISSIONS_2_1.includes(p))) {
      problems.push(`wasm.permissions can name only ${[...WASM_PERMISSIONS, ...(minor >= 1 ? WASM_PERMISSIONS_2_1 : [])].join(", ")}`);
    } else {
      process = permissions.includes("process");
      for (const p of permissions) {
        // As the Gasho server says it.
        if (minor < 1 && WASM_PERMISSIONS_2_1.includes(p)) problems.push(`wasm.permissions の ${p} は、プラグインの API 2.1 からの権限です。wasm.api を 2.1 以上にしてください。`);
        // Only the daemon part has what they are for (the interfaces process, github, files and sessions of its world).
        else if (wasm.daemon === undefined) problems.push(`wasm.permissions' ${p} needs a daemon part (wasm.daemon)`);
      }
    }
  }
  if (commands !== undefined) {
    if (!Array.isArray(commands)) problems.push("wasm.commands must list the names of commands");
    else {
      if (commands.length > 0 && !process) problems.push("wasm.commands needs the permission process (wasm.permissions)");
      const seen = new Set<string>();
      for (const c of commands) {
        if (typeof c !== "string" || !COMMAND_RE.test(c)) problems.push(`wasm.commands has a name that is not a command's (${String(c).slice(0, 40)})`);
        else if (c === "gh") problems.push("wasm.commands cannot name gh: use gasho:plugin/github (the SDK's daemon::github)");
        else if (seen.has(c)) problems.push(`wasm.commands names ${c} twice`);
        else seen.add(c);
      }
    }
  }
  if (contributes !== undefined) {
    if (!isRecord(contributes)) problems.push("wasm.contributes must be an object of places");
    else {
      for (const [place, views] of Object.entries(contributes)) {
        const where = `wasm.contributes.${place}`;
        if (!Object.hasOwn(PLACES, place)) {
          problems.push(`wasm.contributes has a place Gasho does not have (${place.slice(0, 40)})`);
          continue;
        }
        // As the Gasho server says it.
        const since = PLACES_SINCE[place] ?? 0;
        if (minor < since) {
          problems.push(`${where} は、プラグインの API 2.${since} からの場所です。wasm.api を 2.${since} 以上にしてください。`);
          continue;
        }
        if (!Array.isArray(views)) {
          problems.push(`${where} must list views`);
          continue;
        }
        const ids = new Set<string>();
        for (const v of views) {
          if (!isRecord(v) || !isContributionId(v.id)) {
            problems.push(`${where} has an id that is not 1-64 of a-z, 0-9 and - (${String(isRecord(v) ? v.id : v).slice(0, 40)})`);
            continue;
          }
          if (ids.has(v.id)) problems.push(`${where} has the id ${v.id} twice`);
          ids.add(v.id);
          const at = `${where}.${v.id}`;
          const isGroup = place === "sessionPanelGroups";
          if ((v.label !== undefined || isGroup) && !isText(v.label, 80)) problems.push(`${at}.label must be 1-80 characters`);
          if (v.icon !== undefined && !isText(v.icon, 64)) problems.push(`${at}.icon must be the name of an icon`);
          if (v.parts === undefined) {
            const part = PLACES[place];
            if (part !== undefined && wasm[part] === undefined) problems.push(`${at} is drawn by the part ${part}, which wasm does not give`);
          } else if (!Array.isArray(v.parts) || v.parts.length === 0 || new Set(v.parts).size !== v.parts.length || !v.parts.every((p) => (WASM_PARTS as readonly unknown[]).includes(p))) {
            problems.push(`${at}.parts must list daemon, hub or app, each once`);
          } else {
            for (const p of v.parts as string[]) if (wasm[p] === undefined) problems.push(`${at} names the part ${p}, which wasm does not give`);
          }
          if (v.extensions !== undefined) {
            if (!VIEWERS.includes(place)) problems.push(`${at}.extensions is only for ${VIEWERS.join(" and ")}`);
            else if (!Array.isArray(v.extensions) || !v.extensions.every((e) => typeof e === "string" && EXTENSION_RE.test(e))) problems.push(`${at}.extensions must be extensions without .`);
          }
          if (v.machines !== undefined && v.machines !== "pick" && v.machines !== "each") problems.push(`${at}.machines must be "pick" or "each"`);
          if (v.hideSessionTabs !== undefined && (place !== "sessionCategories" || typeof v.hideSessionTabs !== "boolean")) problems.push(`${at}.hideSessionTabs is true or false, only for sessionCategories`);
          for (const { name, ...item } of ITEMS_SINCE) {
            if (v[name] === undefined) continue;
            if (place !== item.place && !(isGroup && GROUP_ITEMS.includes(name))) problems.push(`${at}.${name} is only for ${item.place}`);
            else if (minor < item.minor) problems.push(`${at}.${name} は、プラグインの API 2.${item.minor} からの項目です。wasm.api を 2.${item.minor} 以上にしてください。`);
            else if (!item.right(v[name], views)) problems.push(`${at}.${name} must ${item.must}`);
          }
        }
        const list = LISTS[place];
        if (list !== undefined && (views.length !== 1 || !isRecord(views[0]) || views[0].id !== list)) problems.push(`${where} must have one item, of the id ${list}`);
      }
    }
  }
  // The settings the hub part reads (hub-host.settings): one value on the Gasho server.
  if (settings !== undefined) {
    if (!isRecord(settings)) problems.push("wasm.settings must be an object");
    else {
      for (const [key, spec] of Object.entries(settings)) {
        const wrong = KEY_RE.test(key) ? settingProblem(key, spec, ["hub"], "wasm.settings") : `wasm.settings has a name that is not right (${key.slice(0, 40)})`;
        if (wrong) problems.push(wrong);
        // One name, one setting: the Gasho server keeps the values of both by name.
        else if (isRecord(topSettings) && Object.hasOwn(topSettings, key)) problems.push(`wasm.settings.${key} is in settings too: give the settings names of their own`);
      }
      if (Object.keys(settings).length > 0 && wasm.hub === undefined) problems.push("wasm.settings is read by the hub part, which wasm does not give (wasm.hub)");
    }
  }
  return problems;
}

export interface ManifestOptions {
  /** The name of its folder, which must be its id. */
  folder?: string;
  /** The genres of genres.json: then it must name one of them. Without it, a genre need only be of the form of an id. */
  genres?: string[];
  /** Its files, relative to its folder (those of dist/): then the files it names must be among them. */
  files?: ReadonlySet<string>;
}

/** What is wrong with a plugin's gasho-plugin.json (nothing when the Gasho server would take it). */
export function checkManifest(raw: unknown, o: ManifestOptions = {}): string[] {
  if (!isRecord(raw)) return ["it is not a JSON object"];
  const problems: string[] = [];
  const { id, name, version, description, genre, api, web, daemon, methods, permissions, settings, theme, wasm } = raw;
  if (typeof id !== "string" || !ID_RE.test(id)) problems.push("id must be 2-32 of a-z, 0-9 and -, starting with a letter");
  else if (o.folder !== undefined && id !== o.folder) problems.push(`its id (${id}) is not the folder's name`);
  if (!isText(name, 40)) problems.push("name must be 1-40 characters");
  if (typeof version !== "string" || !VERSION_RE.test(version)) problems.push(`version ${String(version)} is not like 1.2.0`);
  if (description !== undefined && (typeof description !== "string" || description.length > 300)) problems.push("description must be up to 300 characters");
  if (o.genres) {
    if (genre === undefined) problems.push(`it names no genre: give "genre", one of genres.json (${o.genres.join(", ")})`);
    else if (typeof genre !== "string" || !o.genres.includes(genre)) problems.push(`genre ${JSON.stringify(genre)} is not in genres.json (${o.genres.join(", ")})`);
  } else if (genre !== undefined && (typeof genre !== "string" || !ID_RE.test(genre))) {
    problems.push("genre must be 2-32 of a-z, 0-9 and -, starting with a letter");
  }
  // Which minor version of the plugin API is the newest is up to the Gasho server: it says when it is older.
  const a = typeof api === "string" ? API_RE.exec(api) : null;
  if (!a) problems.push(`api ${JSON.stringify(api)} is not like 1.0`);
  else if (!API_MAJORS.includes(Number(a[1]))) problems.push(`api ${String(api)} is not of the plugin API ${API_MAJORS.join(" or ")}`);
  const isApi2 = a !== null && Number(a[1]) === 2;
  if (isApi2) {
    for (const f of OLD_FIELDS) if (raw[f] !== undefined) problems.push(`${f} is of the plugin API 1: with it, api must be 1.N`);
    if (isRecord(wasm) && wasm.api !== api) problems.push(`api ${String(api)} must be that of wasm (${String(wasm.api)})`);
  }
  /** Whether api is older than the minor version of the plugin API 1. */
  const isBefore = (minor: number) => a !== null && !isApi2 && Number(a[2]) < minor;

  const file = (v: unknown, what: string, ext?: string) => {
    const rel = safeRelative(v);
    if (!rel || (ext !== undefined && !rel.endsWith(ext))) problems.push(`${what} must name a ${ext ? `${ext} ` : ""}file inside the plugin's folder`);
    else if (o.files && !o.files.has(rel)) problems.push(`${what} names ${rel}, which is not there: run npm run build first`);
  };
  for (const [part, value] of [["web", web], ["daemon", daemon]] as const) {
    if (value === undefined) continue;
    if (!isRecord(value)) {
      problems.push(`${part} must be an object with js`);
      continue;
    }
    file(value.js, `${part}.js`);
    if (part === "web" && value.css !== undefined) file(value.css, "web.css");
  }
  if (theme !== undefined) {
    if (isBefore(THEME_API_MINOR)) problems.push(`theme needs api 1.${THEME_API_MINOR} or later`);
    const wrong = themeProblem(theme);
    if (wrong) problems.push(wrong);
  }
  // The parts of plugin API 2 are enough: such a plugin needs a Gasho server and a gasho-daemon that know them.
  if (web === undefined && daemon === undefined && theme === undefined && wasm === undefined) problems.push("give web, daemon, theme or wasm (or several)");
  if (methods !== undefined) {
    if (!isRecord(methods)) problems.push("methods must be an object");
    else {
      for (const [key, spec] of Object.entries(methods)) {
        if (!KEY_RE.test(key)) problems.push(`methods has a name that is not right (${key.slice(0, 40)})`);
        else if (!isRecord(spec) || (spec.kind !== "read" && spec.kind !== "write")) problems.push(`methods.${key}.kind must be read or write`);
        else {
          const t = spec.timeoutSeconds;
          if (t !== undefined && (typeof t !== "number" || !Number.isFinite(t) || t <= 0 || t > MAX_TIMEOUT_SECONDS)) {
            problems.push(`methods.${key}.timeoutSeconds must be a number of seconds up to ${MAX_TIMEOUT_SECONDS}`);
          }
        }
      }
      // The hub part has methods too, which the daemon part calls (hub.call).
      const answers = daemon !== undefined || (isRecord(wasm) && (wasm.daemon !== undefined || wasm.hub !== undefined));
      if (Object.keys(methods).length > 0 && !answers) problems.push("methods needs daemon, wasm.daemon or wasm.hub");
    }
  }
  if (permissions !== undefined && (!Array.isArray(permissions) || !permissions.every((p) => typeof p === "string" && Object.hasOwn(PERMISSIONS, p)))) {
    problems.push(`permissions can name only ${Object.keys(PERMISSIONS).join(", ")}`);
  } else if (permissions?.includes("terminal") && isBefore(TERMINAL_API_MINOR)) {
    problems.push(`permissions' terminal needs api 1.${TERMINAL_API_MINOR} or later`);
  }
  // Plugin API 2, which a Gasho server that knows only plugin API 1 does not read: the api of a plugin that has a web.js or a daemon.js too stays 1.x.
  if (wasm !== undefined) problems.push(...wasmProblems(wasm, file, settings));
  if (settings !== undefined) {
    if (!isRecord(settings)) problems.push("settings must be an object");
    else {
      for (const [key, spec] of Object.entries(settings)) {
        // web.js alone reads a setting of scope browser: no app keeps one, nor has a place to change it.
        const wrong = KEY_RE.test(key) ? settingProblem(key, spec, web === undefined ? ["server"] : undefined) : `settings has a name that is not right (${key.slice(0, 40)})`;
        if (wrong) problems.push(wrong);
      }
    }
  }
  return problems;
}
