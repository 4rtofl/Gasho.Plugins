// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import { act, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ConversationEndItem, SessionContext } from "@gasho/plugin-sdk";
import { answerCalls, callsOf, lastRequest, machine, respond, sdk, session, set } from "../../test/sdk.tsx";
import { HOLD_MS, holdMsOf } from "../src/web/hold.ts";
import plugin, { hasReplyCardEnd, shows } from "../src/web/index.tsx";
import { Settings } from "../src/web/settings.tsx";
import { Suggestions } from "../src/web/suggestions.tsx";

const idle = (over = {}) => session({ status: "idle", managed: true, lastActivityAt: 1000, ...over });

describe("Suggestions", () => {
  it("shows only for an idle Claude Code session that Gasho can type into", () => {
    const ctx = (over = {}, daemon = true) => ({ machine: machine(), session: idle(over), daemon: { ready: daemon } });
    expect(shows(ctx())).toBe(true);
    expect(shows(ctx({ status: "busy" }))).toBe(false);
    expect(shows(ctx({ status: "waiting" }))).toBe(false);
    expect(shows(ctx({ managed: false }))).toBe(false);
    expect(shows(ctx({ agent: "codex" }))).toBe(false);
    expect(shows(ctx({}, false))).toBe(false);
  });

  it("asks for the prediction of the last reply, and says it is predicting meanwhile", () => {
    render(<Suggestions machine={machine()} session={idle()} />);
    expect(lastRequest("predict")).toMatchObject({ machine: "m1", sessionId: "s1", params: { at: 1000 } });
    expect(screen.getByRole("status").textContent).toContain("予測しています");
  });

  it("sends the prompt pressed, then hides until the next reply", async () => {
    const data = { prompts: ["はい、進めて", "テストも足して"] };
    respond({ predict: { data, loading: false } });
    const { rerender } = render(<Suggestions machine={machine()} session={idle()} />);
    await userEvent.click(screen.getByRole("button", { name: "テストも足して" }));
    expect(sdk.sendInput).toHaveBeenCalledWith({ machine: "m1", sessionId: "s1", text: "テストも足して" });
    expect(screen.queryByRole("button", { name: "はい、進めて" })).toBeNull();
    rerender(<Suggestions machine={machine()} session={idle({ lastActivityAt: 2000 })} />);
    expect(screen.getByRole("button", { name: "はい、進めて" })).toBeTruthy();
  });

  it("puts the prompts away with ×, and keeps them when sending fails", async () => {
    respond({ predict: { data: { prompts: ["OK"] }, loading: false } });
    sdk.sendInput.mockReturnValueOnce({ ok: false, error: "送れませんでした。" });
    render(<Suggestions machine={machine()} session={idle()} />);
    await userEvent.click(screen.getByRole("button", { name: "OK" }));
    expect(screen.getByRole("alert").textContent).toBe("送れませんでした。");
    await userEvent.click(screen.getByRole("button", { name: "候補を閉じる" }));
    expect(screen.queryByRole("button", { name: "OK" })).toBeNull();
  });

  it("shows why it could not predict, with a retry, and nothing when there is nothing to suggest", async () => {
    respond({ predict: { error: "次の指示を予測できませんでした。", loading: false } });
    const { unmount } = render(<Suggestions machine={machine()} session={idle()} />);
    expect(screen.getByRole("alert").textContent).toContain("予測できませんでした");
    await userEvent.click(screen.getByRole("button", { name: "もう一度" }));
    expect(sdk.reload).toHaveBeenCalledWith("predict");
    unmount();
    respond({ predict: { data: { prompts: [] }, loading: false } });
    const { container } = render(<Suggestions machine={machine()} session={idle()} />);
    expect(container.textContent).toBe("");
  });
});

