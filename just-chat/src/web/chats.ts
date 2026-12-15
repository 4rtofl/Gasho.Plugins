// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the Chat page decides, apart from drawing it: which working server starts a new chat, which agents it can start
// one with, how a chat is named, which session runs it now, and on which day it was last used.
import type { MachineInfo, SessionInfo } from "@gasho/plugin-sdk";
import { CHAT_AGENTS, type Chat, type ChatAgent, type ChatWithDir } from "../types.ts";

/** The key of the working server new chats start on (useSharedState: the same for every browser): its machine id. */
export const WORKING_SERVER = "workingServer";

/** Whether the working server's gasho-daemon starts chats (session.launch's profile "chat"). */
export const startsChats = (m: MachineInfo): boolean => m.profiles?.includes("chat") === true;

/**
 * The working server new chats start on: the one of the settings while Gasho lists it and it starts chats; else (none
 * chosen, or that one is gone) the first that starts chats, a connected one first.
 */
export function chatMachine(machines: MachineInfo[], chosen: string | undefined): MachineInfo | undefined {
  const candidates = machines.filter(startsChats);
  return candidates.find((m) => m.id === chosen) ?? candidates.find((m) => m.connected) ?? candidates[0];
}

/** Why a new chat cannot be started on the working server at all, for people; undefined when it can. */
export function machineProblem(m: MachineInfo, daemonReady: boolean): string | undefined {
  if (!m.connected) return `${m.name} はオフラインです。`;
  if (!startsChats(m)) return `${m.name} の gasho-daemon はチャットを起動できません。gasho-daemon を更新してください。`;
  if (!daemonReady) return `${m.name} で Just Chat の daemon の部分が動いていません。`;
  return undefined;
}

/**
 * Why the working server cannot start a chat of the agent, for people; undefined when it can. The screen puts the
 * button's name (Claude, GPT, Gemini) before it, so it does not name the agent again. One that does not tell its agents
 * runs only Claude Code. Antigravity needs a gasho-daemon that starts it as a chat (`chat` among its
 * operations; not while the Beta feature just-chat-pickers is Off).
 */
export function agentProblem(m: MachineInfo, agent: ChatAgent): string | undefined {
  if (!m.agents) return agent === "claude" ? undefined : "この working server の gasho-daemon は、このエージェントを起動できません。";
  const info = m.agents[agent];
  if (!info) return "この working server に入っていません。";
  if (info.status === "loginRequired") return "ログインが要ります。";
  if (info.canLaunch === false) return "この working server では起動できません。";
  // "chat" is not an AgentOperation of the SDK yet: a gasho-daemon of 4rtofl/Gasho.Epic#649 adds it.
  if (agent === "antigravity" && !(info.operations as readonly string[] | undefined)?.includes("chat"))
    return "この working server の gasho-daemon は、このエージェントのチャットに対応していません。";
  return undefined;
}

/** The agents the working server can start a chat with. */
export const agentsOf = (m: MachineInfo): ChatAgent[] => CHAT_AGENTS.filter((a) => agentProblem(m, a) === undefined);

/**
 * The session that runs a chat now: the one it was started with, or the one that went on from it under another id
 * (/clear and the like keep the earlier ids in previousSessionIds). Undefined when Gasho no longer lists it.
 */
export function chatSession(machine: MachineInfo | undefined, chat: Pick<Chat, "sessionId">): SessionInfo | undefined {
  const id = chat.sessionId;
  if (!machine || !id) return undefined;
  return machine.sessions.find((s) => s.sessionId === id) ?? machine.sessions.find((s) => s.previousSessionIds?.includes(id));
}

export const UNTITLED = "新しいチャット";

/** A chat's name: the one given, else the title its agent gave the conversation, else "新しいチャット". */
export function chatTitle(chat: Pick<Chat, "title">, session: SessionInfo | undefined): string {
  if (chat.title) return chat.title;
  const t = session?.title?.trim();
  if (t) return t;
  // gasho-daemon names a session after its first message ("<folder>-gasho" until then: the chat's id).
  const n = session?.name?.trim();
  if (n && !n.endsWith("-gasho")) return n;
  return UNTITLED;
}

/** When a chat was last used: its session's latest activity, else when it was made. */
export const lastUsed = (chat: Chat, session: SessionInfo | undefined): number => Math.max(chat.createdAt, session?.lastActivityAt ?? 0, session?.startedAt ?? 0);

/** A chat of a working server, as the page lists them. */
export interface ListedChat {
  machine: MachineInfo;
  chat: ChatWithDir;
  session: SessionInfo | undefined;
  title: string;
  lastUsed: number;
}

/** The chats of every working server, the one used last first. */
export function listChats(machines: MachineInfo[], lists: Record<string, ChatWithDir[] | undefined>): ListedChat[] {
  return machines
    .flatMap((machine) =>
      (lists[machine.id] ?? []).map((chat) => {
        const session = chatSession(machine, chat);
        return { machine, chat, session, title: chatTitle(chat, session), lastUsed: lastUsed(chat, session) };
      }),
    )
    .sort((a, b) => b.lastUsed - a.lastUsed);
}

export type Day = "today" | "yesterday" | "earlier";

export const DAY_NAMES: Record<Day, string> = { today: "今日", yesterday: "昨日", earlier: "それより前" };

const DAYS: readonly Day[] = ["today", "yesterday", "earlier"];

/** The day, in this browser's time zone, of `at` seen from `now`. */
export function dayOf(at: number, now: number): Day {
  const start = new Date(now);
  start.setHours(0, 0, 0, 0);
  const today = start.getTime();
  if (at >= today) return "today";
  start.setDate(start.getDate() - 1);
  return at >= start.getTime() ? "yesterday" : "earlier";
}

/** The chats (in the order given) by the day they were last used, without the days that have none. */
export function byDay(chats: ListedChat[], now: number): { day: Day; chats: ListedChat[] }[] {
  return DAYS.map((day) => ({ day, chats: chats.filter((c) => dayOf(c.lastUsed, now) === day) })).filter((g) => g.chats.length > 0);
}
