// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { LaunchResult } from "@gasho/plugin-sdk";
import { answerCalls, callsOf, lastRequest, machine, NOW, respond, sdk, session, set } from "../../test/sdk.tsx";
import type { PluginProblem, PluginSet } from "../src/board-code.ts";
import { KanbanPage } from "../src/web/board.tsx";
import type { StateCard } from "../plugins/types.ts";
import type { Board } from "../src/types.ts";

// happy-dom cannot import the board plugins' blob: modules: each plugin's `state` is the one STATES has for its hash.
const STATES = vi.hoisted(() => new Map<string, (card: StateCard) => unknown>());
vi.mock("../src/web/board-plugins.ts", () => {
  const loaded = new WeakMap<object, unknown>();
  return {
    useBoardPlugins: (set: PluginSet | undefined) => {
      if (!set) return undefined;
      if (!loaded.has(set)) loaded.set(set, { version: set.version, plugins: new Map(set.plugins.map((p) => [p.name, { state: STATES.get(p.hash) }])), problems: set.problems });
      return loaded.get(set);
    },
  };
});

const pluginSet = (version: string, plugins: Record<string, string>, problems: PluginProblem[] = []): PluginSet => ({
  dir: "/data/plugins",
  version,
  names: [...new Set([...Object.keys(plugins), ...problems.flatMap((p) => p.plugin ?? [])])].sort(),
  plugins: Object.entries(plugins).map(([name, hash]) => ({ name, hash, modules: {} })),
  problems,
});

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

  describe("the cards' places", () => {
    const tokens = (n: number) => ({ input: n, output: n, cacheWrite: 0, cacheRead: n });
    /** A board whose repository uses the board plugin "flow", run as `state`. */
    const flowBoard = (state: (card: StateCard) => unknown) => {
      STATES.set("flow", state);
      const watched = board({ plugins: { "/work/app": "flow" }, pluginsVersion: "v1" });
      watched.repos[0]!.plugin = "flow";
      respond({ board: { data: watched }, plugins: { data: pluginSet("v1", { flow: "flow" }) } });
    };

    it("asks the board plugin nothing again while only a session's tokens change, and again once its status does, with the card's marks", () => {
      const place = vi.fn((card: StateCard) => {
        const busy = card.sessions.some((s) => s.status === "busy");
        return busy ? { column: "agent", marks: [{ text: "実装中" }] } : { column: "mine", marks: [{ text: "返事を待つ" }] };
      });
      const at = (status: "busy" | "waiting", n: number) => [machine({ sessions: [session({ cwd: "/work/issue-1-x", status, tokens: tokens(n) })] })];
      set({ machines: at("busy", 0) });
      flowBoard(place);
      render(<KanbanPage params={{}} />);
      const agent = screen.getByRole("region", { name: "エージェント作業中：1 枚" });
      expect(within(agent).getByText("実装中")).toBeTruthy();
      expect(within(agent).getByText("Claude Code 作業中")).toBeTruthy();
      const asked = place.mock.calls.length;
      expect(asked).toBeGreaterThan(0);

      for (let n = 1; n <= 100; n++) act(() => set({ machines: at("busy", n) }));
      expect(place).toHaveBeenCalledTimes(asked);
      expect(screen.getByRole("region", { name: "エージェント作業中：1 枚" })).toBeTruthy();

      act(() => set({ machines: at("waiting", 100) }));
      expect(place.mock.calls.length).toBeGreaterThan(asked);
      expect(place.mock.lastCall?.[0].sessions).toEqual([{ sessionId: "s1", status: "waiting" }]);
      const mine = screen.getByRole("region", { name: "自分の番：1 枚" });
      expect(within(mine).getByText("返事を待つ")).toBeTruthy();
      expect(within(mine).getByText("Claude Code 答え待ち")).toBeTruthy();
      expect(screen.queryByText("Claude Code 作業中")).toBeNull();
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
      expect(screen.getByRole("button", { name: "実装" })).toBeTruthy();
      const asked = place.mock.calls.length;

      act(() => set({ machines: at(["実装する", "レビュー"], [NOW - 60_000, NOW - 120_000]) }));
      expect(screen.getByRole("button", { name: "実装する" })).toBeTruthy();
      expect(screen.queryByRole("button", { name: "実装" })).toBeNull();
      const opened = async () => {
        await userEvent.click(screen.getByRole("button", { name: "issue-1-x のメニュー" }));
        const names = screen.getAllByRole("menuitem").flatMap((e) => (e.textContent?.endsWith(" を開く") ? [e.textContent] : []));
        await userEvent.keyboard("{Escape}");
        return names;
      };
      expect(await opened()).toEqual(["実装する を開く", "レビュー を開く"]);

      act(() => set({ machines: at(["実装する", "レビュー"], [NOW - 60_000, NOW - 1_000]) }));
      expect(await opened()).toEqual(["レビュー を開く", "実装する を開く"]);
      expect(place).toHaveBeenCalledTimes(asked);
    });
  });

  describe("プラグインを作る", () => {
    const open = () => userEvent.click(screen.getByRole("button", { name: "プラグインを作る" }));
    const statusText = (text: string) => screen.queryAllByRole("status").some((e) => e.textContent === text);

    it("keeps the board plugins as they were while Claude works on them, then reads them again once, framing the cards that moved", async () => {
      STATES.set("h1", () => ({ column: "mine" }));
      let back = false;
      STATES.set("h2", () => (back ? { column: "mine" } : { column: "review", reason: "レビューする" }));
      const before = pluginSet("v1", { flow: "h1" });
      // Saved while Claude works: flow moves the card, and another plugin is half written.
      const after = pluginSet("v2", { flow: "h2" }, [{ plugin: "other", file: "other/index.ts", line: 3, error: "書きかけ" }]);
      const chat = (status: "busy" | "idle") => machine({ sessions: [session({ sessionId: "chat", cwd: "/data/plugins", status })] });
      set({ machines: [chat("busy")], events: { plugins: { version: "v1" } }, pluginState: { chatTarget: { machine: "m1", plugin: "flow" } } });
      const watched = board({ plugins: { "/work/app": "flow" }, pluginsVersion: "v1" });
      watched.repos[0]!.plugin = "flow";
      // Saved again later, with the card where it was: that reading is no work of Claude's to tell.
      const again = pluginSet("v3", { flow: "h1" });
      const answers = (data: Board) =>
        respond({ board: { data }, plugins: (p: { seen: string }) => ({ data: p.seen.includes("v3") ? again : p.seen.includes("v2") ? after : before }), chats: { data: { flow: "chat" } } });
      answers(watched);
      render(<KanbanPage params={{}} />);
      await open();
      expect(screen.getByRole("log", { name: "会話 m1/chat" })).toBeTruthy();
      expect(sdk.messageInput).toHaveBeenLastCalledWith(expect.objectContaining({ machine: "m1", sessionId: "chat" }));
      expect(screen.getByText("作業が終わったら、ボードを描き直します")).toBeTruthy();

      act(() => set({ events: { plugins: { version: "v2" } } }));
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

      act(() => set({ events: { plugins: { version: "v3" } } }));
      await waitFor(() => expect(screen.getByRole("region", { name: "自分の番：1 枚" })).toBeTruthy());
      expect(statusText("flow を読み込み直しました。1 枚のカードの列が変わりました。")).toBe(false);
      expect(screen.queryByText("自分の番から")).toBeNull();
    });

    it("makes a new board plugin: asks to trust the folder, makes it from the sample, uses it for the repositories chosen, and sends the request", async () => {
      STATES.set("h0", () => ({ column: "mine" }));
      set({ machines: [machine({ canLaunch: true })] });
      respond({ board: { data: board({ pluginsVersion: "v1" }) }, plugins: { data: pluginSet("v1", { example: "h0" }) }, chats: { data: {} } });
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

    it("opens again the conversation a plugin had, where it was, when its Claude Code ended, and starts anew on 「新しい会話」", async () => {
      set({ machines: [machine()], pluginState: { chatTarget: { machine: "m1", plugin: "flow" } } });
      respond({ board: { data: board({ pluginsVersion: "v1" }) }, plugins: { data: pluginSet("v1", { flow: "h1" }) }, chats: { data: { flow: "old" } } });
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
      respond({ board: { data: board({ pluginsVersion: "v1" }) }, plugins: { data: pluginSet("v1", { flow: "h1" }) }, chats: { data: { flow: "s9" } } });
      render(<KanbanPage params={{}} />);
      await open();
      expect(screen.getByText(/このセッションは Gasho の一覧に出ていないので、会話を出せません。/)).toBeTruthy();
      expect(sdk.resumeSession).not.toHaveBeenCalled();
    });

    it("sends what keeps a board plugin from loading, with its file and line, to its conversation on 「Claude に直してもらう」", async () => {
      set({ machines: [machine({ canLaunch: true })] });
      const broken = pluginSet("v1", {}, [{ plugin: "flow", file: "flow/index.ts", line: 12, error: "state を export していません。" }]);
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
        respond({ board: { data: board({ pluginsVersion: "v1" }) }, plugins: { data: pluginSet("v1", {}) }, chats: { data: {} } });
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
