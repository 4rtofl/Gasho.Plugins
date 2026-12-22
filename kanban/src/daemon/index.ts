// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The daemon part of the kanban plugin: on each working server, the repositories that can be watched (from the folders
// Gasho can start sessions in), and the worktrees and my pull requests of the watched ones, read with git and gh, with
// what their board plugins' `fetch` gives. The board plugins live in the kanban's folder of the working server
// (folder.ts), and run here only: the web part sends the cards and gets where they go (place.ts), never the plugins'
// code. They are read again whenever a file there is saved: the web parts hear of it ("plugins") and ask again.
// The web part asks for the board every minute while it shows. The board's 「プラグインを作る」 panel makes a board
// plugin's folder here (createPlugin), and keeps the conversation last used for each plugin (chats.ts).
import path from "node:path";
import { defineDaemonPlugin, PluginError } from "@gasho/plugin-sdk/daemon";
import { withoutCode } from "../board-code.ts";
import { newPluginProblem } from "../chat.ts";
import type { Board } from "../types.ts";
import { PLACED, SAMPLE } from "./board-plugins.ts";
import { ChatMemory } from "./chats.ts";
import { BoardFolder } from "./folder.ts";
import { place } from "./place.ts";
import { Reader } from "./reader.ts";

let running: { reader: Reader; folder: BoardFolder; chats: ChatMemory; ready: Promise<unknown> } | undefined;

async function current(): Promise<{ reader: Reader; folder: BoardFolder; chats: ChatMemory }> {
  if (!running) throw new PluginError("カンバンの daemon の部分が、まだ動き始めていません。");
  await running.ready;
  await running.reader.load();
  return running;
}

const withPlugins = (board: Board, folder: BoardFolder): Board => ({ ...board, pluginsVersion: folder.current().version });

export default defineDaemonPlugin({
  start(ctx) {
    const folder = new BoardFolder({ dir: path.join(ctx.dataDir, "plugins"), placed: PLACED, sample: SAMPLE, log: ctx.log });
    const reader = new Reader({
      exec: ctx.exec,
      github: (args, o) => ctx.github.read(args, o),
      fetcher: (name) => folder.fetcher(name),
      storeDir: path.join(ctx.dataDir, "stores"),
      folders: ctx.folders,
      file: path.join(ctx.dataDir, "watched.json"),
      log: ctx.log,
    });
    // Kept by the Gasho server for the pages that open later.
    const tell = (version: string) => {
      try {
        ctx.emit("plugins", { version }, { retain: true });
      } catch (e) {
        ctx.log("kanban: could not tell the web parts that the board plugins changed", e);
      }
    };
    const ready = folder.start((set, changed) => {
      // The reading for the new `fetch` starts first, so that the board the web part asks for on hearing it says so.
      reader.pluginsChanged(changed);
      tell(set.version);
    });
    const chats = new ChatMemory(path.join(ctx.dataDir, "chats.json"));
    running = { reader, folder, chats, ready: ready.then((set) => tell(set.version)) };
    void reader.load();
  },
  stop() {
    running?.reader.stop();
    running?.folder.stop();
    running = undefined;
  },
  methods: {
    /** The repositories that can be watched: RepoOption[]. */
    async options() {
      return (await current()).reader.repoOptions(30_000);
    },
    /** The board as last read (Board); starts the next reading when one is due. */
    async board() {
      const { reader, folder } = await current();
      return withPlugins(reader.board(), folder);
    },
    /** Reads now, and returns the board. */
    async refresh() {
      const { reader, folder } = await current();
      return withPlugins(reader.refresh(), folder);
    },
    /**
     * Watches { paths } (primary checkouts from `options`) from now on, with { plugins } (the board plugin of each,
     * { path: name }), and returns the board.
     */
    async watch(params) {
      const p = (typeof params === "object" && params !== null ? params : {}) as { paths?: unknown; plugins?: unknown };
      const { reader, folder } = await current();
      return withPlugins(await reader.watch(p.paths, p.plugins), folder);
    },
    /**
     * Puts a card in "Blocked": { primary, path } (a worktree) or { primary, pr } (an open pull request without a
     * worktree), with { note }; returns the board.
     */
    async block(params) {
      const { reader, folder } = await current();
      return withPlugins(await reader.block(params), folder);
    },
    /** Takes a card out of "Blocked" ({ primary, path } or { primary, pr }); returns the board. */
    async unblock(params) {
      const { reader, folder } = await current();
      return withPlugins(await reader.unblock(params), folder);
    },
    /** The board plugins in the folder: their names, and why those that cannot be used cannot (PluginSet). */
    async plugins() {
      return withoutCode((await current()).folder.current());
    },
    /**
     * Runs the board plugins' `state` and `headings` for the cards of { version, repos } (PlaceAsk): the column, the
     * reason, the marks and the instructions of each card, and the headings of each repository (PlaceAnswer).
     */
    async place(params) {
      const { reader, folder } = await current();
      return place(params, { plugins: (version) => folder.at(version), repo: (primary, name, fetch) => reader.placing(primary, name, fetch) });
    },
    /**
     * Makes the folder of a new board plugin { name } in the board plugins' folder, a copy of the sample with
     * { sample: true }; the plugins read again (PluginSet).
     */
    async createPlugin(params) {
      const { name, sample } = (typeof params === "object" && params !== null ? params : {}) as { name?: unknown; sample?: unknown };
      if (typeof name !== "string" || (sample !== undefined && typeof sample !== "boolean")) throw new PluginError("作るプラグインの指定が正しくありません。");
      const { folder } = await current();
      const problem = newPluginProblem(name, folder.current().names);
      if (problem) throw new PluginError(problem);
      try {
        return withoutCode(await folder.create(name, sample === true));
      } catch (e) {
        throw new PluginError(`${name} を作れませんでした：${e instanceof Error ? e.message : String(e)}`);
      }
    },
    /** The conversation last used for each board plugin in the board's panel: { plugin: sessionId }. */
    async chats() {
      return (await current()).chats.all();
    },
    /** Keeps { plugin, sessionId } as the plugin's conversation (forgets it without sessionId); all of them. */
    async rememberChat(params) {
      return (await current()).chats.remember(params);
    },
  },
});
