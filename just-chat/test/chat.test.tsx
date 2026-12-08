import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import type { MachineInfo } from "@gasho/plugin-sdk";
import { answerCalls, callsOf, machine, NOW, respond, scene, sdk, session, set } from "../../test/sdk.tsx";
import { agentsOf, chatSession, chatTitle, defaultChoice, fitChoice, listChats } from "../src/web/chats.ts";
import plugin from "../src/web/index.tsx";
import { ChatPage } from "../src/web/page.tsx";
import type { ChatWithDir } from "../src/types.ts";

const ID1 = "0b8e7c1a-1111-4222-8333-944445555661";
const ID2 = "0b8e7c1a-1111-4222-8333-944445555662";

const chat = (over: Partial<ChatWithDir> = {}): ChatWithDir => ({
  id: ID1,
  agent: "claude",
  createdAt: NOW - 3_600_000,
  cwd: `/data/just-chat/chats/${over.id ?? ID1}`,
  ...over,
});

const chatMachine = (over: Partial<MachineInfo> = {}): MachineInfo =>
  machine({ profiles: ["chat"], agents: { claude: { status: "available", canLaunch: true }, codex: { status: "available", canLaunch: true } }, ...over });

describe("chats.ts", () => {
  it("offers the agents a working server can start", () => {
    expect(agentsOf(machine())).toEqual(["claude"]);
    expect(agentsOf(chatMachine())).toEqual(["claude", "codex"]);
    expect(agentsOf(chatMachine({ agents: { claude: { status: "loginRequired" }, codex: { status: "available", canLaunch: true } } }))).toEqual(["codex"]);
    expect(agentsOf(chatMachine({ agents: { codex: { status: "available", canLaunch: false } } }))).toEqual([]);
  });

  it("starts from the last choice while it fits, else from the first working server that can start a chat", () => {
    const a = chatMachine({ id: "a" });
    const b = chatMachine({ id: "b", agents: { claude: { status: "available" } } });
    expect(defaultChoice(undefined, [a, b])).toEqual({ machine: "a", agent: "claude" });
    expect(defaultChoice({ machine: "a", agent: "codex", effort: "xhigh" }, [a, b])).toEqual({ machine: "a", agent: "codex", effort: "xhigh" });
    // b runs no Codex; the machine that is gone gives way to the first.
    expect(defaultChoice({ machine: "b", agent: "codex", model: "opus" }, [a, b])).toEqual({ machine: "b", agent: "claude", model: "opus" });
    expect(defaultChoice({ machine: "gone", agent: "claude", model: "haiku" }, [b])).toEqual({ machine: "b", agent: "claude", model: "haiku" });
    expect(defaultChoice(undefined, [])).toBeUndefined();
  });

  it("leaves out what does not fit the agent: a model for Codex, and its lack of max", () => {
    expect(fitChoice({ machine: "a", agent: "codex", model: "opus", effort: "max" }, chatMachine())).toEqual({ machine: "a", agent: "codex" });
    expect(fitChoice({ machine: "a", agent: "claude", model: "opus", effort: "max" }, chatMachine())).toEqual({ machine: "a", agent: "claude", model: "opus", effort: "max" });
  });

  it("finds the session of a chat also under the id it went on with, and names the chat", () => {
    const s = session({ sessionId: "s2", previousSessionIds: ["s1"], title: "旅行の計画", name: "旅行" });
    const m = chatMachine({ sessions: [s] });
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
    const a = chatMachine({ id: "a", sessions: [session({ sessionId: "s1", lastActivityAt: NOW })] });
    const b = chatMachine({ id: "b" });
    const listed = listChats([a, b], { a: [chat({ id: ID1, sessionId: "s1" })], b: [chat({ id: ID2, createdAt: NOW - 60_000 })] });
    expect(listed.map((c) => [c.machine.id, c.chat.id])).toEqual([
      ["a", ID1],
      ["b", ID2],
    ]);
  });
});

