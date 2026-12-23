// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { MachineInfo } from "@gasho/plugin-sdk";
import { answerCalls, callsOf, machine, NOW, respond, scene, sdk, session, set } from "../../test/sdk.tsx";
import { agentProblem, agentsOf, byDay, chatMachine, chatSession, chatTitle, dayOf, listChats } from "../src/web/chats.ts";
import plugin from "../src/web/index.tsx";
import { NewChat } from "../src/web/new-chat.tsx";
import { ChatPage } from "../src/web/page.tsx";
import { Settings } from "../src/web/settings.tsx";
import { FRESH_MS, freshFor } from "../src/web/start.ts";
import type { ChatList, ChatWithDir } from "../src/types.ts";

const ID1 = "0b8e7c1a-1111-4222-8333-944445555661";
const ID2 = "0b8e7c1a-1111-4222-8333-944445555662";

const chat = (over: Partial<ChatWithDir> = {}): ChatWithDir => ({
  id: ID1,
  agent: "claude",
  createdAt: NOW - 3_600_000,
  cwd: `/data/just-chat/chats/${over.id ?? ID1}`,
  ...over,
});

// "chat" is among Antigravity's operations on a gasho-daemon that starts it as a chat (4rtofl/Gasho.Epic#649).
const AG_CHAT = { status: "available", canLaunch: true, operations: ["chat"] } as unknown as NonNullable<MachineInfo["agents"]>["antigravity"];

const chatServer = (over: Partial<MachineInfo> = {}): MachineInfo =>
  machine({
    profiles: ["chat"],
    agents: { claude: { status: "available", canLaunch: true }, codex: { status: "available", canLaunch: true }, antigravity: AG_CHAT },
    ...over,
  });

/** What the daemon part's `list` gives when it is called, rather than drawn (useRequest): the chats as they are now. */
const listNow = (...chats: ChatWithDir[]) => ({ ok: true as const, data: { chats } });

const startButton = (name: "Claude" | "GPT" | "Gemini") => screen.getByRole<HTMLButtonElement>("button", { name: `${name} でチャットを始める` });

describe("chats.ts", () => {
  it("offers the agents a working server can start, and says why not the others", () => {
    expect(agentsOf(machine())).toEqual(["claude"]);
    expect(agentsOf(chatServer())).toEqual(["claude", "codex", "antigravity"]);
    const m = chatServer({
      agents: { claude: { status: "loginRequired" }, codex: { status: "available", canLaunch: false }, antigravity: { status: "available", canLaunch: true } },
    });
    expect(agentsOf(m)).toEqual([]);
    expect(agentProblem(m, "claude")).toBe("ログインが要ります。");
    expect(agentProblem(m, "codex")).toBe("この working server では起動できません。");
    // A gasho-daemon that does not start Antigravity as a chat (or with just-chat-pickers Off).
    expect(agentProblem(m, "antigravity")).toBe("この working server の gasho-daemon は、このエージェントのチャットに対応していません。");
    expect(agentProblem(chatServer({ agents: { claude: { status: "available" } } }), "codex")).toBe("この working server に入っていません。");
    expect(agentProblem(machine(), "codex")).toBe("この working server の gasho-daemon は、このエージェントを起動できません。");
    // The screen puts the button's name before them: they name no agent again.
    for (const a of ["claude", "codex", "antigravity"] as const)
      for (const x of [m, machine(), chatServer({ agents: {} })]) expect(agentProblem(x, a) ?? "").not.toMatch(/Claude|Codex|Antigravity|GPT|Gemini/);
  });

  it("starts new chats on the working server of the settings, else on the first that starts chats, a connected one first", () => {
    const a = chatServer({ id: "a", connected: false });
    const b = chatServer({ id: "b" });
    const old = machine({ id: "old" });
    expect(chatMachine([old, a, b], "a")?.id).toBe("a");
    expect(chatMachine([old, a, b], undefined)?.id).toBe("b");
    expect(chatMachine([old, a, b], "old")?.id).toBe("b");
    expect(chatMachine([a], "gone")?.id).toBe("a");
    expect(chatMachine([old], undefined)).toBeUndefined();
  });

  it("puts the chats by the day they were last used: today, yesterday, earlier", () => {
    const today = Date.UTC(2026, 10, 18);
    expect(dayOf(NOW, NOW)).toBe("today");
    expect(dayOf(today, NOW)).toBe("today");
    expect(dayOf(today - 1, NOW)).toBe("yesterday");
    expect(dayOf(today - 86_400_000, NOW)).toBe("yesterday");
    expect(dayOf(today - 86_400_001, NOW)).toBe("earlier");
    const m = chatServer();
    const listed = listChats([m], { m1: [chat({ id: ID1, createdAt: NOW - 1000 }), chat({ id: ID2, createdAt: NOW - 3 * 86_400_000 })] });
    expect(byDay(listed, NOW).map((g) => [g.day, g.chats.map((c) => c.chat.id)])).toEqual([
      ["today", [ID1]],
      ["earlier", [ID2]],
    ]);
  });

  it("finds the session of a chat also under the id it went on with, and names the chat", () => {
    const s = session({ sessionId: "s2", previousSessionIds: ["s1"], title: "旅行の計画", name: "旅行" });
    const m = chatServer({ sessions: [s] });
    expect(chatSession(m, { sessionId: "s1" })).toBe(s);
    expect(chatSession(m, { sessionId: "s9" })).toBeUndefined();
    expect(chatSession(m, {})).toBeUndefined();
    expect(chatTitle({ title: "名前" }, s)).toBe("名前");
    expect(chatTitle({}, s)).toBe("旅行の計画");
    expect(chatTitle({}, session({ name: "旅行" }))).toBe("旅行");
    expect(chatTitle({}, session({ name: `${ID1}-gasho` }))).toBe("新しいチャット");
    expect(chatTitle({}, undefined)).toBe("新しいチャット");
  });

  it("lists the chats of every working server, the one used last first", () => {
    const a = chatServer({ id: "a", sessions: [session({ sessionId: "s1", lastActivityAt: NOW })] });
    const b = chatServer({ id: "b" });
    const listed = listChats([a, b], { a: [chat({ id: ID1, sessionId: "s1" })], b: [chat({ id: ID2, createdAt: NOW - 60_000 })] });
    expect(listed.map((c) => [c.machine.id, c.chat.id])).toEqual([
      ["a", ID1],
      ["b", ID2],
    ]);
  });
});