describe("while only the time of the session's last activity goes on", () => {
  const prompts = ["はい、進めて", "テストも足して"];
  const of = (reply: string, p = prompts) => respond({ predict: { data: { prompts: p, reply }, loading: false } });
  const reading = () => respond({});
  const at = (lastActivityAt: number, over = {}) => <Suggestions machine={machine()} session={idle({ lastActivityAt, ...over })} />;
  const chip = (name: string) => screen.queryByRole<HTMLButtonElement>("button", { name });

  it("keeps the suggestions put away with × or sent out of sight, until the next reply", async () => {
    for (const press of ["候補を閉じる", "はい、進めて"]) {
      set({ pluginState: {} });
      of("r1");
      const { container, rerender, unmount } = render(at(1000));
      await userEvent.click(screen.getByRole("button", { name: press }));
      // Nothing while it is read again for the new time, nor with the answer: the same reply.
      act(reading);
      rerender(at(2000));
      expect(container.textContent).toBe("");
      act(() => of("r1"));
      expect(container.textContent).toBe("");
      act(() => of("r2"));
      expect(chip("はい、進めて")?.disabled).toBe(false);
      unmount();
    }
  });

  it("says nothing for a moment when it is drawn anew after ×, as a command such as /context has it", async () => {
    of("r1");
    const first = render(at(1000));
    await userEvent.click(screen.getByRole("button", { name: "候補を閉じる" }));
    first.unmount();
    vi.useFakeTimers();
    try {
      reading();
      const { container } = render(at(2000));
      act(() => vi.advanceTimersByTime(499));
      expect(container.textContent).toBe("");
      act(() => of("r1"));
      act(() => vi.advanceTimersByTime(5000));
      expect(container.textContent).toBe("");
    } finally {
      vi.useRealTimers();
    }
  });

  it("says it is predicting for the reply after the one put away, once that takes longer than a moment", async () => {
    of("r1");
    const first = render(at(1000));
    await userEvent.click(screen.getByRole("button", { name: "候補を閉じる" }));
    first.unmount();
    vi.useFakeTimers();
    try {
      reading();
      render(at(2000));
      act(() => vi.advanceTimersByTime(500));
      expect(screen.getByRole("status").textContent).toContain("予測しています");
      act(() => of("r2"));
      expect(screen.queryByRole("status")).toBeNull();
      expect(chip("はい、進めて")).toBeTruthy();
    } finally {
      vi.useRealTimers();
    }
  });

  it("leaves the suggestions in place while it is read again, and sends none of them until the answer", () => {
    vi.useFakeTimers();
    try {
      of("r1");
      const { rerender } = render(at(1000));
      act(reading);
      rerender(at(2000));
      expect(screen.queryByRole("status")).toBeNull();
      expect(chip("はい、進めて")?.disabled).toBe(true);
      fireEvent.click(chip("はい、進めて")!);
      fireEvent.keyDown(document.body, { key: "1" });
      act(() => vi.advanceTimersByTime(HOLD_MS));
      fireEvent.keyUp(document.body, { key: "1" });
      expect(sdk.sendInput).not.toHaveBeenCalled();
      // They were of the reply before: the answer has those of the next one.
      act(() => of("r2", ["push して"]));
      expect(chip("はい、進めて")).toBeNull();
      expect(chip("push して")?.disabled).toBe(false);
    } finally {
      vi.useRealTimers();
    }
  });

  it("leaves none of another session's suggestions in place, nor any from before a failure", () => {
    of("r1");
    const { rerender } = render(at(1000));
    act(reading);
    rerender(at(1000, { sessionId: "s2" }));
    expect(chip("はい、進めて")).toBeNull();
    expect(screen.getByRole("status")).toBeTruthy();
    act(() => of("r1"));
    act(() => respond({ predict: { error: "次の指示を予測できませんでした。", loading: false } }));
    expect(screen.getByRole("alert")).toBeTruthy();
    // "もう一度" was pressed.
    act(reading);
    expect(chip("はい、進めて")).toBeNull();
    expect(screen.getByRole("status").textContent).toContain("予測しています");
  });
});

