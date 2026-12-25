// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { LaunchResult } from "@gasho/plugin-sdk";
import { answerCalls, callsOf, lastRequest, machine, NOW, respond, sdk, session, set } from "../../test/sdk.tsx";
import type { PluginProblem, PluginSet } from "../src/board-code.ts";
import type { BoardPlugin } from "../src/cards.ts";
import type { PlaceAsk } from "../src/places.ts";
import { KanbanPage } from "../src/web/board.tsx";
import { headings as sampleHeadings, state as sampleState } from "../plugins/example/index.ts";
import type { StateCard } from "../plugins/types.ts";
import type { Board } from "../src/types.ts";
import { place } from "./place.ts";

const pluginSet = (version: string, plugins: string[], problems: PluginProblem[] = []): PluginSet => ({
  dir: "/data/plugins",
  version,
  names: [...new Set([...plugins, ...problems.flatMap((p) => p.plugin ?? [])])].sort(),
  plugins: plugins.map((name) => ({ name, hash: `${name}@${version}` })),
  problems,
  places: true,
});

/** The daemon part's `place` for `repos`, with the board plugins of each version of its folder, through JSON as Gasho does. */
const placing =
  (versions: Record<string, Record<string, BoardPlugin>>, repos: () => Board["repos"]) =>
  (ask: PlaceAsk) => ({ ok: true as const, data: JSON.parse(JSON.stringify(place(ask, versions, repos()))) as unknown });

/** The daemon part's `plugins`, with the folder as `now` says: the question every few seconds has no params, the board's names what it saw. */
const folder =
  (sets: PluginSet[], now: () => string) =>
  (p?: { seen: string }) => {
    const seen = p ? sets.findLast((s) => p.seen.includes(s.version)) : sets.find((s) => s.version === now());
    return { data: seen, at: Date.now() };
  };

const board = (over: Partial<Board> = {}): Board => ({
  watched: ["/work/app"],
  repos: [{ repo: "4rtofl/app", primary: { path: "/work/app", branch: "main" }, worktrees: [{ branch: "feat/1-x", path: "/work/issue-1-x" }], prs: [], closed: [] }],
  errors: [],
  updatedAt: NOW - 30_000,
  ...over,
});

/** Answers the question whether to trust a folder, which takes an answer half a second after it shows (board.tsx). */
async function answerTrust(dialog: HTMLElement, name: "信頼して起動する" | "やめる") {
  const button = within(dialog).getByRole("button", { name });
  await waitFor(() => expect(button).toHaveProperty("disabled", false), { timeout: 5000 });
  await userEvent.click(button);
}