describe("ChatPage", () => {
  it("opens the chat used last, with its conversation, a chat box with the pickers, and its working server and agent", () => {
    set({ machines: [chatServer({ sessions: [session({ sessionId: "s1", profile: "chat", managed: true, title: "旅行の計画" })] })] });
    respond({ list: { data: { chats: [chat({ id: ID2, createdAt: NOW - 7_200_000 }), chat({ sessionId: "s1" })] } } });
    render(<ChatPage params={{}} />);
    expect(screen.getByRole("heading", { name: "旅行の計画" })).toBeTruthy();
    expect(screen.getByText("mac · Claude Code")).toBeTruthy();
    expect(screen.getByRole("button", { name: "名前を変える" }).textContent).toBe("");
    expect(screen.getByRole("button", { name: "削除" }).textContent).toBe("");
    expect(sdk.transcript).toHaveBeenLastCalledWith(expect.objectContaining({ machine: "m1", sessionId: "s1" }));
    expect(sdk.messageInput).toHaveBeenLastCalledWith(expect.objectContaining({ machine: "m1", sessionId: "s1", pickers: true }));
    // Neither model nor effort: the chat box starts from what the session uses (a Gasho without pickers switches nothing).
    expect(sdk.messageInput).toHaveBeenLastCalledWith(expect.not.objectContaining({ model: expect.anything() }));
    expect(sdk.messageInput).toHaveBeenLastCalledWith(expect.not.objectContaining({ effort: expect.anything() }));
  });

  it("keeps the chat it opened by itself, and the name being typed, when another chat is used later", async () => {
    const s1 = session({ sessionId: "s1", title: "旅行の計画", lastActivityAt: NOW - 60_000 });
    const s2 = session({ sessionId: "s2", title: "献立", lastActivityAt: NOW - 120_000 });
    set({ machines: [chatServer({ sessions: [s1, s2] })] });
    respond({ list: { data: { chats: [chat({ sessionId: "s1" }), chat({ id: ID2, sessionId: "s2" })] } } });
    const { rerender } = render(<ChatPage params={{}} />);
    await userEvent.click(screen.getByRole("button", { name: "名前を変える" }));
    const name = screen.getByLabelText<HTMLInputElement>("チャットの名前");
    await userEvent.type(name, "夏の旅行");

    act(() => set({ machines: [chatServer({ sessions: [s1, { ...s2, lastActivityAt: NOW }] })] }));
    expect(screen.getByLabelText("チャットの名前")).toBe(name);
    expect(name.value).toBe("夏の旅行");
    expect(document.activeElement).toBe(name);
    expect(sdk.transcript).toHaveBeenLastCalledWith(expect.objectContaining({ sessionId: "s1" }));

    // Until the person opens another one: 「Chat」 in the sidebar then opens the chat used last again.
    rerender(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
    rerender(<ChatPage params={{}} />);
    expect(screen.getByRole("heading", { name: "献立" })).toBeTruthy();
  });

  it("opens no other chat by itself while the working server of the one it opened is offline", () => {
    const a = chatServer({ id: "a", name: "linux", sessions: [session({ sessionId: "s1", title: "旅行の計画", lastActivityAt: NOW })] });
    const b = chatServer({ id: "b" });
    set({ machines: [a, b] });
    const lists: Record<string, { data: ChatList }> = { a: { data: { chats: [chat({ sessionId: "s1" })] } }, b: { data: { chats: [chat({ id: ID2, title: "献立" })] } } };
    sdk.request.mockImplementation((t) => lists[t.machine]);
    render(<ChatPage params={{}} />);
    expect(screen.getByRole("heading", { name: "旅行の計画" })).toBeTruthy();
    act(() => set({ machines: [{ ...a, connected: false }, b] }));
    expect(screen.queryByRole("heading", { name: "献立" })).toBeNull();
    expect(screen.getByText(/その working server がオフラインです/)).toBeTruthy();
    act(() => set({ machines: [a, b] }));
    expect(screen.getByRole("heading", { name: "旅行の計画" })).toBeTruthy();
  });

  it("says the chat it opened by itself is gone when another screen removed it, rather than opening another", () => {
    set({ machines: [chatServer({ sessions: [session({ sessionId: "s1", title: "旅行の計画", lastActivityAt: NOW })] })] });
    respond({ list: { data: { chats: [chat({ sessionId: "s1" }), chat({ id: ID2, title: "献立" })] } } });
    render(<ChatPage params={{}} />);
    expect(screen.getByRole("heading", { name: "旅行の計画" })).toBeTruthy();
    act(() => respond({ list: { data: { chats: [chat({ id: ID2, title: "献立" })] } } }));
    expect(screen.getByText(/このチャットは見つかりません/)).toBeTruthy();
    expect(screen.queryByRole("heading", { name: "献立" })).toBeNull();
  });

  it("lists the chats by day, each with its agent's icon, the open one marked", () => {
    set({ machines: [chatServer({ sessions: [session({ sessionId: "s1", title: "旅行の計画", lastActivityAt: NOW - 60_000 })] })] });
    respond({ list: { data: { chats: [chat({ sessionId: "s1" }), chat({ id: ID2, agent: "antigravity", title: "古い話", createdAt: NOW - 5 * 86_400_000 })] } } });
    render(<ChatPage params={{}} />);
    const nav = screen.getByRole("navigation", { name: "チャット" });
    const today = within(nav).getByRole("region", { name: "今日" });
    const earlier = within(nav).getByRole("region", { name: "それより前" });
    expect(within(nav).queryByRole("region", { name: "昨日" })).toBeNull();
    const first = within(today).getByRole("link");
    expect(first.textContent).toContain("旅行の計画");
    expect(first.getAttribute("aria-current")).toBe("page");
    expect(within(first).getByRole("img", { name: "Claude Code" })).toBeTruthy();
    const second = within(earlier).getByRole("link");
    expect(second.getAttribute("aria-current")).toBeNull();
    expect(within(second).getByRole("img", { name: "Antigravity" })).toBeTruthy();
  });

  it("shows the first screen when there is no chat: the icon, 「Just Chat」 and a button for each agent", () => {
    set({ machines: [chatServer()] });
    respond({ list: { data: { chats: [] } } });
    render(<ChatPage params={{}} />);
    expect(screen.getByRole("heading", { name: "Just Chat" })).toBeTruthy();
    expect(screen.getByText("チャットはまだありません。")).toBeTruthy();
    for (const name of ["Claude", "GPT", "Gemini"] as const) expect(startButton(name).disabled).toBe(false);
    expect(screen.getByText(/mac で動きます/)).toBeTruthy();
    expect(screen.getByRole("link", { name: "設定で変える" }).getAttribute("href")).toBe("#/settings/p/just-chat");
    expect(screen.queryByRole("combobox")).toBeNull();
  });

  it("starts a chat of Claude Code at once with Opus and Gasho's default effort, on the working server of the settings", async () => {
    set({ machines: [chatServer({ id: "a", name: "linux" }), chatServer({ id: "b", name: "mac" })], shared: { workingServer: "b" } });
    respond({ list: { data: { chats: [] } } });
    // As the daemon part makes it: with what it was asked for.
    answerCalls({ create: (p) => ({ ok: true, data: chat(p) }), attach: { ok: true, data: chat({ sessionId: "launched" }) } });
    render(<ChatPage params={{ new: "1" }} />);
    expect(screen.getByText(/mac で動きます/)).toBeTruthy();
    await userEvent.click(startButton("Claude"));
    await waitFor(() => expect(sdk.nav.openPage).toHaveBeenCalledWith("chat", { machine: "b", chat: ID1 }));
    expect(sdk.call).toHaveBeenCalledWith(expect.objectContaining({ machine: "b", method: "create", params: { agent: "claude", model: "opus" } }));
    expect(sdk.launchSession).toHaveBeenCalledWith({
      machine: "b",
      cwd: `/data/just-chat/chats/${ID1}`,
      agent: "claude",
      model: "opus",
      profile: "chat",
      trust: true,
    });
    expect(callsOf("attach")).toEqual([{ id: ID1, sessionId: "launched" }]);
  });

  it.each([
    ["GPT", "codex"],
    ["Gemini", "antigravity"],
  ] as const)("starts a chat of %s with Gasho's defaults for it: no model, no effort", async (name, agent) => {
    set({ machines: [chatServer()] });
    respond({ list: { data: { chats: [] } } });
    answerCalls({ create: (p) => ({ ok: true, data: chat(p) }), attach: { ok: true, data: chat({ agent, sessionId: "t1" }) } });
    render(<ChatPage params={{ new: "1" }} />);
    await userEvent.click(startButton(name));
    await waitFor(() => expect(callsOf("attach")).toHaveLength(1));
    expect(callsOf("create")).toEqual([{ agent }]);
    expect(sdk.launchSession).toHaveBeenCalledWith({ machine: "m1", cwd: `/data/just-chat/chats/${ID1}`, agent, profile: "chat", trust: true });
  });

  it("does not let an agent the working server cannot start a chat with be pressed, and says why", async () => {
    // A gasho-daemon that does not start Antigravity as a chat, as one with just-chat-pickers Off.
    set({ machines: [chatServer({ agents: { claude: { status: "available" }, codex: { status: "loginRequired" }, antigravity: { status: "available", canLaunch: true } } })] });
    respond({ list: { data: { chats: [] } } });
    render(<ChatPage params={{ new: "1" }} />);
    expect(startButton("Claude").disabled).toBe(false);
    expect(startButton("GPT").disabled).toBe(true);
    expect(startButton("Gemini").disabled).toBe(true);
    expect(screen.getByText("GPT：ログインが要ります。")).toBeTruthy();
    expect(screen.getByText("Gemini：この working server の gasho-daemon は、このエージェントのチャットに対応していません。")).toBeTruthy();
    await userEvent.click(startButton("Gemini"));
    expect(sdk.call).not.toHaveBeenCalled();
  });

  it("waits, without a reason, until the page knows whether Just Chat's daemon part runs on the working server", () => {
    set({ machines: [chatServer()] });
    render(<NewChat sources={{}} reload={() => {}} />);
    for (const name of ["Claude", "GPT", "Gemini"] as const) expect(startButton(name).disabled).toBe(true);
    expect(screen.getByRole("status").textContent).toBe("読み込み中…");
    expect(screen.queryByText(/動いていません/)).toBeNull();
    expect(screen.queryByRole("list")).toBeNull();
  });

  it("presses no button while the working server of the settings is offline", () => {
    set({ machines: [chatServer({ connected: false })], shared: { workingServer: "m1" } });
    render(<ChatPage params={{ new: "1" }} />);
    for (const name of ["Claude", "GPT", "Gemini"] as const) expect(startButton(name).disabled).toBe(true);
    expect(screen.getByText("mac はオフラインです。")).toBeTruthy();
  });

  it("opens the chat whose session could not start, says why, and starts it again on 「起動する」", async () => {
    set({ machines: [chatServer()] });
    respond({ list: { data: { chats: [] } } });
    answerCalls({ create: { ok: true, data: chat() } });
    sdk.launchSession.mockReturnValueOnce({ ok: false, error: "Claude Code がありません" });
    const { rerender } = render(<ChatPage params={{ new: "1" }} />);
    await userEvent.click(startButton("Claude"));
    await waitFor(() => expect(sdk.nav.openPage).toHaveBeenCalledWith("chat", { machine: "m1", chat: ID1 }));
    expect(callsOf("attach")).toEqual([]);

    act(() => respond({ list: { data: { chats: [chat()] } } }));
    rerender(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
    expect(screen.getByText("Claude Code がありません")).toBeTruthy();
    answerCalls({ attach: { ok: true, data: chat({ sessionId: "launched" }) } });
    await userEvent.click(screen.getByRole("button", { name: "起動する" }));
    await waitFor(() => expect(callsOf("attach")).toEqual([{ id: ID1, sessionId: "launched" }]));
  });

  it("ends the session it started when the chat was removed meanwhile, and says so", async () => {
    set({ machines: [chatServer()] });
    respond({ list: { data: { chats: [] } } });
    answerCalls({ create: { ok: true, data: chat() }, attach: { ok: false, error: "このチャットは見つかりません。" }, list: listNow() });
    render(<ChatPage params={{ new: "1" }} />);
    await userEvent.click(startButton("Claude"));
    expect((await screen.findByRole("alert")).textContent).toContain("チャットが削除されたので");
    expect(sdk.removeSession).toHaveBeenCalledWith({ machine: "m1", sessionId: "launched" });
    expect(sdk.nav.openPage).not.toHaveBeenCalled();
  });

  it("keeps the session it started when only the list could not keep it: the chat is still there", async () => {
    set({ machines: [chatServer()] });
    respond({ list: { data: { chats: [chat()] } } });
    answerCalls({ attach: { ok: false, error: "書けません" }, list: listNow(chat()) });
    render(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
    await userEvent.click(screen.getByRole("button", { name: "起動する" }));
    expect((await screen.findByRole("alert")).textContent).toContain("書けません");
    expect(sdk.removeSession).not.toHaveBeenCalled();
  });

  it("opens again, as a chat, the conversation of a chat whose session Gasho no longer lists, and keeps the new session", async () => {
    set({ machines: [chatServer()] });
    respond({ list: { data: { chats: [chat({ sessionId: "gone" })] } } });
    answerCalls({ list: listNow(chat({ sessionId: "gone" })), attach: { ok: true, data: chat({ sessionId: "resumed" }) } });
    const { rerender } = render(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
    expect(screen.getByText("会話を続きから開いています…")).toBeTruthy();
    await waitFor(() => expect(callsOf("attach")).toEqual([{ id: ID1, sessionId: "resumed" }]));
    expect(sdk.resumeSession).toHaveBeenCalledWith({ machine: "m1", sessionId: "gone" });
    expect(sdk.reload).toHaveBeenCalledWith("list");

    // The list keeps the new session before Gasho lists it: it is waited for, not opened again.
    act(() => respond({ list: { data: { chats: [chat({ sessionId: "resumed" })] } } }));
    rerender(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
    expect(screen.getByText("セッションを待っています…")).toBeTruthy();
    act(() => set({ machines: [chatServer({ sessions: [session({ sessionId: "resumed", profile: "chat", managed: true })] })] }));
    rerender(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
    expect(sdk.transcript).toHaveBeenLastCalledWith(expect.objectContaining({ machine: "m1", sessionId: "resumed" }));
    expect(sdk.messageInput).toHaveBeenLastCalledWith(expect.objectContaining({ machine: "m1", sessionId: "resumed" }));
    expect(sdk.resumeSession).toHaveBeenCalledTimes(1);
  });

  it("shows what did not happen as asked when the conversation was opened again", async () => {
    set({ machines: [chatServer()] });
    respond({ list: { data: { chats: [chat({ sessionId: "gone" })] } } });
    answerCalls({ list: listNow(chat({ sessionId: "gone" })) });
    sdk.resumeSession.mockReturnValueOnce({ ok: true, sessionId: "resumed", warning: "モデルを切り替えられませんでした" });
    render(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
    expect(await screen.findByText("モデルを切り替えられませんでした")).toBeTruthy();
  });

  it("says why the conversation could not be opened again, and tries again on 「もう一度開く」 or offers a new chat", async () => {
    set({ machines: [chatServer()] });
    respond({ list: { data: { chats: [chat({ sessionId: "gone" })] } } });
    answerCalls({ list: listNow(chat({ sessionId: "gone" })) });
    sdk.resumeSession.mockReturnValueOnce({ ok: false, error: "会話の記録がありません" });
    render(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
    expect(await screen.findByText("会話の記録がありません")).toBeTruthy();
    expect(screen.getByText("このチャットの会話を、続きから開けませんでした。")).toBeTruthy();
    expect(callsOf("attach")).toEqual([]);
    expect(sdk.resumeSession).toHaveBeenCalledTimes(1);

    await userEvent.click(screen.getByRole("button", { name: "新しいチャットを始める" }));
    expect(sdk.nav.openPage).toHaveBeenCalledWith("chat", { new: "1" });
    await userEvent.click(screen.getByRole("button", { name: "もう一度開く" }));
    await waitFor(() => expect(callsOf("attach")).toEqual([{ id: ID1, sessionId: "resumed" }]));
    expect(sdk.resumeSession).toHaveBeenCalledTimes(2);
  });

  it("does not open again the conversation of a chat another screen is removing: says so until it is gone", async () => {
    vi.useFakeTimers();
    try {
      const s1 = session({ sessionId: "s1", managed: true, title: "旅行の計画" });
      set({ machines: [chatServer({ sessions: [s1] })] });
      respond({ list: { data: { chats: [chat({ sessionId: "s1" })] } } });
      answerCalls({ list: listNow(chat({ sessionId: "s1", removing: true })) });
      render(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
      // The other screen ended the session, and has not taken the chat off the list yet.
      await act(async () => set({ machines: [chatServer()] }));
      expect(screen.getByText("このチャットは、削除の途中です。")).toBeTruthy();
      expect(sdk.reload).not.toHaveBeenCalled();

      answerCalls({ list: listNow() });
      await act(async () => vi.advanceTimersByTimeAsync(2_000));
      expect(sdk.reload).toHaveBeenCalledWith("list");
      act(() => respond({ list: { data: { chats: [] } } }));
      expect(screen.getByText(/このチャットは見つかりません/)).toBeTruthy();
      expect(sdk.resumeSession).not.toHaveBeenCalled();
    } finally {
      vi.useRealTimers();
    }
  });

  // gasho-daemon opens a conversation of Claude Code again under the id it had; this page waits for such a session (FRESH_MS).
  it.each([1_000, FRESH_MS + 1_000])("says so also of a chat whose conversation it opened again %i ms before, under the same id", async (after) => {
    vi.useFakeTimers();
    try {
      set({ machines: [chatServer()] });
      respond({ list: { data: { chats: [chat({ sessionId: "s1" })] } } });
      answerCalls({ list: listNow(chat({ sessionId: "s1" })), attach: { ok: true, data: chat({ sessionId: "s1" }) } });
      sdk.resumeSession.mockReturnValue({ ok: true, sessionId: "s1" });
      render(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
      await act(async () => vi.advanceTimersByTimeAsync(0));
      expect(sdk.resumeSession).toHaveBeenCalledTimes(1);
      await act(async () => set({ machines: [chatServer({ sessions: [session({ sessionId: "s1", managed: true })] })] }));
      await act(async () => vi.advanceTimersByTimeAsync(after));

      answerCalls({ list: listNow(chat({ sessionId: "s1", removing: true })) });
      await act(async () => set({ machines: [chatServer()] }));
      expect(screen.getByText("このチャットは、削除の途中です。")).toBeTruthy();
      expect(sdk.resumeSession).toHaveBeenCalledTimes(1);
    } finally {
      vi.useRealTimers();
    }
  });

  it("opens the conversation again once the removal another screen began is given up", async () => {
    vi.useFakeTimers();
    try {
      set({ machines: [chatServer()] });
      respond({ list: { data: { chats: [chat({ sessionId: "gone" })] } } });
      answerCalls({ list: listNow(chat({ sessionId: "gone", removing: true })) });
      render(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
      await act(async () => vi.advanceTimersByTimeAsync(4_000));
      expect(screen.getByText("このチャットは、削除の途中です。")).toBeTruthy();
      expect(sdk.resumeSession).not.toHaveBeenCalled();

      answerCalls({ list: listNow(chat({ sessionId: "gone" })), attach: { ok: true, data: chat({ sessionId: "resumed" }) } });
      await act(async () => vi.advanceTimersByTimeAsync(2_000));
      expect(callsOf("attach")).toEqual([{ id: ID1, sessionId: "resumed" }]);
      expect(screen.queryByText("このチャットは、削除の途中です。")).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it("ends the session it opened again when the chat was removed meanwhile", async () => {
    set({ machines: [chatServer()] });
    respond({ list: { data: { chats: [chat({ sessionId: "gone" })] } } });
    let removed = false;
    answerCalls({
      list: () => listNow(...(removed ? [] : [chat({ sessionId: "gone" })])),
      attach: () => ({ ok: false, error: "このチャットは見つかりません。" }),
    });
    sdk.resumeSession.mockImplementationOnce(() => {
      removed = true;
      return { ok: true, sessionId: "resumed" };
    });
    render(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
    await waitFor(() => expect(sdk.removeSession).toHaveBeenCalledWith({ machine: "m1", sessionId: "resumed" }));
    await waitFor(() => expect(sdk.reload).toHaveBeenCalledWith("list"));
    expect(screen.queryByText(/覚えられませんでした/)).toBeNull();
  });

  it("waits for the session of a chat just started rather than opening its conversation again", async () => {
    set({ machines: [chatServer()] });
    respond({ list: { data: { chats: [] } } });
    answerCalls({ create: { ok: true, data: chat() }, attach: { ok: true, data: chat({ sessionId: "launched" }) }, list: listNow(chat({ sessionId: "launched" })) });
    const { rerender } = render(<ChatPage params={{ new: "1" }} />);
    await userEvent.click(startButton("Claude"));
    await waitFor(() => expect(sdk.nav.openPage).toHaveBeenCalledWith("chat", { machine: "m1", chat: ID1 }));

    act(() => respond({ list: { data: { chats: [chat({ sessionId: "launched" })] } } }));
    rerender(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
    expect(screen.getByText("セッションを待っています…")).toBeTruthy();
    expect(sdk.resumeSession).not.toHaveBeenCalled();
  });

  it("waits for a session started or opened again for a while only", () => {
    expect(freshFor(undefined, NOW)).toBe(0);
    expect(freshFor(NOW - 1_000, NOW)).toBe(FRESH_MS - 1_000);
    expect(freshFor(NOW - FRESH_MS - 1, NOW)).toBe(0);
  });

  it("does not open again the conversation of a chat whose working server is offline", () => {
    set({ machines: [chatServer({ connected: false })] });
    respond({ list: { data: { chats: [chat({ sessionId: "gone" })] } } });
    render(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
    expect(sdk.resumeSession).not.toHaveBeenCalled();
  });

  it("says why a hibernated chat could not be brought back, and asks again on 「もう一度再開」", async () => {
    const s = session({ sessionId: "s1", profile: "chat", managed: true, hibernation: "hibernated", resumeError: "claude が見つかりません" });
    set({ machines: [chatServer({ sessions: [s] })] });
    respond({ list: { data: { chats: [chat({ sessionId: "s1" })] } } });
    sdk.wakeSession.mockReturnValueOnce({ ok: false, error: "オフライン" });
    render(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
    const bar = screen.getByRole("group", { name: "セッションの再開" });
    expect(bar.textContent).toContain("claude が見つかりません");
    await userEvent.click(within(bar).getByRole("button", { name: "もう一度再開" }));
    expect(await within(bar).findByText(/もう一度再開できませんでした：オフライン/)).toBeTruthy();
    await userEvent.click(within(bar).getByRole("button", { name: "もう一度再開" }));
    expect(sdk.wakeSession).toHaveBeenCalledTimes(2);
    expect(sdk.wakeSession).toHaveBeenLastCalledWith({ machine: "m1", sessionId: "s1" });
    expect(sdk.transcript).toHaveBeenLastCalledWith(expect.objectContaining({ sessionId: "s1" }));
  });

  it("shows no 「もう一度再開」 while a hibernated chat is only asleep", () => {
    set({ machines: [chatServer({ sessions: [session({ sessionId: "s1", hibernation: "hibernated" })] })] });
    respond({ list: { data: { chats: [chat({ sessionId: "s1" })] } } });
    render(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
    expect(screen.queryByRole("button", { name: "もう一度再開" })).toBeNull();
  });

  it("keeps the id a chat's session went on with", async () => {
    set({ machines: [chatServer({ sessions: [session({ sessionId: "s2", previousSessionIds: ["s1"], managed: true })] })] });
    respond({ list: { data: { chats: [chat({ sessionId: "s1" })] } } });
    render(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
    await waitFor(() => expect(callsOf("attach")).toEqual([{ id: ID1, sessionId: "s2" }]));
    expect(sdk.transcript).toHaveBeenLastCalledWith(expect.objectContaining({ sessionId: "s2" }));
  });

  it("renames a chat", async () => {
    set({ machines: [chatServer()] });
    respond({ list: { data: { chats: [chat({ sessionId: "gone" })] } } });
    answerCalls({ list: listNow(chat({ sessionId: "gone" })) });
    render(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
    await userEvent.click(await screen.findByRole("button", { name: "名前を変える" }));
    await userEvent.type(screen.getByLabelText("チャットの名前"), "旅行{Enter}");
    await waitFor(() => expect(callsOf("rename")).toEqual([{ id: ID1, title: "旅行" }]));
    expect(sdk.reload).toHaveBeenCalledWith("list");
  });

  it("removes a chat with its session, after asking", async () => {
    set({ machines: [chatServer({ sessions: [session({ sessionId: "s1", managed: true })] })] });
    respond({ list: { data: { chats: [chat({ sessionId: "s1" })] } } });
    render(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
    await userEvent.click(screen.getByRole("button", { name: "削除" }));
    expect(callsOf("remove")).toEqual([]);
    await userEvent.click(screen.getByRole("button", { name: "削除する" }));
    await waitFor(() => expect(callsOf("remove")).toEqual([{ id: ID1 }]));
    expect(sdk.removeSession).toHaveBeenCalledWith({ machine: "m1", sessionId: "s1" });
    expect(sdk.nav.openPage).toHaveBeenCalledWith("chat", undefined);
    expect(screen.queryByText(/見つかりません/)).toBeNull();
    // The daemon part is told before the session ends: the other screens then do not open the conversation again.
    const order = (method: string) => sdk.call.mock.invocationCallOrder[sdk.call.mock.calls.findIndex(([t]) => t.method === method)]!;
    expect(order("startRemove")).toBeLessThan(sdk.removeSession.mock.invocationCallOrder[0]!);
    expect(sdk.removeSession.mock.invocationCallOrder[0]).toBeLessThan(order("remove"));
  });

  it("opens the chat used last after the one it opened by itself was removed here, before the list is read again", async () => {
    set({ machines: [chatServer({ sessions: [session({ sessionId: "s1", managed: true, title: "旅行の計画", lastActivityAt: NOW })] })] });
    respond({ list: { data: { chats: [chat({ sessionId: "s1" }), chat({ id: ID2, title: "献立" })] } } });
    sdk.removeSession.mockImplementation(() => (set({ machines: [chatServer()] }), { ok: true }));
    render(<ChatPage params={{}} />);
    await userEvent.click(screen.getByRole("button", { name: "削除" }));
    await userEvent.click(screen.getByRole("button", { name: "削除する" }));
    expect(await screen.findByRole("heading", { name: "献立" })).toBeTruthy();
    expect(within(screen.getByRole("navigation", { name: "チャット" })).getAllByRole("link")).toHaveLength(1);
    expect(sdk.resumeSession).not.toHaveBeenCalled();
  });

  it("ends the session of a chat just started, which Gasho does not list yet, when the chat is removed", async () => {
    set({ machines: [chatServer()], pluginState: { freshSessions: { launched: Date.now() } } });
    respond({ list: { data: { chats: [chat({ sessionId: "launched" })] } } });
    answerCalls({ list: listNow(chat({ sessionId: "launched" })) });
    render(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
    expect(screen.getByText("セッションを待っています…")).toBeTruthy();
    await userEvent.click(screen.getByRole("button", { name: "削除" }));
    await userEvent.click(screen.getByRole("button", { name: "削除する" }));
    await waitFor(() => expect(callsOf("remove")).toEqual([{ id: ID1 }]));
    expect(sdk.removeSession).toHaveBeenCalledWith({ machine: "m1", sessionId: "launched" });
  });

  it("keeps the chat when its session could not be ended, and removes it when asked again", async () => {
    set({ machines: [chatServer({ sessions: [session({ sessionId: "s1", managed: true })] })] });
    respond({ list: { data: { chats: [chat({ sessionId: "s1" })] } } });
    sdk.removeSession.mockReturnValueOnce({ ok: false, error: "オフライン" });
    render(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
    await userEvent.click(screen.getByRole("button", { name: "削除" }));
    await userEvent.click(screen.getByRole("button", { name: "削除する" }));
    expect(await screen.findByRole("alert")).toHaveProperty("textContent", "セッションを終了できませんでした：オフライン");
    expect(callsOf("remove")).toEqual([]);
    expect(callsOf("cancelRemove")).toEqual([{ id: ID1 }]);
    expect(within(screen.getByRole("navigation", { name: "チャット" })).getAllByRole("link")).toHaveLength(1);

    await userEvent.click(screen.getByRole("button", { name: "削除" }));
    await userEvent.click(screen.getByRole("button", { name: "削除する" }));
    await waitFor(() => expect(callsOf("remove")).toEqual([{ id: ID1 }]));
    expect(callsOf("startRemove")).toHaveLength(2);
  });

  it("says a chat asked for is not there when its working server is offline, rather than waiting for it", () => {
    set({ machines: [chatServer({ connected: false })] });
    render(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
    expect(screen.getByText(/このチャットは見つかりません/)).toBeTruthy();
    expect(sdk.request).not.toHaveBeenCalled();
  });

  it("is opened from 「Chat」 in the sidebar", () => {
    expect(plugin.sidebar).toEqual([expect.objectContaining({ id: "chat", label: "Chat", page: { id: "chat" } })]);
    expect(plugin.pages?.chat).toBe(ChatPage);
  });

  it("says when no working server can start a chat", () => {
    set({ machines: [machine()] });
    render(<ChatPage params={{ new: "1" }} />);
    expect(screen.getByText(/チャットを起動できる working server がありません/)).toBeTruthy();
  });
});

describe("Settings", () => {
  it("is Just Chat's section of Gasho's settings", () => {
    expect(plugin.settings).toBe(Settings);
  });

  it("chooses the working server new chats start on, kept on the Gasho server; an offline one cannot be chosen", async () => {
    set({ machines: [chatServer({ id: "a", name: "linux" }), chatServer({ id: "b", name: "mac" }), chatServer({ id: "c", name: "pi", connected: false }), machine({ id: "old", name: "old" })] });
    render(<Settings />);
    const select = screen.getByRole<HTMLSelectElement>("combobox", { name: "working server" });
    expect(screen.getByText("新しいチャットを、この working server で起動する。今あるチャットは、作った working server で動き続ける。")).toBeTruthy();
    expect(select.value).toBe("a");
    expect([...select.options].map((o) => [o.textContent, o.disabled])).toEqual([
      ["linux", false],
      ["mac", false],
      ["pi（オフライン）", true],
    ]);
    await userEvent.selectOptions(select, "b");
    expect(sdk.setShared).toHaveBeenCalledWith("workingServer", "b");
    expect(select.value).toBe("b");
  });
});
