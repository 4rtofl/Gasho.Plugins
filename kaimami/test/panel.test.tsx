// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { CallResult, SessionInfo } from "@gasho/plugin-sdk";
import { answerCalls, callsOf, machine, NOW, sdk, session } from "../../test/sdk.tsx";
import plugin, { shows } from "../src/web/index.tsx";
import { PeekPanel } from "../src/web/panel.tsx";
import { WAITING_MS } from "../src/web/waiting.ts";
import type { History, SavedPeek } from "../src/types.ts";

const user = userEvent.setup({ delay: null });

const draw = (s: Partial<SessionInfo> = {}) => render(<PeekPanel machine={machine()} session={session({ name: "123-markdown-perf", ...s })} params={{}} docked />);

/** The answers the daemon part kept for the session, the newest first (`history`). */
const kept = (peeks: SavedPeek[] = []): CallResult<History> => ({ ok: true, data: { peeks } });

/** A peek the test answers when it wants: `answer` resolves the latest call to peek. `history` gives `saved`. */
function held(saved: SavedPeek[] = []) {
  const waiting: ((r: CallResult<unknown>) => void)[] = [];
  answerCalls({ history: kept(saved), waiting: { ok: true, data: { waiters: [] } }, peek: () => new Promise<CallResult<unknown>>((resolve) => waiting.push(resolve)) });
  return { answer: (r: CallResult<unknown>) => act(async () => waiting.shift()?.(r)) };
}

describe("the header's item", () => {
  const ctx = (s: Partial<SessionInfo> = {}, o: { connected?: boolean; ready?: boolean; pluginApi?: string } = {}) => ({
    machine: machine({ connected: o.connected ?? true, ...(o.pluginApi ? { pluginApi: o.pluginApi } : {}) }),
    session: session(s),
    daemon: { ready: o.ready ?? true },
  });

  it("opens the panel 覗く, for Claude Code's, Codex's and Antigravity's sessions, working or not", () => {
    const [item] = plugin.sessionHeader ?? [];
    expect(item).toMatchObject({ id: "peek", label: "覗く", panel: { id: "peek" } });
    expect(plugin.sessionPanels?.peek).toBe(PeekPanel);
    expect(shows(ctx())).toBe(true);
    expect(shows(ctx({ status: "busy" }))).toBe(true);
    expect(shows(ctx({ agent: "codex" }))).toBe(true);
    expect(shows(ctx({ agent: "antigravity" }))).toBe(true);
  });

  it("does not show for an agent that cannot fork, or where the daemon part cannot be asked", () => {
    expect(shows(ctx({ agent: "qwen" as SessionInfo["agent"] }))).toBe(false);
    expect(shows(ctx({}, { connected: false }))).toBe(false);
    expect(shows(ctx({}, { ready: false }))).toBe(false);
  });

  it("shows for another account's session only where gasho-daemon runs the fork in the session's environment (plugin API 1.31)", () => {
    const other = { account: "0f8fad5b-d9cb-469f-a165-70867728950e" };
    expect(shows(ctx({ account: "home" }))).toBe(true);
    expect(shows(ctx(other, { pluginApi: "1.31" }))).toBe(true);
    expect(shows(ctx(other, { pluginApi: "1.40" }))).toBe(true);
    expect(shows(ctx(other, { pluginApi: "2.0" }))).toBe(true);
    expect(shows(ctx(other, { pluginApi: "1.30" }))).toBe(false);
    expect(shows(ctx(other))).toBe(false);
  });
});

