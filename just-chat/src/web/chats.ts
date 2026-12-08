// What the Chat page decides, apart from drawing it: which working servers can start a chat, what a new chat starts
// with, how a chat is named, and which session runs it now.
import type { EffortLevel, MachineInfo, SessionInfo, SessionModel } from "@gasho/plugin-sdk";
import type { Chat, ChatAgent, ChatWithDir } from "../types.ts";

/** What a new chat starts with; the last one chosen is kept (useSharedState) as the next one's default. */
export interface Choice {
  machine: string;
  agent: ChatAgent;
  /** Claude Code only; absent: the Gasho server's default. */
  model?: SessionModel;
  /** Absent: the Gasho server's default. */
  effort?: EffortLevel;
}

export const AGENT_NAMES: Record<ChatAgent, string> = { claude: "Claude Code", codex: "Codex" };

/** Claude Code's models, when the working server has not read its /model picker yet. */
export const FALLBACK_MODELS: { id: SessionModel; name: string }[] = [
  { id: "default", name: "Default" },
  { id: "opus", name: "Opus" },
  { id: "sonnet", name: "Sonnet" },
  { id: "haiku", name: "Haiku" },
];

const CLAUDE_EFFORTS: EffortLevel[] = ["low", "medium", "high", "xhigh", "max"];
// Codex has no "max"; it checks the rest against its model, and refuses a level its model does not have.
const CODEX_EFFORTS: EffortLevel[] = ["low", "medium", "high", "xhigh"];

export const effortsOf = (agent: ChatAgent): EffortLevel[] => (agent === "codex" ? CODEX_EFFORTS : CLAUDE_EFFORTS);

export const modelsOf = (machine: MachineInfo | undefined): { id: SessionModel; name: string }[] =>
  machine?.models?.length ? machine.models : FALLBACK_MODELS;

/** Whether the working server's gasho-daemon starts chats (session.launch's profile "chat"). */
export const startsChats = (m: MachineInfo): boolean => m.profiles?.includes("chat") === true;

/**
 * The agents a working server can start a chat with: those it found and can start. One that does not tell its agents
 * runs only Claude Code.
 */
export function agentsOf(m: MachineInfo): ChatAgent[] {
  if (!m.agents) return ["claude"];
  return (["claude", "codex"] as const).filter((a) => {
    const info = m.agents?.[a];
    return info !== undefined && info.canLaunch !== false && info.status !== "loginRequired";
  });
}

/** Why a new chat cannot be started there, for people; undefined when it can. */
export function machineProblem(m: MachineInfo, daemonReady: boolean): string | undefined {
  if (!m.connected) return "オフラインです。";
  if (!startsChats(m)) return "この gasho-daemon はチャットを起動できません。gasho-daemon を更新してください。";
  if (!daemonReady) return "Just Chat の daemon の部分が動いていません。";
  if (agentsOf(m).length === 0) return "Claude Code も Codex も使えません。";
  return undefined;
}

/**
 * What the form starts with: the last choice, as far as it still fits the working servers that can start chats (those
 * in `usable`); else the first of them, with its first agent.
 */
export function defaultChoice(last: Choice | undefined, usable: MachineInfo[]): Choice | undefined {
  const machine = usable.find((m) => m.id === last?.machine) ?? usable[0];
  if (!machine) return undefined;
  const agents = agentsOf(machine);
  const agent = last && agents.includes(last.agent) ? last.agent : agents[0];
  if (!agent) return undefined;
  return fitChoice({ machine: machine.id, agent, ...(last?.model ? { model: last.model } : {}), ...(last?.effort ? { effort: last.effort } : {}) }, machine);
}

/** The choice with what does not fit its agent or working server left out (a model for Codex, Codex's lack of "max"). */
export function fitChoice(c: Choice, machine: MachineInfo | undefined): Choice {
  const model = c.agent === "claude" && c.model && modelsOf(machine).some((m) => m.id === c.model) ? c.model : undefined;
  const effort = c.effort && effortsOf(c.agent).includes(c.effort) ? c.effort : undefined;
  return { machine: c.machine, agent: c.agent, ...(model ? { model } : {}), ...(effort ? { effort } : {}) };
}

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
