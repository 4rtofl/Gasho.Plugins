// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import type { CallResult, SessionInfo } from "@gasho/plugin-sdk";
import { answerCalls, callsOf, machine, NOW, sdk, session, set } from "../../test/sdk.tsx";
import plugin, { shows, showsWith } from "../src/web/index.tsx";
import { PeekPanel } from "../src/web/panel.tsx";

const user = userEvent.setup({ delay: null });

const draw = (s: Partial<SessionInfo> = {}) => render(<PeekPanel machine={machine()} session={session({ name: "123-markdown-perf", ...s })} params={{}} docked />);

/** A peek the test answers when it wants: `answer` resolves the latest call to peek. */
function held() {
  const waiting: ((r: CallResult<unknown>) => void)[] = [];
  answerCalls({ peek: () => new Promise<CallResult<unknown>>((resolve) => waiting.push(resolve)) });
  return { answer: (r: CallResult<unknown>) => act(async () => waiting.shift()?.(r)) };
}

describe("the header's item", () => {
  const ctx = (s: Partial<SessionInfo> & { account?: string } = {}, o: { connected?: boolean; ready?: boolean; pluginApi?: string } = {}) => ({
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

  it("does not show for an agent that cannot fork, another account, or where the daemon part cannot be asked", () => {
    expect(shows(ctx({ agent: "qwen" as SessionInfo["agent"] }))).toBe(false);
    expect(shows(ctx({ account: "home" }))).toBe(true);
    expect(shows(ctx({ account: "work" }))).toBe(false);
    expect(shows(ctx({}, { connected: false }))).toBe(false);
    expect(shows(ctx({}, { ready: false }))).toBe(false);
  });

  it("shows for another account's session only where gasho-daemon and the SDK it is built with run the fork in the session's environment (plugin API 1.31)", () => {
    const other = { account: "0f8fad5b-d9cb-469f-a165-70867728950e" };
    // The SDK this repository builds with is older: as before, home's only.
    expect(shows(ctx(other, { pluginApi: "1.31" }))).toBe(false);
    expect(showsWith("1.31")(ctx(other, { pluginApi: "1.31" }))).toBe(true);
    expect(showsWith("1.32")(ctx(other, { pluginApi: "1.40" }))).toBe(true);
    expect(showsWith("1.31")(ctx(other, { pluginApi: "1.30" }))).toBe(false);
    expect(showsWith("1.31")(ctx(other))).toBe(false);
    expect(showsWith("1.30")(ctx(other, { pluginApi: "1.31" }))).toBe(false);
    expect(showsWith("1.30")(ctx({ account: "home" }))).toBe(true);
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
    draw({ account: "0f8fad5b-d9cb-469f-a165-70867728950e" } as Partial<SessionInfo>);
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

  it("says when a peek waits for its turn", async () => {
    held();
    draw();
    await user.click(screen.getByRole("button", { name: "覗く" }));
    const { waiter } = callsOf("peek")[0] as { waiter: string };
    act(() => set({ events: { waiting: { waiters: [waiter] } } }));
    expect(screen.getByText("順番を待っています…")).toBeTruthy();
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

  it("stops the peeks that have not answered when the panel is closed, and keeps no answer", async () => {
    const { answer } = held();
    const { unmount } = draw();
    await user.click(screen.getByRole("button", { name: "覗く" }));
    await answer({ ok: true, data: { answer: "済み", at: NOW } });
    await user.click(screen.getByRole("button", { name: "覗く" }));
    const waiters = (callsOf("peek") as { waiter: string }[]).map((p) => p.waiter);
    unmount();
    expect(callsOf("cancel")).toEqual([{ waiter: waiters[1] }]);
    draw();
    expect(screen.queryByText("済み")).toBeNull();
  });
});
