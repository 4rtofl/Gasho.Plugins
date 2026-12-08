// Starting a chat's session: in the chat's empty folder, as a chat (profile "chat": web search and fetching only), with
// the agent, model and effort it was made with. Then its list keeps the session (attach). Opening again the conversation
// of a chat whose session Gasho lists no more (session.resume): gasho-daemon brings it back as a chat, with its limits.
import { useCall, useLaunchSession, usePluginState, useResumeSession, type CallResult } from "@gasho/plugin-sdk";
import type { ChatWithDir, CreateParams } from "../types.ts";
import type { Choice } from "./chats.ts";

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

/** Makes a chat (its folder and its line in the list) and starts its session. */
export function useStartChat(): (choice: Choice) => Promise<Started> {
  const call = useCall();
  const launchChat = useLaunchChat();
  return async (choice) => {
    const params: CreateParams = {
      agent: choice.agent,
      ...(choice.model ? { model: choice.model } : {}),
      ...(choice.effort ? { effort: choice.effort } : {}),
    };
    const made = await call<ChatWithDir>({ machine: choice.machine, method: "create", params, summary: "チャットを作る" });
    if (!made.ok) return { ok: false, error: made.error };
    return launchChat(choice.machine, made.data);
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