describe("ChatPage", () => {
  it("opens the chat used last, with its conversation and a chat box", () => {
    set({ machines: [chatMachine({ sessions: [session({ sessionId: "s1", profile: "chat", managed: true, title: "旅行の計画" })] })] });
    respond({ list: { data: { chats: [chat({ id: ID2, createdAt: NOW - 7_200_000 }), chat({ sessionId: "s1" })] } } });
    render(<ChatPage params={{}} />);
    expect(screen.getByRole("heading", { name: "旅行の計画" })).toBeTruthy();
    expect(sdk.transcript).toHaveBeenLastCalledWith(expect.objectContaining({ machine: "m1", sessionId: "s1" }));
    expect(sdk.messageInput).toHaveBeenLastCalledWith(expect.objectContaining({ machine: "m1", sessionId: "s1" }));
    const nav = screen.getByRole("navigation", { name: "チャット" });
    expect(within(nav).getAllByRole("link").map((a) => a.textContent)).toEqual([expect.stringContaining("旅行の計画"), expect.stringContaining("新しいチャット")]);
  });

  it("shows the form of a new chat when there is none", () => {
    set({ machines: [chatMachine()] });
    respond({ list: { data: { chats: [] } } });
    render(<ChatPage params={{}} />);
    expect(screen.getByRole("heading", { name: "新しいチャット" })).toBeTruthy();
    expect(screen.getByText("チャットはまだありません。")).toBeTruthy();
  });

  it("makes a chat and starts its session as a chat, in its folder, with what was chosen, and keeps the choice", async () => {
    set({ machines: [chatMachine()], shared: { lastChoice: { machine: "m1", agent: "claude", model: "sonnet" } } });
    respond({ list: { data: { chats: [] } } });
    // As the daemon part makes it: with what it was asked for.
    answerCalls({ create: (p) => ({ ok: true, data: chat(p) }), attach: { ok: true, data: chat({ sessionId: "launched" }) } });
    render(<ChatPage params={{ new: "1" }} />);
    expect(screen.getByLabelText<HTMLSelectElement>("モデル").value).toBe("sonnet");
    await userEvent.selectOptions(screen.getByLabelText("effort"), "high");
    await userEvent.click(screen.getByRole("button", { name: "チャットを始める" }));
    await waitFor(() => expect(sdk.nav.openPage).toHaveBeenCalledWith("chat", { machine: "m1", chat: ID1 }));
    expect(callsOf("create")).toEqual([{ agent: "claude", model: "sonnet", effort: "high" }]);
    expect(sdk.launchSession).toHaveBeenCalledWith({
      machine: "m1",
      cwd: `/data/just-chat/chats/${ID1}`,
      agent: "claude",
      model: "sonnet",
      effort: "high",
      profile: "chat",
      trust: true,
    });
    expect(callsOf("attach")).toEqual([{ id: ID1, sessionId: "launched" }]);
    expect(scene.shared.lastChoice).toEqual({ machine: "m1", agent: "claude", model: "sonnet", effort: "high" });
  });

  it("sends no model for Codex", async () => {
    set({ machines: [chatMachine()], shared: { lastChoice: { machine: "m1", agent: "claude", model: "opus" } } });
    respond({ list: { data: { chats: [] } } });
    answerCalls({ create: { ok: true, data: chat({ agent: "codex" }) }, attach: { ok: true, data: chat({ agent: "codex", sessionId: "t1" }) } });
    render(<ChatPage params={{ new: "1" }} />);
    await userEvent.selectOptions(screen.getByLabelText("エージェント"), "codex");
    expect(screen.getByLabelText<HTMLSelectElement>("モデル").disabled).toBe(true);
    await userEvent.click(screen.getByRole("button", { name: "チャットを始める" }));
    await waitFor(() => expect(callsOf("attach")).toHaveLength(1));
    expect(callsOf("create")).toEqual([{ agent: "codex" }]);
    expect(sdk.launchSession).toHaveBeenCalledWith(expect.not.objectContaining({ model: expect.anything() }));
  });

  it("opens the chat whose session could not start, says why, and starts it again on 「起動する」", async () => {
    set({ machines: [chatMachine()] });
    respond({ list: { data: { chats: [] } } });
    answerCalls({ create: { ok: true, data: chat() } });
    sdk.launchSession.mockReturnValueOnce({ ok: false, error: "Claude Code がありません" });
    const { rerender } = render(<ChatPage params={{ new: "1" }} />);
    await userEvent.click(screen.getByRole("button", { name: "チャットを始める" }));
    await waitFor(() => expect(sdk.nav.openPage).toHaveBeenCalledWith("chat", { machine: "m1", chat: ID1 }));
    expect(callsOf("attach")).toEqual([]);

    act(() => respond({ list: { data: { chats: [chat()] } } }));
    rerender(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
    expect(screen.getByText("Claude Code がありません")).toBeTruthy();
    answerCalls({ attach: { ok: true, data: chat({ sessionId: "launched" }) } });
    await userEvent.click(screen.getByRole("button", { name: "起動する" }));
    await waitFor(() => expect(callsOf("attach")).toEqual([{ id: ID1, sessionId: "launched" }]));
  });

  it("says a chat whose session Gasho no longer lists cannot go on, and offers a new one", async () => {
    set({ machines: [chatMachine()] });
    respond({ list: { data: { chats: [chat({ sessionId: "gone" })] } } });
    render(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
    expect(screen.getByText(/続きから会話することはできません/)).toBeTruthy();
    expect(sdk.transcript).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "新しいチャットを始める" }));
    expect(sdk.nav.openPage).toHaveBeenCalledWith("chat", { new: "1" });
  });

  it("keeps the id a chat's session went on with", async () => {
    set({ machines: [chatMachine({ sessions: [session({ sessionId: "s2", previousSessionIds: ["s1"], managed: true })] })] });
    respond({ list: { data: { chats: [chat({ sessionId: "s1" })] } } });
    render(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
    await waitFor(() => expect(callsOf("attach")).toEqual([{ id: ID1, sessionId: "s2" }]));
    expect(sdk.transcript).toHaveBeenLastCalledWith(expect.objectContaining({ sessionId: "s2" }));
  });

  it("renames a chat", async () => {
    set({ machines: [chatMachine()] });
    respond({ list: { data: { chats: [chat({ sessionId: "gone" })] } } });
    render(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
    await userEvent.click(screen.getByRole("button", { name: "名前を変える" }));
    await userEvent.type(screen.getByLabelText("チャットの名前"), "旅行{Enter}");
    await waitFor(() => expect(callsOf("rename")).toEqual([{ id: ID1, title: "旅行" }]));
    expect(sdk.reload).toHaveBeenCalledWith("list");
  });

  it("removes a chat with its session, after asking", async () => {
    set({ machines: [chatMachine({ sessions: [session({ sessionId: "s1", managed: true })] })] });
    respond({ list: { data: { chats: [chat({ sessionId: "s1" })] } } });
    render(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
    await userEvent.click(screen.getByRole("button", { name: "削除" }));
    expect(callsOf("remove")).toEqual([]);
    await userEvent.click(screen.getByRole("button", { name: "削除する" }));
    await waitFor(() => expect(callsOf("remove")).toEqual([{ id: ID1 }]));
    expect(sdk.removeSession).toHaveBeenCalledWith({ machine: "m1", sessionId: "s1" });
    expect(sdk.nav.openPage).toHaveBeenCalledWith("chat", undefined);
  });

  it("keeps the chat when its session could not be ended", async () => {
    set({ machines: [chatMachine({ sessions: [session({ sessionId: "s1", managed: true })] })] });
    respond({ list: { data: { chats: [chat({ sessionId: "s1" })] } } });
    sdk.removeSession.mockReturnValueOnce({ ok: false, error: "オフライン" });
    render(<ChatPage params={{ machine: "m1", chat: ID1 }} />);
    await userEvent.click(screen.getByRole("button", { name: "削除" }));
    await userEvent.click(screen.getByRole("button", { name: "削除する" }));
    expect(await screen.findByRole("alert")).toHaveProperty("textContent", "セッションを終了できませんでした：オフライン");
    expect(callsOf("remove")).toEqual([]);
  });

  it("says a chat asked for is not there when its working server is offline, rather than waiting for it", () => {
    set({ machines: [chatMachine({ connected: false })] });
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