describe("holding a digit key", () => {
  const three = { prompts: ["はい", "テストも足して", "差分を見せて"] };
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());
  const ring = (n: number) => screen.getByRole("button", { name: three.prompts[n - 1] }).querySelector("[data-holding]");

  it("numbers the suggestions from the left, and sends one after its key is held for 2.5 s", () => {
    respond({ predict: { data: three, loading: false } });
    render(<Suggestions machine={machine()} session={idle()} />);
    expect(screen.getByRole("button", { name: "テストも足して" }).getAttribute("aria-keyshortcuts")).toBe("2");
    fireEvent.keyDown(document.body, { key: "2" });
    expect(ring(2)).toBeTruthy();
    expect(ring(1)).toBeNull();
    // Repeats while it is held do not start again.
    act(() => vi.advanceTimersByTime(HOLD_MS - 100));
    fireEvent.keyDown(document.body, { key: "2", repeat: true });
    expect(sdk.sendInput).not.toHaveBeenCalled();
    act(() => vi.advanceTimersByTime(100));
    expect(sdk.sendInput).toHaveBeenCalledWith({ machine: "m1", sessionId: "s1", text: "テストも足して" });
  });

  it("sends nothing when the key is let go early, or has no suggestion, or comes with a modifier", () => {
    respond({ predict: { data: three, loading: false } });
    render(<Suggestions machine={machine()} session={idle()} />);
    fireEvent.keyDown(document.body, { key: "1" });
    act(() => vi.advanceTimersByTime(HOLD_MS - 1));
    fireEvent.keyUp(document.body, { key: "1" });
    expect(ring(1)).toBeNull();
    fireEvent.keyDown(document.body, { key: "4" });
    fireEvent.keyDown(document.body, { key: "1", metaKey: true });
    act(() => vi.advanceTimersByTime(HOLD_MS * 2));
    expect(sdk.sendInput).not.toHaveBeenCalled();
  });

  it("reads the digit keys up to the number of suggestions, which the setting count can make 9", () => {
    respond({ predict: { data: { prompts: Array.from({ length: 9 }, (_, i) => `候補${i + 1}`) }, loading: false } });
    render(<Suggestions machine={machine()} session={idle()} />);
    expect(screen.getByRole("button", { name: "候補9" }).getAttribute("aria-keyshortcuts")).toBe("9");
    fireEvent.keyDown(document.body, { key: "9" });
    act(() => vi.advanceTimersByTime(HOLD_MS));
    expect(sdk.sendInput).toHaveBeenCalledWith({ machine: "m1", sessionId: "s1", text: "候補9" });
  });

  it("leaves the digit keys to the chat box while it has the focus, empty or not", () => {
    respond({ predict: { data: three, loading: false } });
    render(
      <>
        <textarea aria-label="入力" />
        <Suggestions machine={machine()} session={idle()} />
      </>,
    );
    const box = screen.getByRole<HTMLTextAreaElement>("textbox", { name: "入力" });
    box.focus();
    expect(fireEvent.keyDown(box, { key: "1" })).toBe(true);
    expect(ring(1)).toBeNull();
    act(() => vi.advanceTimersByTime(HOLD_MS * 2));
    fireEvent.keyUp(box, { key: "1" });
    expect(sdk.sendInput).not.toHaveBeenCalled();
  });

  it("ends the hold when the focus goes to the chat box", () => {
    respond({ predict: { data: three, loading: false } });
    render(
      <>
        <textarea aria-label="入力" />
        <Suggestions machine={machine()} session={idle()} />
      </>,
    );
    fireEvent.keyDown(document.body, { key: "2" });
    expect(ring(2)).toBeTruthy();
    act(() => screen.getByRole("textbox", { name: "入力" }).focus());
    expect(ring(2)).toBeNull();
    act(() => vi.advanceTimersByTime(HOLD_MS * 2));
    expect(sdk.sendInput).not.toHaveBeenCalled();
  });

  it("waits for the seconds of the setting holdSeconds", () => {
    set({ settings: { holdSeconds: 1 } });
    respond({ predict: { data: three, loading: false } });
    render(<Suggestions machine={machine()} session={idle()} />);
    expect(screen.getByRole("button", { name: "はい" }).getAttribute("title")).toContain("1 秒押し続けても送る");
    fireEvent.keyDown(document.body, { key: "1" });
    act(() => vi.advanceTimersByTime(999));
    expect(sdk.sendInput).not.toHaveBeenCalled();
    act(() => vi.advanceTimersByTime(1));
    expect(sdk.sendInput).toHaveBeenCalledWith({ machine: "m1", sessionId: "s1", text: "はい" });
  });
});

