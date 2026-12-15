// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Starting a chat's session: in the chat's empty folder, as a chat (profile "chat": web search and fetching only), with
// the agent it was made with (Claude Code: Opus, with Gasho's default effort; Codex and Antigravity: Gasho's defaults
// for them). Then its list keeps the session (attach). Opening again the conversation
// of a chat whose session Gasho lists no more (session.resume): gasho-daemon brings it back as a chat, with its limits.
import { useCall, useLaunchSession, usePluginState, useResumeSession, type CallResult } from "@gasho/plugin-sdk";
import type { ChatAgent, ChatWithDir, CreateParams } from "../types.ts";

/** Why the session of a chat could not be started, by the chat's id: shown by the chat, kept while the page is open. */
export const START_ERRORS = "startErrors";

export type Started = { ok: true; chat: ChatWithDir } | { ok: false; error: string; chat?: ChatWithDir };

/**
 * The sessions this page started or opened again, by id, with when (ms; kept while the page is open). Gasho may list
 * such a session a little after its id came: until then (FRESH_MS), the chat waits for it rather than taking it for one
 * that ended and opening its conversation again.
 */
export const FRESH = "freshSessions";
export const FRESH_MS = 30_000;

export function useFreshSessions(): [Record<string, number>, (sessionId: string) => void] {
  const [fresh, setFresh] = usePluginState<Record<string, number>>(FRESH, {});
  return [fresh, (id) => setFresh((cur) => ({ ...cur, [id]: Date.now() }))];
}

/** How long (ms) from `now` a session started or opened again at `at` is still waited for; 0 when it is not. */
export const freshFor = (at: number | undefined, now: number): number => (at === undefined ? 0 : Math.max(0, at + FRESH_MS - now));

/** Starts the session of a chat that has none (or none any more: its folder is the same, the conversation a new one). */
export function useLaunchChat(): (machine: string, chat: ChatWithDir) => Promise<Started> {
  const call = useCall();
  const launch = useLaunchSession();
  const [, markFresh] = useFreshSessions();
  return async (machine, chat) => {
    const r = await launch({
      machine,
      cwd: chat.cwd,
      agent: chat.agent,
      ...(chat.model ? { model: chat.model } : {}),
      ...(chat.effort ? { effort: chat.effort } : {}),
      profile: "chat",
      // The folder is the plugin's own, made empty for it.
      trust: true,
    });
    if (!r.ok) return { ok: false, error: r.error, chat };
    markFresh(r.sessionId);
    const kept: CallResult<ChatWithDir> = await call<ChatWithDir>({
      machine,
      method: "attach",
      params: { id: chat.id, sessionId: r.sessionId },
      summary: "チャットのセッションを覚える",
    });
    if (!kept.ok) return { ok: false, error: `セッションは起動しましたが、チャットの一覧に覚えられませんでした：${kept.error}`, chat };
    return { ok: true, chat: kept.data };
  };
}

/**
 * What a new chat starts with: Claude Code with Opus and Gasho's default effort; Codex and Antigravity with Gasho's
 * defaults for them (AgentDefault), so no model. The chat box changes them later (MessageInput's pickers).
 */
export const newChatParams = (agent: ChatAgent): CreateParams => (agent === "claude" ? { agent, model: "opus" } : { agent });

/** Makes a chat of the agent on the working server (its folder and its line in the list) and starts its session. */
export function useStartChat(): (machine: string, agent: ChatAgent) => Promise<Started> {
  const call = useCall();
  const launchChat = useLaunchChat();
  return async (machine, agent) => {
    const made = await call<ChatWithDir>({ machine, method: "create", params: newChatParams(agent), summary: "チャットを作る" });
    if (!made.ok) return { ok: false, error: made.error };
    return launchChat(machine, made.data);
  };
}

export type Resumed = { ok: true; chat: ChatWithDir; warning?: string } | { ok: false; error: string };

/**
 * Opens again the conversation of a chat whose session Gasho lists no more (useResumeSession), as a new session, and
 * keeps that session in the list (attach).
 */
export function useResumeChat(): (machine: string, chat: ChatWithDir & { sessionId: string }) => Promise<Resumed> {
  const call = useCall();
  const resume = useResumeSession();
  const [, markFresh] = useFreshSessions();
  return async (machine, chat) => {
    const r = await resume({ machine, sessionId: chat.sessionId });
    if (!r.ok) return { ok: false, error: r.error };
    markFresh(r.sessionId);
    const kept = await call<ChatWithDir>({
      machine,
      method: "attach",
      params: { id: chat.id, sessionId: r.sessionId },
      summary: "再開したチャットのセッションを覚える",
    });
    if (!kept.ok) return { ok: false, error: `会話は再開しましたが、チャットの一覧に覚えられませんでした：${kept.error}` };
    return { ok: true, chat: kept.data, ...(r.warning ? { warning: r.warning } : {}) };
  };
}