describe("KanbanPage", () => {
  it("asks for the board every minute, and every 2 seconds while the working server reads the repositories", () => {
    set({ machines: [machine()] });
    respond({ board: { data: board() } });
    render(<KanbanPage params={{}} />);
    expect(lastRequest("board")?.options?.refreshSeconds).toBe(60);
    act(() => respond({ board: { data: board({ checking: true }) } }));
    expect(lastRequest("board")?.options?.refreshSeconds).toBe(2);
  });

  it("asks for the board plugins every 5 seconds while it shows, and not of an offline working server", () => {
    set({ machines: [machine()] });
    respond({ board: { data: board() } });
    render(<KanbanPage params={{}} />);
    expect(lastRequest("plugins")).toEqual({ machine: "m1", method: "plugins", options: { staleSeconds: 0, refreshSeconds: 5 } });
    sdk.request.mockClear();
    act(() => set({ machines: [machine({ connected: false })] }));
    expect(lastRequest("plugins")).toBeUndefined();
  });

  it("says the board stopped being read when its last reading is old, and not while it is new", () => {
    set({ machines: [machine()] });
    respond({ board: { data: board() } });
    render(<KanbanPage params={{}} />);
    expect(screen.getByText(/ 更新$/)).toBeTruthy();
    expect(screen.queryByText(/から更新されていない$/)).toBeNull();

    act(() => respond({ board: { data: board({ updatedAt: NOW - 6 * 60_000 }) } }));
    expect(screen.getByText(/から更新されていない$/)).toBeTruthy();
  });

  it("reads the repositories again on 「今すぐ見直す」, and then the board", async () => {
    set({ machines: [machine()] });
    respond({ board: { data: board() } });
    answerCalls({ refresh: { ok: true, data: board() } });
    render(<KanbanPage params={{}} />);
    await userEvent.click(screen.getByRole("button", { name: "今すぐ見直す" }));
    expect(sdk.call).toHaveBeenCalledWith({ machine: "m1", method: "refresh" });
    await waitFor(() => expect(sdk.reload).toHaveBeenCalledWith("board"));
  });

  it("names the working server when 「今すぐ見直す」 fails", async () => {
    set({ machines: [machine()] });
    respond({ board: { data: board() } });
    answerCalls({ refresh: { ok: false, error: "gh が見つかりません" } });
    render(<KanbanPage params={{}} />);
    await userEvent.click(screen.getByRole("button", { name: "今すぐ見直す" }));
    const alert = await screen.findByRole("alert");
    expect(within(alert).getByText("カンバンを読み込めなかった working server があります")).toBeTruthy();
    expect(within(alert).getByText("mac：gh が見つかりません")).toBeTruthy();
  });

  it("names a working server whose daemon part does not run, and asks it for nothing", () => {
    set({ machines: [machine()], daemon: { ready: false, reason: "gasho-daemon が古すぎます。" } });
    render(<KanbanPage params={{}} />);
    expect(screen.getByText("カンバンを使えない working server があります")).toBeTruthy();
    expect(screen.getByText("mac：gasho-daemon が古すぎます。")).toBeTruthy();
    expect(sdk.request).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "リポジトリを選ぶ" })).toHaveProperty("disabled", true);
  });

  it("keeps the board for an offline working server that watched repositories, rather than asking to choose some", () => {
    set({ machines: [machine({ connected: false })], pluginState: { lastWatched: { m1: 2 } } });
    render(<KanbanPage params={{}} />);
    expect(screen.getByText("オフラインの working server があります")).toBeTruthy();
    expect(screen.getByText("mac の repo のカードは、つながるまで出しません。")).toBeTruthy();
    expect(screen.queryByText("表示するリポジトリを選んでください")).toBeNull();
    expect(screen.getByRole("region", { name: "自分の番：0 枚" })).toBeTruthy();
  });

  it("puts a card in the Blocked column, before 完了, once its menu put it there, and asks for the board again", async () => {
    set({ machines: [machine()] });
    respond({ board: { data: board() } });
    render(<KanbanPage params={{}} />);
    const columns = () => screen.getAllByRole("region").map((r) => r.getAttribute("aria-label"));
    expect(columns()).toEqual(["自分の番：1 枚", "エージェント作業中：0 枚", "GitHub 待ち：0 枚", "レビュー待ち：0 枚", "Blocked：0 枚", "完了：0 枚"]);
    await userEvent.click(screen.getByRole("button", { name: "issue-1-x のメニュー" }));
    await userEvent.click(screen.getByRole("menuitem", { name: "Blocked にする" }));
    const dialog = await screen.findByRole("dialog", { name: "Blocked にする" });
    await userEvent.type(within(dialog).getByRole("textbox"), "レビューの返事");
    await userEvent.click(within(dialog).getByRole("button", { name: "Blocked にする" }));
    await waitFor(() => expect(sdk.reload).toHaveBeenCalledWith("board"));

    act(() => respond({ board: { data: board({ blocked: [{ primary: "/work/app", path: "/work/issue-1-x", note: "レビューの返事", at: NOW - 60_000 }] }) } }));
    expect(columns()).toEqual(["自分の番：0 枚", "エージェント作業中：0 枚", "GitHub 待ち：0 枚", "レビュー待ち：0 枚", "Blocked：1 枚", "完了：0 枚"]);
    expect(within(screen.getByRole("region", { name: "Blocked：1 枚" })).getByText("レビューの返事")).toBeTruthy();
  });

  it("asks the person whether to trust a card's folder, then starts the session there and opens it", async () => {
    set({ machines: [machine({ canLaunch: true })] });
    respond({ board: { data: board() } });
    sdk.launchSession.mockReturnValueOnce({ ok: false, error: "trust", needsTrust: true, trustWarnings: [".claude/settings.json に hooks があります"] });
    render(<KanbanPage params={{}} />);
    await userEvent.click(screen.getByRole("button", { name: "issue-1-x のメニュー" }));
    await userEvent.click(screen.getByRole("menuitem", { name: "セッションを起動して開く" }));

    const dialog = await screen.findByRole("dialog", { name: "このフォルダーを信頼しますか" });
    expect(within(dialog).getByText("/work/issue-1-x")).toBeTruthy();
    expect(within(dialog).getByText(".claude/settings.json に hooks があります")).toBeTruthy();
    // Drawn where the plugin's CSS applies, though the portal puts it outside the page.
    expect(dialog.closest('[data-gasho-plugin="kanban"]')).not.toBeNull();
    // As it shows, neither its buttons nor Esc answer it (the second click of a double click, say).
    expect(within(dialog).getByRole("button", { name: "信頼して起動する" })).toHaveProperty("disabled", true);
    fireEvent.keyDown(dialog, { key: "Escape" });
    expect(screen.getByRole("dialog", { name: "このフォルダーを信頼しますか" })).toBe(dialog);
    await answerTrust(dialog, "信頼して起動する");

    await waitFor(() => expect(sdk.nav.openSession).toHaveBeenCalledWith("m1", "launched"));
    expect(sdk.launchSession).toHaveBeenLastCalledWith({ machine: "m1", cwd: "/work/issue-1-x", trust: true });
    // The "starting…" notice may still be leaving while this one comes in, so both can be a status for a moment.
    expect((await screen.findByText("issue-1-x でセッションを起動しました。")).closest('[role="status"]')).not.toBeNull();
  });

  it("keeps the notice of a card's session started while another card waits to ask about its folder, which opens it once that is answered", async () => {
    set({ machines: [machine({ canLaunch: true })] });
    const two = board();
    two.repos[0]!.worktrees.push({ branch: "feat/2-y", path: "/work/issue-2-y" });
    respond({ board: { data: two } });
    // Claude Code answers for issue-2-y only when the test says.
    let answer!: (r: LaunchResult) => void;
    sdk.launchSession.mockImplementation((input) =>
      input.cwd === "/work/issue-2-y" ? (new Promise<LaunchResult>((resolve) => (answer = resolve)) as unknown as LaunchResult) : { ok: true, sessionId: "s-1" },
    );
    render(<KanbanPage params={{}} />);
    for (const label of ["issue-2-y", "issue-1-x"]) {
      await userEvent.click(screen.getByRole("button", { name: `${label} のメニュー` }));
      await userEvent.click(screen.getByRole("menuitem", { name: "セッションを起動して開く" }));
    }
    expect(await screen.findByText("issue-1-x でセッションを起動しました。ほかのカードの起動中だったので、カンバンのままにしました。")).toBeTruthy();
    await act(async () => answer({ ok: false, error: "trust", needsTrust: true }));
    await answerTrust(await screen.findByRole("dialog", { name: "このフォルダーを信頼しますか" }), "やめる");
    await userEvent.click(await screen.findByRole("button", { name: "セッションを開く" }));
    expect(sdk.nav.openSession).toHaveBeenCalledWith("m1", "s-1");
  });

  it("keeps a card's question while the board is left, shows it once the board is back, and then starts the session and opens it", async () => {
    set({ machines: [machine({ canLaunch: true })] });
    respond({ board: { data: board() } });
    let answer!: (r: LaunchResult) => void;
    sdk.launchSession.mockImplementationOnce(() => new Promise<LaunchResult>((resolve) => (answer = resolve)) as unknown as LaunchResult);
    const page = render(<KanbanPage params={{}} />);
    await userEvent.click(screen.getByRole("button", { name: "issue-1-x のメニュー" }));
    await userEvent.click(screen.getByRole("menuitem", { name: "セッションを起動して開く" }));
    // Left while Claude Code answers: a session opened from the notice, a card or the sidebar closes the board.
    page.unmount();
    await act(async () => answer({ ok: false, error: "trust", needsTrust: true }));
    render(<KanbanPage params={{}} />);
    await answerTrust(await screen.findByRole("dialog", { name: "このフォルダーを信頼しますか" }), "信頼して起動する");
    await waitFor(() => expect(sdk.nav.openSession).toHaveBeenCalledWith("m1", "launched"));
    expect(sdk.launchSession).toHaveBeenLastCalledWith({ machine: "m1", cwd: "/work/issue-1-x", trust: true });
  });

  it("asks about two cards' folders one after the other, in the order they were asked, and opens the last to start", async () => {
    set({ machines: [machine({ canLaunch: true })] });
    const two = board();
    two.repos[0]!.worktrees.push({ branch: "feat/2-y", path: "/work/issue-2-y" });
    respond({ board: { data: two } });
    const answers: Record<string, (r: LaunchResult) => void> = {};
    sdk.launchSession.mockImplementation((input) =>
      input.trust ? { ok: true, sessionId: `s-${input.cwd.slice(-3)}` } : (new Promise<LaunchResult>((resolve) => (answers[input.cwd] = resolve)) as unknown as LaunchResult),
    );
    render(<KanbanPage params={{}} />);
    for (const label of ["issue-2-y", "issue-1-x"]) {
      await userEvent.click(screen.getByRole("button", { name: `${label} のメニュー` }));
      await userEvent.click(screen.getByRole("menuitem", { name: "セッションを起動して開く" }));
    }
    await act(async () => {
      answers["/work/issue-1-x"]!({ ok: false, error: "trust", needsTrust: true });
      answers["/work/issue-2-y"]!({ ok: false, error: "trust", needsTrust: true });
    });
    const asked = () => within(screen.getByRole("dialog", { name: "このフォルダーを信頼しますか" }));
    await waitFor(() => expect(asked().getByText("/work/issue-1-x")).toBeTruthy());
    await answerTrust(screen.getByRole("dialog"), "信頼して起動する");
    await waitFor(() => expect(asked().getByText("/work/issue-2-y")).toBeTruthy());
    expect(sdk.nav.openSession).not.toHaveBeenCalled();
    await answerTrust(screen.getByRole("dialog"), "信頼して起動する");
    await waitFor(() => expect(sdk.nav.openSession).toHaveBeenCalledWith("m1", "s-2-y"));
    expect(sdk.launchSession.mock.calls.flatMap(([input]) => (input.trust ? [input.cwd] : []))).toEqual(["/work/issue-1-x", "/work/issue-2-y"]);
  });

  it("starts nothing when the person does not trust the folder", async () => {
    set({ machines: [machine({ canLaunch: true })] });
    respond({ board: { data: board() } });
    sdk.launchSession.mockReturnValue({ ok: false, error: "trust", needsTrust: true });
    render(<KanbanPage params={{}} />);
    await userEvent.click(screen.getByRole("button", { name: "issue-1-x のメニュー" }));
    await userEvent.click(screen.getByRole("menuitem", { name: "セッションを起動して開く" }));
    await answerTrust(await screen.findByRole("dialog", { name: "このフォルダーを信頼しますか" }), "やめる");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(sdk.launchSession).toHaveBeenCalledTimes(1);
    expect(sdk.nav.openSession).not.toHaveBeenCalled();
  });

  it("asks again whether to trust the folder when a card's session is started again after the person said no", async () => {
    set({ machines: [machine({ canLaunch: true })] });
    respond({ board: { data: board() } });
    sdk.launchSession.mockReturnValue({ ok: false, error: "trust", needsTrust: true });
    render(<KanbanPage params={{}} />);
    for (const times of [1, 2]) {
      await userEvent.click(screen.getByRole("button", { name: "issue-1-x のメニュー" }));
      await userEvent.click(screen.getByRole("menuitem", { name: "セッションを起動して開く" }));
      await answerTrust(await screen.findByRole("dialog", { name: "このフォルダーを信頼しますか" }), "やめる");
      await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
      expect(sdk.launchSession).toHaveBeenCalledTimes(times);
    }
  });

  it("keeps the note being written for Blocked while the board cannot be read, and closes the dialog once the board has the card no more", async () => {
    set({ machines: [machine()] });
    respond({ board: { data: board() } });
    render(<KanbanPage params={{}} />);
    await userEvent.click(screen.getByRole("button", { name: "issue-1-x のメニュー" }));
    await userEvent.click(screen.getByRole("menuitem", { name: "Blocked にする" }));
    await userEvent.type(within(await screen.findByRole("dialog")).getByRole("textbox"), "レビューの返事");
    const note = () => within(screen.getByRole("dialog", { name: "Blocked にする" })).getByRole("textbox");

    act(() => set({ machines: [machine({ connected: false })] }));
    expect(note()).toHaveProperty("value", "レビューの返事");
    // Back with a daemon part that started again: it has read none of the repositories yet.
    act(() => respond({ board: { data: board({ repos: [], checking: true }) } }));
    act(() => set({ machines: [machine()] }));
    expect(note()).toHaveProperty("value", "レビューの返事");
    act(() => respond({ board: { data: board() } }));
    expect(note()).toHaveProperty("value", "レビューの返事");

    const gone = board();
    gone.repos[0]!.worktrees = [];
    act(() => respond({ board: { data: gone } }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(callsOf("block")).toEqual([]);
  });

  describe("the cards' places", () => {
    const tokens = (n: number) => ({ input: n, output: n, cacheWrite: 0, cacheRead: n });
    /** A board whose repository uses the board plugin "flow", which the daemon part runs as `state`. */
    const flowBoard = (state: (card: StateCard) => unknown) => {
      const watched = board({ plugins: { "/work/app": "flow" }, pluginsVersion: "v1" });
      watched.repos[0]!.plugin = "flow";
      respond({ board: { data: watched }, plugins: { data: pluginSet("v1", ["flow"]) } });
      answerCalls({ place: placing({ v1: { flow: { state } } }, () => watched.repos) });
    };

    it("asks the board plugin nothing again while only a session's tokens change, and again once its status does, with the card's marks", async () => {
      const place = vi.fn((card: StateCard) => {
        const busy = card.sessions.some((s) => s.status === "busy");
        return busy ? { column: "agent", marks: [{ text: "実装中" }] } : { column: "mine", marks: [{ text: "返事を待つ" }] };
      });
      const at = (status: "busy" | "waiting", n: number) => [machine({ sessions: [session({ cwd: "/work/issue-1-x", status, tokens: tokens(n) })] })];
      set({ machines: at("busy", 0) });
      flowBoard(place);
      render(<KanbanPage params={{}} />);
      const agent = await screen.findByRole("region", { name: "エージェント作業中：1 枚" });
      expect(within(agent).getByText("実装中")).toBeTruthy();
      expect(within(agent).getByText("Claude Code 作業中")).toBeTruthy();
      const asked = place.mock.calls.length;
      expect(asked).toBeGreaterThan(0);

      for (let n = 1; n <= 100; n++) await act(async () => set({ machines: at("busy", n) }));
      expect(place).toHaveBeenCalledTimes(asked);
      expect(screen.getByRole("region", { name: "エージェント作業中：1 枚" })).toBeTruthy();

      await act(async () => set({ machines: at("waiting", 100) }));
      const mine = await screen.findByRole("region", { name: "自分の番：1 枚" });
      expect(place.mock.calls.length).toBeGreaterThan(asked);
      expect(place.mock.lastCall?.[0].sessions).toEqual([{ sessionId: "s1", status: "waiting" }]);
      expect(within(mine).getByText("返事を待つ")).toBeTruthy();
      expect(within(mine).getByText("Claude Code 答え待ち")).toBeTruthy();
      expect(screen.queryByText("Claude Code 作業中")).toBeNull();
    });

    it("keeps the dialog and the note being written for Blocked when the card goes to another column, and puts the card in Blocked with it", async () => {
      const at = (status: "busy" | "idle") => [machine({ sessions: [session({ cwd: "/work/issue-1-x", status })] })];
      set({ machines: at("busy") });
      flowBoard((card) => ({ column: card.sessions.some((s) => s.status === "busy") ? "agent" : "mine" }));
      render(<KanbanPage params={{}} />);
      await screen.findByRole("region", { name: "エージェント作業中：1 枚" });
      await userEvent.click(screen.getByRole("button", { name: "issue-1-x のメニュー" }));
      await userEvent.click(screen.getByRole("menuitem", { name: "Blocked にする" }));
      await userEvent.type(within(await screen.findByRole("dialog")).getByRole("textbox"), "レビューの返事");

      await act(async () => set({ machines: at("idle") }));
      await screen.findByRole("region", { name: "自分の番：1 枚", hidden: true });
      const dialog = screen.getByRole("dialog", { name: "Blocked にする" });
      expect(within(dialog).getByRole("textbox")).toHaveProperty("value", "レビューの返事");
      await userEvent.click(within(dialog).getByRole("button", { name: "Blocked にする" }));
      await waitFor(() => expect(callsOf("block")).toEqual([{ primary: "/work/app", path: "/work/issue-1-x", note: "レビューの返事" }]));
      await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    });

    it("shows a Gasho session's new name on its card, and the session used last first on the card's menu, without asking the board plugin again", async () => {
      const place = vi.fn(() => ({ column: "mine" }));
      const at = (names: [string, string], used: [number, number]) => [
        machine({
          sessions: [
            session({ sessionId: "s1", cwd: "/work/issue-1-x", managed: true, name: names[0], lastActivityAt: used[0] }),
            session({ sessionId: "s2", cwd: "/work/issue-1-x", managed: true, name: names[1], lastActivityAt: used[1] }),
          ],
        }),
      ];
      set({ machines: at(["実装", "レビュー"], [NOW - 60_000, NOW - 120_000]) });
      flowBoard(place);
      render(<KanbanPage params={{}} />);
      expect(await screen.findByRole("button", { name: "実装" })).toBeTruthy();
      const asked = place.mock.calls.length;

      await act(async () => set({ machines: at(["実装する", "レビュー"], [NOW - 60_000, NOW - 120_000]) }));
      expect(screen.getByRole("button", { name: "実装する" })).toBeTruthy();
      expect(screen.queryByRole("button", { name: "実装" })).toBeNull();
      const opened = async () => {
        await userEvent.click(screen.getByRole("button", { name: "issue-1-x のメニュー" }));
        const names = screen.getAllByRole("menuitem").flatMap((e) => (e.textContent?.endsWith(" を開く") ? [e.textContent] : []));
        await userEvent.keyboard("{Escape}");
        return names;
      };
      expect(await opened()).toEqual(["実装する を開く", "レビュー を開く"]);

      await act(async () => set({ machines: at(["実装する", "レビュー"], [NOW - 60_000, NOW - 1_000]) }));
      expect(await opened()).toEqual(["レビュー を開く", "実装する を開く"]);
      expect(place).toHaveBeenCalledTimes(asked);
    });
  });

  describe("what the daemon part answers for the cards", () => {
    /** A board whose two worktrees, and their repository, use the board plugin "flow". */
    const flowBoard = (over: Partial<Board> = {}) => {
      const watched = board({ plugins: { "/work/app": "flow" }, pluginsVersion: "v1", ...over });
      Object.assign(watched.repos[0]!, { plugin: "flow", worktrees: [{ branch: "feat/1-x", path: "/work/issue-1-x" }, { branch: "feat/2-y", path: "/work/issue-2-y" }] });
      return watched;
    };
    const X = "4rtofl/app:/work/issue-1-x";
    const Y = "4rtofl/app:/work/issue-2-y";
    const column = (name: string) => screen.findByRole("region", { name });

    it("shows the sample's columns, marks, instructions and headings, asking with the cards and running nothing here", async () => {
      const made = vi.spyOn(URL, "createObjectURL");
      set({ machines: [machine({ canLaunch: true, sessions: [session({ cwd: "/work/issue-2-y", status: "busy" })] })] });
      const watched = flowBoard();
      watched.repos[0]!.plugin = "example";
      watched.repos[0]!.fetched = { prs: {}, stacks: { dev1: { path: "/work/issue-1-x", started: NOW - 120_000, seen: NOW - 60_000, running: [] } } };
      respond({ board: { data: watched }, plugins: { data: pluginSet("v1", ["example"]) } });
      answerCalls({ place: placing({ v1: { example: { state: sampleState, headings: sampleHeadings } } }, () => watched.repos) });
      render(<KanbanPage params={{}} />);
      const mine = await column("自分の番：1 枚");
      expect(within(mine).getByText("PR がまだない")).toBeTruthy();
      expect(within(mine).getByText("dev1")).toBeTruthy();
      expect(within(await column("エージェント作業中：1 枚")).getByText("Claude が作業している")).toBeTruthy();
      expect(within(screen.getByRole("group", { name: "カンバン用のプラグインの見出し" })).getByText("dev1")).toBeTruthy();
      await userEvent.click(screen.getByRole("button", { name: "issue-1-x のメニュー" }));
      expect(screen.getByRole("menuitem", { name: "Issue を実装する" })).toBeTruthy();
      expect(callsOf("place")).toHaveLength(1);
      expect(callsOf("place")[0]).toMatchObject({ version: "v1", repos: [{ path: "/work/app", plugin: "example", cards: [{ id: X, sessions: [] }, { id: Y, sessions: [{ sessionId: "s1", status: "busy" }] }] }] });
      expect(made).not.toHaveBeenCalled();
      made.mockRestore();
    });

    it("shows only the headings there are now of two clones of one repository", async () => {
      set({ machines: [machine()] });
      const clones = () => {
        const watched = flowBoard({ watched: ["/work/app", "/work/app2"], plugins: { "/work/app": "flow", "/work/app2": "flow" } });
        watched.repos.push({ ...watched.repos[0]!, primary: { path: "/work/app2", branch: "main" }, worktrees: [] });
        return watched;
      };
      let headings: Record<string, string[]> = { "/work/app": ["dev1", "dev2"], "/work/app2": ["dev3", "dev4"] };
      const flow = { state: () => ({ column: "mine" }), headings: (repo: { primary: { path: string } }) => (headings[repo.primary.path] ?? []).map((label) => ({ label })) };
      const plugins = { data: pluginSet("v1", ["flow"]) };
      respond({ board: { data: clones() }, plugins });
      answerCalls({ place: placing({ v1: { flow } }, () => clones().repos) });
      render(<KanbanPage params={{}} />);
      const shown = () => [...screen.getByRole("group", { name: "カンバン用のプラグインの見出し" }).children].map((e) => e.textContent);
      await waitFor(() => expect(shown()).toEqual(["dev1", "dev2", "dev3", "dev4"]));

      headings = { "/work/app": ["dev1"], "/work/app2": ["dev4"] };
      act(() => respond({ board: { data: clones() }, plugins }));
      await waitFor(() => expect(shown()).toEqual(["dev1", "dev4"]));
    });

    it("drops an unknown column, a text that is no text and one that is too long, and shows the rest", async () => {
      set({ machines: [machine({ canLaunch: true })] });
      const watched = flowBoard();
      respond({ board: { data: watched }, plugins: { data: pluginSet("v1", ["flow"]) } });
      const long = "長".repeat(20_001);
      const answer = {
        repos: [
          {
            path: "/work/app",
            cards: [
              { id: X, column: "blocked", reason: { text: "知らない列の理由" }, marks: [{ text: "知らない列の印" }] },
              {
                id: Y,
                column: "review",
                reason: { text: { toString: "x" } },
                marks: [{ text: 5 }, { text: long }, null, { text: "残る印", detail: long, active: "yes" }],
                actions: [{ label: "長い指示", text: long }, { label: ["x"], text: "x" }, "x", { label: "残る指示", text: "/review" }],
              },
              { id: "4rtofl/app:/elsewhere", column: "done" },
            ],
            headings: [{ label: long }, { label: 1 }, 7, { label: "残る見出し", text: {}, at: "yesterday", active: 1, detail: long }],
          },
        ],
      };
      answerCalls({ place: { ok: true, data: answer } });
      render(<KanbanPage params={{}} />);
      const review = await column("レビュー待ち：1 枚");
      expect(review.textContent).toContain("issue-2-y");
      const mine = await column("自分の番：1 枚");
      expect(within(mine).getByText("列を決められませんでした（flow）")).toBeTruthy();
      expect(document.body.textContent).not.toMatch(/知らない列の|長長|object Object/);
      expect(screen.getByRole("group", { name: "カンバン用のプラグインの見出し" }).textContent).toBe("残る見出し");
      expect(screen.getByRole("region", { name: "完了：0 枚" })).toBeTruthy();
      // The marks and the instructions of a one-line card are on its menu.
      await userEvent.click(within(review).getByRole("button", { name: /issue-2-y/ }));
      const menu = screen.getByRole("menu");
      expect(within(menu).getByText(/残る印/)).toBeTruthy();
      expect(within(menu).getByRole("menuitem", { name: "残る指示" })).toBeTruthy();
      expect(within(menu).queryByRole("menuitem", { name: "長い指示" })).toBeNull();
    });

    it("keeps the board, every card in the first column, whatever else comes in place of an answer", async () => {
      set({ machines: [machine()] });
      for (const data of [undefined, null, "x", 5, [], { repos: 5 }, { repos: [null, { path: "/work/app" }] }, { repos: [{ path: "/work/app", cards: [null, 1, { id: 5 }], headings: "x", error: {} }] }]) {
        const watched = flowBoard();
        respond({ board: { data: watched }, plugins: { data: pluginSet("v1", ["flow"]) } });
        answerCalls({ place: { ok: true, data } });
        const page = render(<KanbanPage params={{}} />);
        const mine = await column("自分の番：2 枚");
        expect(within(mine).getAllByText("列を決められませんでした（flow）")).toHaveLength(2);
        page.unmount();
      }
    });

    it("asks to update the kanban, and uses no board plugin, on a working server whose daemon part gives code instead", async () => {
      const made = vi.spyOn(URL, "createObjectURL");
      set({ machines: [machine()] });
      const { places: _, ...older } = pluginSet("v1", ["flow"]);
      const code = 'export const state = () => ({ column: "done", reason: "ここでは動かさない" });';
      respond({ board: { data: flowBoard() }, plugins: { data: { ...older, plugins: [{ name: "flow", hash: "h", modules: { "flow/index.ts": { code, imports: [] } } }] } } });
      render(<KanbanPage params={{}} />);
      const alert = (await screen.findByText("カンバン用のプラグインを使えない working server があります")).closest('[role="alert"]') as HTMLElement;
      expect(within(alert).getByText("mac：カンバンの daemon の部分が古い版です。カンバンを更新してください。")).toBeTruthy();
      const mine = screen.getByRole("region", { name: "自分の番：2 枚" });
      expect(within(mine).queryByText(/列を決められませんでした/)).toBeNull();
      await act(async () => {});
      expect(callsOf("place")).toEqual([]);
      expect(made).not.toHaveBeenCalled();
      made.mockRestore();
    });

    it("places each working server's cards by its own answer alone, also when both say the same version, plugin and card", async () => {
      set({ machines: [machine(), machine({ id: "m2", name: "mini" })] });
      const watched = flowBoard();
      respond({ board: { data: watched }, plugins: { data: pluginSet("v1", ["flow"]) } });
      const own = { m1: placing({ v1: { flow: { state: () => ({ column: "review", reason: "mac の理由" }) } } }, () => watched.repos), m2: placing({ v1: { flow: { state: () => ({ column: "done", reason: "mini の理由" }) } } }, () => watched.repos) };
      sdk.call.mockImplementation((t) => (t.method === "place" ? own[t.machine as "m1" | "m2"](t.params as PlaceAsk) : undefined));
      render(<KanbanPage params={{}} />);
      const review = await column("レビュー待ち：2 枚");
      const done = await column("完了：2 枚");
      expect(review.innerHTML).toContain("mac");
      expect(review.innerHTML).not.toContain("mini");
      expect(done.innerHTML).toContain("mini");
      expect(done.innerHTML).not.toContain("mac");
    });

    it("draws the open board again when a file of the board plugins is saved, and when the board is read again", async () => {
      set({ machines: [machine()] });
      const watched = flowBoard();
      let saved = "v1";
      const plugins = folder([pluginSet("v1", ["flow"]), pluginSet("v2", ["flow"])], () => saved);
      respond({ board: { data: watched }, plugins });
      const after = { state: (_: StateCard, fetched?: { ci?: string }) => ({ column: fetched?.ci === "pending" ? "github" : "review" }) };
      let repos = watched.repos;
      answerCalls({ place: placing({ v1: { flow: { state: () => ({ column: "agent" }) } }, v2: { flow: after } }, () => repos) });
      render(<KanbanPage params={{}} />);
      await column("エージェント作業中：2 枚");
      expect(sdk.reload).not.toHaveBeenCalled();

      saved = "v2";
      act(() => respond({ board: { data: watched }, plugins }));
      await column("レビュー待ち：2 枚");
      expect(screen.getByRole("region", { name: "エージェント作業中：0 枚" })).toBeTruthy();
      // Its new `fetch` runs: the board is asked for now, rather than in a minute.
      expect(sdk.reload.mock.calls).toEqual([["board"]]);

      // What the saved `fetch` gave comes with the next board.
      const read = flowBoard();
      read.repos[0]!.fetched = { ci: "pending" };
      repos = read.repos;
      act(() => respond({ board: { data: read }, plugins }));
      await column("GitHub 待ち：2 枚");
    });

    it("keeps the cards where they were, and says so, while the daemon part does not answer, and asks again once the connection is back", async () => {
      set({ machines: [machine()] });
      const watched = flowBoard();
      respond({ board: { data: watched }, plugins: { data: pluginSet("v1", ["flow"]) } });
      answerCalls({ place: placing({ v1: { flow: { state: () => ({ column: "review" }) } } }, () => watched.repos) });
      render(<KanbanPage params={{}} />);
      await column("レビュー待ち：2 枚");

      const more = flowBoard();
      more.repos[0]!.worktrees.push({ branch: "feat/3-z", path: "/work/issue-3-z" });
      answerCalls({ place: { ok: false, error: "応答がありませんでした。" } });
      act(() => respond({ board: { data: more }, plugins: { data: pluginSet("v1", ["flow"]) } }));
      expect(await screen.findByText("mac：応答がありませんでした。")).toBeTruthy();
      expect(screen.getByRole("region", { name: "レビュー待ち：2 枚" })).toBeTruthy();
      expect(screen.getByRole("region", { name: "自分の番：1 枚" }).textContent).toContain("issue-3-z");

      // The connection closed before the answer: asked again at once, on the new one.
      let closed = true;
      const answers = placing({ v1: { flow: { state: () => ({ column: "done" }) } } }, () => more.repos);
      answerCalls({
        place: (ask: PlaceAsk) => {
          if (!closed) return answers(ask);
          closed = false;
          return { ok: false, error: "Gasho サーバーとの接続が切れたので、結果が分かりません。", unknown: true };
        },
      });
      act(() => respond({ board: { data: flowBoard({ repos: structuredClone(more.repos) }) }, plugins: { data: pluginSet("v1", ["flow"]) } }));
      await column("完了：2 枚");
      expect(screen.queryByText(/^mac：/)).toBeNull();
    });
  });

  describe("プラグインを作る", () => {
    const open = () => userEvent.click(screen.getByRole("button", { name: "プラグインを作る" }));
    const statusText = (text: string) => screen.queryAllByRole("status").some((e) => e.textContent === text);

    it("keeps the board plugins as they were while Claude works on them, then reads them again once, framing the cards that moved", async () => {
      const mine = { state: () => ({ column: "mine" }) };
      let back = false;
      const moves = { state: () => (back ? { column: "mine" } : { column: "review", reason: "レビューする" }) };
      const before = pluginSet("v1", ["flow"]);
      // Saved while Claude works: flow moves the card, and another plugin is half written.
      const after = pluginSet("v2", ["flow"], [{ plugin: "other", file: "other/index.ts", line: 3, error: "書きかけ" }]);
      let saved = "v1";
      const chat = (status: "busy" | "idle") => machine({ sessions: [session({ sessionId: "chat", cwd: "/data/plugins", status })] });
      set({ machines: [chat("busy")], pluginState: { chatTarget: { machine: "m1", plugin: "flow" } } });
      const watched = board({ plugins: { "/work/app": "flow" }, pluginsVersion: "v1" });
      watched.repos[0]!.plugin = "flow";
      // Saved again later, with the card where it was: that reading is no work of Claude's to tell.
      const again = pluginSet("v3", ["flow"]);
      const answers = (data: Board) =>
        respond({ board: { data }, plugins: folder([before, after, again], () => saved), chats: { data: { flow: "chat" } } });
      answers(watched);
      answerCalls({ place: placing({ v1: { flow: mine }, v2: { flow: moves }, v3: { flow: mine } }, () => watched.repos) });
      render(<KanbanPage params={{}} />);
      await screen.findByRole("region", { name: "自分の番：1 枚" });
      await open();
      expect(screen.getByRole("log", { name: "会話 m1/chat" })).toBeTruthy();
      expect(sdk.messageInput).toHaveBeenLastCalledWith(expect.objectContaining({ machine: "m1", sessionId: "chat" }));
      expect(screen.getByText("作業が終わったら、ボードを描き直します")).toBeTruthy();

      saved = "v2";
      await act(async () => answers(watched));
      expect((callsOf("place").at(-1) as PlaceAsk).version).toBe("v1");
      expect(lastRequest("plugins")?.params).toEqual({ seen: "v1 v1" });
      expect(screen.queryByText("読み込めないカンバン用のプラグインがあります")).toBeNull();
      expect(screen.getByRole("region", { name: "自分の番：1 枚" })).toBeTruthy();

      act(() => set({ machines: [chat("idle")] }));
      await waitFor(() => expect(statusText("flow を読み込み直しました。1 枚のカードの列が変わりました。")).toBe(true));
      expect(lastRequest("plugins")?.params).toEqual({ seen: "v2 v1" });
      expect(within(screen.getByRole("region", { name: "レビュー待ち：1 枚" })).getByText("自分の番から")).toBeTruthy();
      expect(screen.getByText("読み込めないカンバン用のプラグインがあります")).toBeTruthy();
      expect(screen.queryByText("作業が終わったら、ボードを描き直します")).toBeNull();

      // The board's own refresh later puts the card back where it was: it no longer shows as one that moved.
      back = true;
      act(() => answers({ ...watched, updatedAt: NOW - 10_000 }));
      await waitFor(() => expect(statusText("flow を読み込み直しました。列が変わったカードはありません。")).toBe(true));
      expect(screen.queryByText("自分の番から")).toBeNull();

      saved = "v3";
      act(() => answers({ ...watched, updatedAt: NOW - 10_000 }));
      await waitFor(() => expect(screen.getByRole("region", { name: "自分の番：1 枚" })).toBeTruthy());
      expect(statusText("flow を読み込み直しました。1 枚のカードの列が変わりました。")).toBe(false);
      expect(screen.queryByText("自分の番から")).toBeNull();
    });

    it("waits for the board plugins as they are after Claude's work, not as they were read last during it", async () => {
      const chat = (status: "busy" | "idle") => machine({ sessions: [session({ sessionId: "chat", cwd: "/data/plugins", status })] });
      set({ machines: [chat("busy")], pluginState: { chatTarget: { machine: "m1", plugin: "flow" } } });
      const watched = board({ plugins: { "/work/app": "flow" }, pluginsVersion: "v1" });
      watched.repos[0]!.plugin = "flow";
      const [before, after] = [pluginSet("v1", ["flow"]), pluginSet("v2", ["flow"])];
      const answers = (now: PluginSet, at: number, loading = false) => respond({ board: { data: watched }, plugins: (p?: { seen: string }) => ({ data: p?.seen.includes("v2") ? after : p ? before : now, at, loading: loading && !p }), chats: { data: { flow: "chat" } } });
      answers(before, Date.now());
      answerCalls({ place: placing({ v1: { flow: { state: () => ({ column: "mine" }) } }, v2: { flow: { state: () => ({ column: "review" }) } } }, () => watched.repos) });
      render(<KanbanPage params={{}} />);
      await screen.findByRole("region", { name: "自分の番：1 枚" });
      await open();
      // Saved just before the work ended: the last answer is from before that.
      answers(before, Date.now() - 1000);
      await act(async () => set({ machines: [chat("idle")] }));
      expect(sdk.reload).toHaveBeenCalledWith("plugins");
      expect(screen.queryByText(/を読み込み直しました/)).toBeNull();
      // Asked for before the work ended, and answered after it: the answer to the question from after it is still to come.
      await act(async () => answers(before, Date.now(), true));
      expect(screen.queryByText(/を読み込み直しました/)).toBeNull();

      act(() => answers(after, Date.now()));
      await waitFor(() => expect(statusText("flow を読み込み直しました。1 枚のカードの列が変わりました。")).toBe(true));
    });

    it("makes a new board plugin: asks to trust the folder, makes it from the sample, uses it for the repositories chosen, and sends the request", async () => {
      set({ machines: [machine({ canLaunch: true })] });
      respond({ board: { data: board({ pluginsVersion: "v1" }) }, plugins: { data: pluginSet("v1", ["example"]) }, chats: { data: {} } });
      sdk.launchSession.mockReturnValueOnce({ ok: false, error: "trust", needsTrust: true });
      render(<KanbanPage params={{}} />);
      await open();
      expect(screen.getByText("新しいプラグイン")).toBeTruthy();
      await userEvent.type(screen.getByRole("textbox", { name: "名前" }), "ci-flow");
      await userEvent.click(screen.getByRole("checkbox", { name: "4rtofl/app" }));
      await userEvent.click(screen.getByRole("button", { name: "CI が落ちている PR のカードを「自分の番」に置く" }));
      expect(screen.getByText("送ると ci-flow を作り、app で使います")).toBeTruthy();
      await userEvent.click(screen.getByRole("button", { name: "送る" }));

      await answerTrust(await screen.findByRole("dialog", { name: "このフォルダーを信頼しますか" }), "信頼して起動する");
      await waitFor(() => expect(sdk.sendInput).toHaveBeenCalledTimes(1));
      expect(sdk.launchSession).toHaveBeenLastCalledWith({ machine: "m1", cwd: "/data/plugins", trust: true });
      expect(callsOf("createPlugin")).toEqual([{ name: "ci-flow", sample: true }]);
      expect(callsOf("watch")).toEqual([{ paths: ["/work/app"], plugins: { "/work/app": "ci-flow" } }]);
      expect(callsOf("rememberChat")).toEqual([{ plugin: "ci-flow", sessionId: "launched" }]);
      const sent = sdk.sendInput.mock.calls[0]![0];
      expect(sent).toMatchObject({ machine: "m1", sessionId: "launched" });
      expect(sent.text).toContain("ci-flow/ に、カンバン用のプラグイン「ci-flow」を作ってください。");
      expect(sent.text).toContain("見本（example/）を写してあります。");
      expect(sent.text).toContain("4rtofl/app のカードに使います。");
      expect(sent.text.endsWith("CI が落ちている PR のカードを「自分の番」に置く")).toBe(true);
    });

    describe("what is written for a board plugin", () => {
      /** A working server that keeps the plugins' conversations as the daemon part does; `over`: other answers of its methods. */
      const working = (over: Parameters<typeof answerCalls>[0] = {}) => {
        set({ machines: [machine({ canLaunch: true })] });
        const chats: Record<string, string> = {};
        const answers = () => respond({ board: { data: board({ pluginsVersion: "v1" }) }, plugins: { data: pluginSet("v1", ["example"]) }, chats: { data: { ...chats } } });
        answers();
        answerCalls({
          chats: () => ({ ok: true, data: { ...chats } }),
          rememberChat: ({ plugin, sessionId }: { plugin: string; sessionId: string }) => {
            chats[plugin] = sessionId;
            act(answers);
            return { ok: true, data: undefined };
          },
          ...over,
        });
      };
      const name = () => screen.getByRole("textbox", { name: "名前" });
      const request = () => screen.getByRole("textbox", { name: "頼むこと" });
      const send = () => userEvent.click(screen.getByRole("button", { name: "送る" }));
      const chosen = () => screen.getByRole("combobox", { name: "プラグイン" });
      const write = async () => {
        await open();
        await userEvent.type(name(), "ci-flow");
        await userEvent.click(screen.getByRole("checkbox", { name: "4rtofl/app" }));
        await userEvent.type(request(), "CI を見る");
      };

      it("stays in the new plugin's conversation when it could not be sent, and is sent again from there as it was", async () => {
        working();
        sdk.sendInput.mockReturnValueOnce({ ok: false, error: "送れませんでした。" });
        render(<KanbanPage params={{}} />);
        await write();
        await send();
        expect(await screen.findByText("送れませんでした。")).toBeTruthy();
        // Before Gasho lists the session started, and once it does.
        expect(chosen()).toHaveProperty("value", JSON.stringify(["m1", "ci-flow"]));
        expect(request()).toHaveProperty("value", "CI を見る");
        act(() => set({ machines: [machine({ canLaunch: true, sessions: [session({ sessionId: "launched", cwd: "/data/plugins" })] })] }));
        expect(screen.getByRole("log", { name: "会話 m1/launched" })).toBeTruthy();
        expect(request()).toHaveProperty("value", "CI を見る");

        await send();
        await waitFor(() => expect(sdk.sendInput).toHaveBeenCalledTimes(2));
        expect(sdk.sendInput.mock.calls[1]).toEqual(sdk.sendInput.mock.calls[0]);
        expect(sdk.launchSession).toHaveBeenCalledTimes(1);
        expect(callsOf("createPlugin")).toHaveLength(1);
        // Sent: the conversation's own box takes its place, and another new plugin starts with nothing written.
        expect(await screen.findByRole("group", { name: "入力欄 m1/launched" })).toBeTruthy();
        expect(screen.queryByRole("textbox", { name: "頼むこと" })).toBeNull();
        await userEvent.click(screen.getByRole("button", { name: "新しく作る" }));
        expect(name()).toHaveProperty("value", "");
        expect(request()).toHaveProperty("value", "");
      });

      it("stays in the new plugin's conversation when no session started, and starts one when it is sent again", async () => {
        working();
        sdk.launchSession.mockReturnValueOnce({ ok: false, error: "trust", needsTrust: true }).mockReturnValueOnce({ ok: false, error: "claude が見つかりません" });
        render(<KanbanPage params={{}} />);
        await write();
        await send();
        await answerTrust(await screen.findByRole("dialog", { name: "このフォルダーを信頼しますか" }), "やめる");
        await waitFor(() => expect(chosen()).toHaveProperty("value", JSON.stringify(["m1", "ci-flow"])));
        expect(request()).toHaveProperty("value", "CI を見る");
        await waitFor(() => expect(screen.getByRole("button", { name: "送る" })).toHaveProperty("disabled", false));
        await send();
        expect(await screen.findByText("claude が見つかりません")).toBeTruthy();
        expect(request()).toHaveProperty("value", "CI を見る");
        expect(sdk.sendInput).not.toHaveBeenCalled();

        await send();
        await waitFor(() => expect(sdk.sendInput).toHaveBeenCalledTimes(1));
        const { text } = sdk.sendInput.mock.calls[0]![0];
        expect(text).toContain("ci-flow/ に、カンバン用のプラグイン「ci-flow」を作ってください。");
        expect(text).toContain("見本（example/）を写してあります。");
        expect(text).toContain("4rtofl/app のカードに使います。");
        expect(text.endsWith("CI を見る")).toBe(true);
        expect(callsOf("createPlugin")).toHaveLength(1);
        expect(callsOf("watch")).toEqual([{ paths: ["/work/app"], plugins: { "/work/app": "ci-flow" } }]);
      });

      it("starts no session, and stays as it was, when the plugin's folder cannot be made", async () => {
        working({ createPlugin: { ok: false, error: "ci-flow を作れませんでした：EACCES" } });
        render(<KanbanPage params={{}} />);
        await write();
        for (const times of [1, 2]) {
          await send();
          await waitFor(() => expect(callsOf("createPlugin")).toHaveLength(times));
          expect(await screen.findByText("ci-flow を作れませんでした：EACCES")).toBeTruthy();
          await waitFor(() => expect(screen.getByRole("button", { name: "送る" })).toHaveProperty("disabled", false));
        }
        expect(sdk.launchSession).not.toHaveBeenCalled();
        expect(name()).toHaveProperty("value", "ci-flow");
        expect(request()).toHaveProperty("value", "CI を見る");
      });

      it("is there again once the working server's connection, lost while it was written, is back", async () => {
        working();
        render(<KanbanPage params={{}} />);
        await write();
        await userEvent.click(screen.getByRole("checkbox", { name: "見本（example）を写して始める" }));
        act(() => set({ machines: [machine({ connected: false })] }));
        expect(screen.queryByRole("textbox", { name: "名前" })).toBeNull();
        act(() => set({ machines: [machine({ canLaunch: true })] }));
        expect(name()).toHaveProperty("value", "ci-flow");
        expect(request()).toHaveProperty("value", "CI を見る");
        expect(screen.getByRole("checkbox", { name: "4rtofl/app", checked: true })).toBeTruthy();
        expect(screen.getByRole("checkbox", { name: "見本（example）を写して始める", checked: false })).toBeTruthy();
      });

      /** Holds the next start of a session; the function answers it. */
      const holdLaunch = () => {
        let answer: (r: LaunchResult) => void = () => {};
        sdk.launchSession.mockImplementationOnce(() => new Promise<LaunchResult>((resolve) => (answer = resolve)) as unknown as LaunchResult);
        return () => act(async () => answer({ ok: true, sessionId: "launched" }));
      };
      /** Gasho lists the session started. */
      const list = () => act(() => set({ machines: [machine({ canLaunch: true, sessions: [session({ sessionId: "launched", cwd: "/data/plugins" })] })] }));
      const typeMore = (text: string) => userEvent.type(request(), `{Shift>}{Enter}{/Shift}${text}`);
      const sentTexts = () => sdk.sendInput.mock.calls.map(([input]) => input.text);
      const openFlow = async () => {
        set({ pluginState: { chatTarget: { machine: "m1", plugin: "flow" } } });
        render(<KanbanPage params={{}} />);
        await open();
        await userEvent.type(request(), "CI を見る");
      };

      it("keeps what was typed after it while it was being sent to a plugin there is, and only that, and sends it next", async () => {
        working();
        const launched = holdLaunch();
        await openFlow();
        await send();
        expect(await screen.findByText("セッションを起動しています…")).toBeTruthy();
        await typeMore("Draft も見る");
        await launched();
        await waitFor(() => expect(request()).toHaveProperty("value", "Draft も見る"));
        expect(sentTexts()).toEqual([expect.stringMatching(/\n\nCI を見る$/)]);
        // Once Gasho lists the session, the box is under the conversation.
        list();
        expect(screen.getByRole("log", { name: "会話 m1/launched" })).toBeTruthy();
        expect(request()).toHaveProperty("value", "Draft も見る");

        await send();
        expect(await screen.findByRole("group", { name: "入力欄 m1/launched" })).toBeTruthy();
        expect(screen.queryByRole("textbox", { name: "頼むこと" })).toBeNull();
        expect(sentTexts()).toHaveLength(2);
        expect(sentTexts()[1]).toMatch(/\n\nDraft も見る$/);
      });

      it("stays as it is now when it was changed, not only added to, while it was being sent", async () => {
        working();
        const launched = holdLaunch();
        await openFlow();
        await send();
        await userEvent.type(request(), "ラベル", { initialSelectionStart: 0, initialSelectionEnd: "CI".length });
        await launched();
        await waitFor(() => expect(sentTexts()).toEqual([expect.stringMatching(/\n\nCI を見る$/)]));
        await waitFor(() => expect(screen.getByRole("button", { name: "送る" })).toHaveProperty("disabled", false));
        expect(request()).toHaveProperty("value", "ラベル を見る");
      });

      it("stays with what was typed after it when it could not be sent to a plugin there is", async () => {
        working();
        sdk.sendInput.mockReturnValueOnce({ ok: false, error: "送れませんでした。" });
        const launched = holdLaunch();
        await openFlow();
        await send();
        await typeMore("Draft も見る");
        await launched();
        expect(await screen.findByText("送れませんでした。")).toBeTruthy();
        expect(request()).toHaveProperty("value", "CI を見る\nDraft も見る");
      });

      it("keeps what was typed after it while the new plugin's folder was made, and does not send it as what the plugin is for", async () => {
        let made: () => void = () => {};
        working({ createPlugin: () => new Promise((resolve) => (made = () => resolve({ ok: true, data: undefined }))) });
        render(<KanbanPage params={{}} />);
        await write();
        await send();
        expect(await screen.findByText("ci-flow を作っています…")).toBeTruthy();
        await typeMore("Draft も見る");
        await act(async () => made());
        await waitFor(() => expect(sentTexts()).toEqual([expect.stringMatching(/を作ってください。[^]*\n\nCI を見る$/)]));
        await waitFor(() => expect(request()).toHaveProperty("value", "Draft も見る"));

        await send();
        await waitFor(() => expect(sentTexts()).toHaveLength(2));
        expect(sentTexts()[1]).toMatch(/「ci-flow」について頼みます。[^]*\n\nDraft も見る$/);
      });

      it("keeps what was typed after it while the new plugin's session started", async () => {
        working();
        const launched = holdLaunch();
        render(<KanbanPage params={{}} />);
        await write();
        await send();
        expect(await screen.findByText("セッションを起動しています…")).toBeTruthy();
        await typeMore("Draft も見る");
        await launched();
        await waitFor(() => expect(sentTexts()).toEqual([expect.stringMatching(/\n\nCI を見る$/)]));
        await waitFor(() => expect(request()).toHaveProperty("value", "Draft も見る"));
      });

      it("stays with what was typed after it, as what the new plugin is for, when it could not be sent", async () => {
        let made: () => void = () => {};
        working({ createPlugin: () => new Promise((resolve) => (made = () => resolve({ ok: true, data: undefined }))) });
        sdk.sendInput.mockReturnValueOnce({ ok: false, error: "送れませんでした。" });
        const launched = holdLaunch();
        render(<KanbanPage params={{}} />);
        await write();
        await send();
        await typeMore("Draft も見る");
        await act(async () => made());
        expect(await screen.findByText("セッションを起動しています…")).toBeTruthy();
        await typeMore("ラベルも見る");
        await launched();
        expect(await screen.findByText("送れませんでした。")).toBeTruthy();
        expect(request()).toHaveProperty("value", "CI を見る\nDraft も見る\nラベルも見る");

        await send();
        await waitFor(() => expect(sentTexts()).toHaveLength(2));
        expect(sentTexts()[1]).toMatch(/を作ってください。[^]*\n\nCI を見る\nDraft も見る\nラベルも見る$/);
      });

      it("is gone once it was sent, when nothing was typed meanwhile", async () => {
        working();
        render(<KanbanPage params={{}} />);
        await write();
        await send();
        await waitFor(() => expect(sentTexts()).toHaveLength(1));
        list();
        expect(await screen.findByRole("group", { name: "入力欄 m1/launched" })).toBeTruthy();
        expect(screen.queryByRole("textbox", { name: "頼むこと" })).toBeNull();
      });
    });

    it("opens again the conversation a plugin had, where it was, when its Claude Code ended, and starts anew on 「新しい会話」", async () => {
      set({ machines: [machine()], pluginState: { chatTarget: { machine: "m1", plugin: "flow" } } });
      respond({ board: { data: board({ pluginsVersion: "v1" }) }, plugins: { data: pluginSet("v1", ["flow"]) }, chats: { data: { flow: "old" } } });
      render(<KanbanPage params={{}} />);
      await open();
      await waitFor(() => expect(callsOf("rememberChat")).toEqual([{ plugin: "flow", sessionId: "resumed" }]));
      expect(sdk.resumeSession).toHaveBeenCalledWith({ machine: "m1", sessionId: "old" });

      await userEvent.click(screen.getByRole("button", { name: "新しい会話" }));
      await waitFor(() => expect(callsOf("rememberChat").at(-1)).toEqual({ plugin: "flow" }));
      expect(sdk.resumeSession).toHaveBeenCalledTimes(1);
    });

    it("says why, rather than opening it again, when Gasho never listed the session it started (gasho-daemon without the Beta feature)", async () => {
      set({ machines: [machine()], pluginState: { chatTarget: { machine: "m1", plugin: "flow" }, freshChats: { s9: Date.now() - 60_000 }, listedChats: { s9: false } } });
      respond({ board: { data: board({ pluginsVersion: "v1" }) }, plugins: { data: pluginSet("v1", ["flow"]) }, chats: { data: { flow: "s9" } } });
      render(<KanbanPage params={{}} />);
      await open();
      expect(screen.getByText(/このセッションは Gasho の一覧に出ていないので、会話を出せません。/)).toBeTruthy();
      expect(sdk.resumeSession).not.toHaveBeenCalled();
    });

    it("sends what keeps a board plugin from loading, with its file and line, to its conversation on 「Claude に直してもらう」", async () => {
      set({ machines: [machine({ canLaunch: true })] });
      const broken = pluginSet("v1", [], [{ plugin: "flow", file: "flow/index.ts", line: 12, error: "state を export していません。" }]);
      respond({ board: { data: board({ pluginsVersion: "v1" }) }, plugins: { data: broken }, chats: { data: {} } });
      answerCalls({ chats: { ok: true, data: {} } });
      render(<KanbanPage params={{}} />);
      await userEvent.click(screen.getByRole("button", { name: "Claude に直してもらう" }));
      await waitFor(() => expect(sdk.sendInput).toHaveBeenCalledTimes(1));
      expect(sdk.launchSession).toHaveBeenCalledWith({ machine: "m1", cwd: "/data/plugins" });
      expect(callsOf("rememberChat")).toEqual([{ plugin: "flow", sessionId: "launched" }]);
      expect(sdk.sendInput.mock.calls[0]![0].text).toContain("- flow/index.ts:12：state を export していません。");
      expect(screen.getByRole("complementary", { name: "プラグインを作る" })).toBeTruthy();
    });

    it("on a phone, takes the screen in place of the board, and 「ボード」 shows the board again", async () => {
      const media = vi.spyOn(window, "matchMedia").mockImplementation(
        (query) => ({ matches: false, media: query, addEventListener: () => undefined, removeEventListener: () => undefined }) as unknown as MediaQueryList,
      );
      try {
        set({ machines: [machine()] });
        respond({ board: { data: board({ pluginsVersion: "v1" }) }, plugins: { data: pluginSet("v1", []) }, chats: { data: {} } });
        render(<KanbanPage params={{}} />);
        await open();
        const panel = screen.getByRole("complementary", { name: "プラグインを作る" });
        expect(panel.className).toContain("fixed inset-0");
        expect(screen.queryByRole("heading", { name: "カンバン" })).toBeNull();
        await userEvent.click(within(panel).getByRole("button", { name: "ボード" }));
        expect(screen.getByRole("heading", { name: "カンバン" })).toBeTruthy();
        expect(screen.queryByRole("complementary", { name: "プラグインを作る" })).toBeNull();
      } finally {
        media.mockRestore();
      }
    });
  });
});