describe("where the suggestions go", () => {
  const three = { prompts: ["はい", "テストも足して", "差分を見せて"] };
  const ctx = (replyCardEnd?: boolean): SessionContext =>
    ({ machine: machine(), session: idle(), daemon: { ready: true }, ...(replyCardEnd === undefined ? {} : { replyCardEnd }) }) as SessionContext;
  const replyCardEnd = (plugin as { replyCardEnd?: ConversationEndItem[] }).replyCardEnd ?? [];
  const conversationEnd = plugin.conversationEnd ?? [];

  /**
   * A session's screen as Gasho draws it: the parts of replyCardEnd at the bottom of the latest reply's card when the
   * screen has that place (ctx.replyCardEnd true), and the parts of conversationEnd at the end of the conversation. A
   * screen older than plugin API 1.29 (ctx.replyCardEnd undefined) reads no replyCardEnd.
   */
  function SessionScreen({ c }: { c: SessionContext }) {
    const parts = (items: ConversationEndItem[]) =>
      items.filter((i) => !i.when || i.when(c)).map((i) => <i.component key={i.id} machine={c.machine} session={c.session} />);
    return (
      <>
        <section aria-label="カードの下端">{hasReplyCardEnd(c) && parts(replyCardEnd)}</section>
        <section aria-label="会話の末尾">{parts(conversationEnd)}</section>
      </>
    );
  }
  const place = (name: string) => screen.getByRole("region", { name });

  beforeEach(() => respond({ predict: { data: three, loading: false } }));

  it("puts the same part in both places, for the same sessions", () => {
    expect(replyCardEnd.map((i) => [i.id, i.order, i.component])).toEqual(conversationEnd.map((i) => [i.id, i.order, i.component]));
    for (const c of [ctx(true), ctx(false), ctx()]) expect(replyCardEnd[0]?.when?.(c)).toBe(true);
    const busy = { ...ctx(true), session: idle({ status: "busy" }) };
    expect(replyCardEnd[0]?.when?.(busy)).toBe(false);
  });

  it("shows at the bottom of the latest reply's card, and only there, on a screen that has it", async () => {
    render(<SessionScreen c={ctx(true)} />);
    expect(place("カードの下端").querySelectorAll("button[aria-keyshortcuts]")).toHaveLength(3);
    expect(place("会話の末尾").textContent).toBe("");
    await userEvent.click(screen.getByRole("button", { name: "差分を見せて" }));
    expect(sdk.sendInput).toHaveBeenCalledWith({ machine: "m1", sessionId: "s1", text: "差分を見せて" });
  });

  it("shows at the end of the conversation, as before, on a screen without it or older", () => {
    for (const c of [ctx(false), ctx()]) {
      const { unmount } = render(<SessionScreen c={c} />);
      expect(place("カードの下端").textContent).toBe("");
      expect(place("会話の末尾").querySelectorAll("button[aria-keyshortcuts]")).toHaveLength(3);
      unmount();
    }
  });

  it("sends once with a held digit key in either place", () => {
    vi.useFakeTimers();
    try {
      for (const c of [ctx(true), ctx()]) {
        sdk.sendInput.mockClear();
        const { unmount } = render(<SessionScreen c={c} />);
        fireEvent.keyDown(document.body, { key: "2" });
        act(() => vi.advanceTimersByTime(HOLD_MS));
        expect(sdk.sendInput).toHaveBeenCalledTimes(1);
        expect(sdk.sendInput).toHaveBeenCalledWith({ machine: "m1", sessionId: "s1", text: "テストも足して" });
        fireEvent.keyUp(document.body, { key: "2" });
        unmount();
        // The next reply, so that the buttons show again.
        set({ pluginState: {} });
      }
    } finally {
      vi.useRealTimers();
    }
  });

  it("goes away from either place with ×, until the next reply", async () => {
    for (const [c, name] of [[ctx(true), "カードの下端"], [ctx(false), "会話の末尾"]] as const) {
      set({ pluginState: {} });
      const { unmount } = render(<SessionScreen c={c} />);
      await userEvent.click(screen.getByRole("button", { name: "候補を閉じる" }));
      expect(place(name).textContent).toBe("");
      unmount();
    }
  });
});