describe("PeekPanel", () => {
  it("peeks with the built-in prompt alone when no question is written, and shows the answer with the time", async () => {
    const { answer } = held();
    draw();
    expect(screen.getByRole("heading", { name: "覗く" })).toBeTruthy();
    expect(screen.getByText("mac · 123-markdown-perf")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "覗く" }));
    expect(screen.getByText("覗いています…")).toBeTruthy();
    const [params] = callsOf("peek") as { waiter: string; question?: string; model?: string }[];
    expect(params?.question).toBeUndefined();
    expect(params?.model).toBeUndefined();
    expect(params?.waiter).toMatch(/^[0-9a-z-]+$/);
    expect(sdk.call).toHaveBeenCalledWith(expect.objectContaining({ machine: "m1", sessionId: "s1", method: "peek" }));

    await answer({ ok: true, data: { answer: "いま: render_blocks のキャッシュ化を実装中", at: NOW + 5000 } });
    expect(screen.getByText("いま: render_blocks のキャッシュ化を実装中")).toBeTruthy();
    expect(screen.getByText("いまの様子")).toBeTruthy();
    expect(screen.getByText("12:00:05 に覗いた")).toBeTruthy();
    expect(screen.queryByText("覗いています…")).toBeNull();
  });

  it("sends the session's account, which the daemon part forks with (or refuses where it cannot)", async () => {
    held();
    draw({ account: "0f8fad5b-d9cb-469f-a165-70867728950e" });
    await user.click(screen.getByRole("button", { name: "覗く" }));
    expect(callsOf("peek")[0]).toMatchObject({ account: "0f8fad5b-d9cb-469f-a165-70867728950e" });
  });

  it("sends the question, and the session's model for Codex, and lists the newest answer first", async () => {
    const { answer } = held();
    draw({ agent: "codex", model: "gpt-6.2" });
    await user.type(screen.getByRole("textbox", { name: "質問（任意）" }), "  なぜ sleep？ ");
    await user.click(screen.getByRole("button", { name: "覗く" }));
    expect(callsOf("peek")[0]).toMatchObject({ question: "なぜ sleep？", model: "gpt-6.2" });
    // The box is emptied for the next one.
    expect((screen.getByRole("textbox", { name: "質問（任意）" }) as HTMLTextAreaElement).value).toBe("");
    await answer({ ok: true, data: { answer: "一つめ", at: NOW } });
    await user.click(screen.getByRole("button", { name: "覗く" }));
    await answer({ ok: true, data: { answer: "二つめ", at: NOW + 60_000 } });
    const items = screen.getAllByRole("listitem").map((li) => li.textContent);
    expect(items[0]).toContain("二つめ");
    expect(items[1]).toContain("質問: なぜ sleep？");
    expect(items[1]).toContain("一つめ");
  });

  it("does not send Claude Code's model, which the daemon part reads from the transcript", async () => {
    held();
    draw({ model: "Opus 5.5" });
    await user.click(screen.getByRole("button", { name: "覗く" }));
    expect((callsOf("peek")[0] as { model?: string }).model).toBeUndefined();
  });

  it("cannot peek again with the same question while it is peeked, and peeks with Ctrl+Enter", async () => {
    held();
    draw();
    await user.click(screen.getByRole("button", { name: "覗く" }));
    expect((screen.getByRole("button", { name: "覗く" }) as HTMLButtonElement).disabled).toBe(true);
    await user.type(screen.getByRole("textbox", { name: "質問（任意）" }), "なぜ");
    expect((screen.getByRole("button", { name: "覗く" }) as HTMLButtonElement).disabled).toBe(false);
    await user.keyboard("{Control>}{Enter}{/Control}");
    expect(callsOf("peek")).toHaveLength(2);
  });

  describe("says when a peek waits for its turn", () => {
    afterEach(() => {
      vi.useRealTimers();
      vi.restoreAllMocks();
    });
    const waited = (n: number) => act(async () => void (await vi.advanceTimersByTimeAsync(n * WAITING_MS)));
    const press = () => act(async () => screen.getByRole("button", { name: "覗く" }).click());

    /** Peeks the test answers, with those of `queue` waiting for their turn. */
    function queued() {
      vi.useFakeTimers();
      const queue: string[] = [];
      const peeks: ((r: CallResult<unknown>) => void)[] = [];
      answerCalls({
        history: kept(),
        waiting: () => Promise.resolve({ ok: true, data: { waiters: [...queue] } }),
        peek: (params) => {
          queue.push((params as { waiter: string }).waiter);
          return new Promise<CallResult<unknown>>((resolve) => peeks.push(resolve));
        },
      });
      return { queue, answer: (r: CallResult<unknown>) => act(async () => peeks.shift()?.(r)) };
    }

    it("at once, and until its turn comes", async () => {
      const { queue } = queued();
      draw();
      await press();
      expect(sdk.call).toHaveBeenCalledWith(expect.objectContaining({ machine: "m1", sessionId: "s1", method: "waiting" }));
      expect(screen.getByText("順番を待っています…")).toBeTruthy();
      await waited(3);
      expect(screen.getByText("順番を待っています…")).toBeTruthy();
      queue.pop();
      await waited(1);
      expect(screen.getByText("覗いています…")).toBeTruthy();
    });

    it("asking only while a peek has no answer and the tab is seen", async () => {
      const { answer } = queued();
      const { unmount } = draw();
      await waited(3);
      expect(callsOf("waiting")).toHaveLength(0);
      await press();
      await waited(2);
      expect(callsOf("waiting")).toHaveLength(3);

      const seen = vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
      await waited(5);
      expect(callsOf("waiting")).toHaveLength(3);
      seen.mockReturnValue("visible");
      await waited(1);
      expect(callsOf("waiting")).toHaveLength(4);

      await answer({ ok: true, data: { answer: "済み", at: NOW } });
      await waited(5);
      expect(callsOf("waiting")).toHaveLength(4);

      await press();
      expect(callsOf("waiting")).toHaveLength(5);
      unmount();
      await waited(5);
      expect(callsOf("waiting")).toHaveLength(5);
    });

    it("and nothing of it when it cannot be asked", async () => {
      vi.useFakeTimers();
      answerCalls({ history: kept(), waiting: { ok: false, error: "x" }, peek: () => new Promise(() => {}) });
      draw();
      await press();
      await waited(2);
      expect(screen.getByText("覗いています…")).toBeTruthy();
      expect(callsOf("waiting")).toHaveLength(3);
    });
  });

  it("shows why it could not peek", async () => {
    const { answer } = held();
    draw();
    await user.click(screen.getByRole("button", { name: "覗く" }));
    await answer({ ok: false, error: "90 秒のうちに答えが返らなかったので、止めました。" });
    expect(screen.getByText("90 秒のうちに答えが返らなかったので、止めました。")).toBeTruthy();
  });

  it("stops a peek with 止める, and drops its card", async () => {
    const { answer } = held();
    draw();
    await user.click(screen.getByRole("button", { name: "覗く" }));
    const { waiter } = callsOf("peek")[0] as { waiter: string };
    await user.click(screen.getByRole("button", { name: "止める" }));
    expect(callsOf("cancel")).toEqual([{ waiter }]);
    expect(screen.queryAllByRole("listitem")).toHaveLength(0);
    // What the stopped peek answers later is not shown.
    await answer({ ok: false, error: "覗くのを止めました。" });
    expect(screen.queryByText("覗くのを止めました。")).toBeNull();
  });

  it("stops the peeks that have not answered when the panel is closed", async () => {
    const { answer } = held();
    const { unmount } = draw();
    await user.click(screen.getByRole("button", { name: "覗く" }));
    await answer({ ok: true, data: { answer: "済み", at: NOW } });
    await user.click(screen.getByRole("button", { name: "覗く" }));
    const waiters = (callsOf("peek") as { waiter: string }[]).map((p) => p.waiter);
    unmount();
    expect(callsOf("cancel")).toEqual([{ waiter: waiters[1] }]);
  });

  it("shows, when it opens, the answers the daemon part kept for the session, the newest first, with the date of those not of today", async () => {
    held([
      { question: "なぜ sleep？", answer: "今日の答え", at: NOW - 60_000 },
      { question: "", answer: "昨日の答え", at: NOW - 24 * 60 * 60_000 },
      { question: "", answer: "去年の答え", at: Date.UTC(2025, 11, 31, 23, 59, 58) },
    ]);
    draw();
    expect(await screen.findByText("今日の答え")).toBeTruthy();
    expect(sdk.call).toHaveBeenCalledWith(expect.objectContaining({ machine: "m1", sessionId: "s1", method: "history" }));
    const items = screen.getAllByRole("listitem").map((li) => li.textContent);
    expect(items).toHaveLength(3);
    expect(items[0]).toContain("質問: なぜ sleep？");
    expect(items[0]).toContain("11:59:00 に覗いた");
    expect(items[1]).toContain("昨日の答え");
    expect(items[1]).toContain("11/17 12:00:00 に覗いた");
    expect(items[2]).toContain("去年の答え");
    expect(items[2]).toContain("2025/12/31 23:59:58 に覗いた");
  });

  it("opened again, shows the answer of a peek made before, which the daemon part kept, under the new ones", async () => {
    const { answer } = held();
    const { unmount } = draw();
    await user.click(screen.getByRole("button", { name: "覗く" }));
    await answer({ ok: true, data: { answer: "前の答え", at: NOW - 5000 } });
    unmount();

    // Reloaded, or in another browser: what the daemon part kept is all there is.
    const again = held([{ question: "", answer: "前の答え", at: NOW - 5000 }]);
    draw();
    expect(await screen.findByText("前の答え")).toBeTruthy();
    await user.type(screen.getByRole("textbox", { name: "質問（任意）" }), "次は？");
    await user.click(screen.getByRole("button", { name: "覗く" }));
    await again.answer({ ok: true, data: { answer: "新しい答え", at: NOW } });
    const items = screen.getAllByRole("listitem").map((li) => li.textContent);
    expect(items[0]).toContain("新しい答え");
    expect(items[1]).toContain("前の答え");
  });

  it("reads the answers kept under the session's earlier ids too (/clear, /resume)", async () => {
    held();
    draw({ sessionId: "s3", previousSessionIds: ["s1", "s2"] });
    await act(async () => {});
    expect(sdk.call).toHaveBeenCalledWith(expect.objectContaining({ sessionId: "s3", method: "history", params: { previousSessionIds: ["s1", "s2"] } }));
  });

  it("keeps its cards when /clear gives the session a new id, and starts again for another session", async () => {
    held([{ question: "", answer: "s1 の答え", at: NOW }]);
    const props = { machine: machine(), params: {}, docked: true };
    const { rerender } = render(<PeekPanel {...props} session={session({ sessionId: "s1" })} />);
    expect(await screen.findByText("s1 の答え")).toBeTruthy();

    // /clear: the same session, under s2.
    rerender(<PeekPanel {...props} session={session({ sessionId: "s2", previousSessionIds: ["s1"] })} />);
    expect(screen.getByText("s1 の答え")).toBeTruthy();
    expect(callsOf("history")).toHaveLength(1);

    // The same panel drawn for another session: none of the cards of the one before.
    held([{ question: "", answer: "s9 の答え", at: NOW }]);
    rerender(<PeekPanel {...props} session={session({ sessionId: "s9" })} />);
    expect(await screen.findByText("s9 の答え")).toBeTruthy();
    expect(screen.queryByText("s1 の答え")).toBeNull();
  });

  it("says when the kept answers cannot be read, and peeks all the same", async () => {
    answerCalls({ history: { ok: false, error: "処理に失敗しました。" } });
    draw();
    expect(await screen.findByText("前に覗いた答えを読めませんでした（処理に失敗しました。）")).toBeTruthy();
    expect((screen.getByRole("button", { name: "覗く" }) as HTMLButtonElement).disabled).toBe(false);
  });
});
