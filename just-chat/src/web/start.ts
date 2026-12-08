// Starting a chat's session: in the chat's empty folder, as a chat (profile "chat": web search and fetching only), with
// the agent, model and effort it was made with. Then its list keeps the session (attach).
import { useCall, useLaunchSession, type CallResult } from "@gasho/plugin-sdk";
import type { ChatWithDir, CreateParams } from "../types.ts";
import type { Choice } from "./chats.ts";

export type Started = { ok: true; chat: ChatWithDir } | { ok: false; error: string; chat?: ChatWithDir };

/** Starts the session of a chat that has none (or none any more: its folder is the same, the conversation a new one). */
export function useLaunchChat(): (machine: string, chat: ChatWithDir) => Promise<Started> {
  const call = useCall();
  const launch = useLaunchSession();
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