describe("holdMsOf", () => {
  it("is 2.5 s without a number, and keeps to the range of the setting", () => {
    expect(holdMsOf(undefined)).toBe(HOLD_MS);
    expect(holdMsOf("3")).toBe(HOLD_MS);
    expect(holdMsOf(Number.NaN)).toBe(HOLD_MS);
    expect(holdMsOf(1.5)).toBe(1500);
    expect(holdMsOf(0)).toBe(500);
    expect(holdMsOf(60)).toBe(10_000);
  });
});

describe("Settings", () => {
  it("counts the history of each connected working server, and removes it once asked again", async () => {
    set({ machines: [machine(), machine({ id: "m2", name: "linux", connected: false })] });
    respond({ history: { data: { count: 42, max: 1000 }, loading: false } });
    const { container } = render(<Settings />);
    expect(plugin.settings).toBe(Settings);
    expect(lastRequest("history")).toMatchObject({ machine: "m1" });
    expect(container.textContent).toContain("mac：42 件（1,000 件まで）");
    expect(container.textContent).not.toContain("linux");
    await userEvent.click(screen.getByRole("button", { name: "記録を消す" }));
    expect(container.textContent).toContain("42 件の記録を消します。");
    await userEvent.click(screen.getByRole("button", { name: "やめる" }));
    expect(callsOf("clearHistory")).toEqual([]);
    await userEvent.click(screen.getByRole("button", { name: "記録を消す" }));
    await userEvent.click(screen.getByRole("button", { name: "消す" }));
    expect(sdk.call).toHaveBeenCalledWith(expect.objectContaining({ machine: "m1", method: "clearHistory" }));
    expect(sdk.reload).toHaveBeenCalledWith("history");
    expect(screen.getByRole("button", { name: "記録を消す" })).toBeTruthy();
  });

  it("cannot remove an empty history, and says why removing failed", async () => {
    set({ machines: [machine()] });
    respond({ history: { data: { count: 0, max: 1000 }, loading: false } });
    const { container, unmount } = render(<Settings />);
    expect(container.textContent).toContain("記録はありません");
    expect((screen.getByRole("button", { name: "記録を消す" }) as HTMLButtonElement).disabled).toBe(true);
    unmount();
    respond({ history: { data: { count: 3, max: 1000 }, loading: false } });
    answerCalls({ clearHistory: { ok: false, error: "消せませんでした。" } });
    render(<Settings />);
    await userEvent.click(screen.getByRole("button", { name: "記録を消す" }));
    await userEvent.click(screen.getByRole("button", { name: "消す" }));
    expect(screen.getByRole("alert").textContent).toBe("消せませんでした。");
  });

  it("says when no working server is connected", () => {
    render(<Settings />);
    expect(screen.getByText("つながっている working server がありません。")).toBeTruthy();
  });
});
