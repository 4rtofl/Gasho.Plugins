// The Chat page (#/p/just-chat/chat): the chats of every working server on the left, and on the right the one open
// (chat-view.tsx) or the form of a new one (new-chat.tsx). Its params: `machine` and `chat` (the chat open), or `new`
// (the form). Without them, the chat used last opens; without any chat, the form.
import { cn, relativeTime, useDaemonReady, useMachines, useNavigation, useNow, useRequest, type MachineInfo, type PageProps } from "@gasho/plugin-sdk";
import { MessageCirclePlus } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import type { ChatList } from "../types.ts";
import { AGENT_NAMES, listChats, startsChats, type ListedChat } from "./chats.ts";
import { ChatView } from "./chat-view.tsx";
import { NewChat } from "./new-chat.tsx";
import { BUTTON } from "./ui.ts";

/** What one working server gave: its list of chats, and whether its daemon part runs. */
export interface Source {
  ready: boolean;
  list?: ChatList;
  error?: string;
  loading: boolean;
  reload: () => void;
}

export type Sources = Record<string, Source>;

/** The list of a working server's chats (`list`), as long as its daemon part runs; told to the page (`onSource`). */
export function ChatSource({ machine, onSource }: { machine: MachineInfo; onSource: (id: string, s: Source | undefined) => void }) {
  const ready = useDaemonReady(machine.id).ready && machine.connected;
  const r = useRequest<ChatList>(ready ? { machine: machine.id, method: "list" } : undefined, { staleSeconds: 10 });
  useEffect(() => {
    onSource(machine.id, { ready, loading: r.loading, reload: r.reload, ...(r.data ? { list: r.data } : {}), ...(r.error ? { error: r.error } : {}) });
  }, [machine.id, ready, r.data, r.error, r.loading, r.reload, onSource]);
  useEffect(() => () => onSource(machine.id, undefined), [machine.id, onSource]);
  return null;
}

/** The working servers' sources, kept by the page. */
export function useSources(machines: MachineInfo[]): { sources: Sources; parts: React.ReactNode } {
  const [sources, setSources] = useState<Sources>({});
  const onSource = useCallback((id: string, s: Source | undefined) => {
    setSources((cur) => {
      if (s) return { ...cur, [id]: s };
      if (!(id in cur)) return cur;
      const next = { ...cur };
      delete next[id];
      return next;
    });
  }, []);
  const parts = machines.filter(startsChats).map((m) => <ChatSource key={m.id} machine={m} onSource={onSource} />);
  return { sources, parts };
}

export function ChatPage({ params }: PageProps) {
  const machines = useMachines();
  const nav = useNavigation();
  const now = useNow();
  const { sources, parts } = useSources(machines);
  const lists = useMemo(() => Object.fromEntries(Object.entries(sources).map(([id, s]) => [id, s.list?.chats])), [sources]);
  const chats = useMemo(() => listChats(machines, lists), [machines, lists]);
  const several = machines.filter(startsChats).length > 1;

  const asked = params.chat ? chats.find((c) => c.machine.id === params.machine && c.chat.id === params.chat) : undefined;
  // Without params: the chat used last, once every working server's list has come.
  const read = (s: Source | undefined) => s !== undefined && (!s.ready || s.list !== undefined || s.error !== undefined);
  const allRead = machines.filter(startsChats).every((m) => read(sources[m.id]));
  const open: ListedChat | undefined = params.new ? undefined : (asked ?? (!params.chat && allRead ? chats[0] : undefined));
  // A chat asked for waits for its working server's list; one that is offline or does not run the daemon part has none.
  const waiting = !params.new && !open && (params.chat ? !read(sources[params.machine ?? ""]) && machines.some((m) => m.id === params.machine && startsChats(m)) : !allRead);

  const reload = (machine: string) => sources[machine]?.reload();
  const errors = Object.entries(sources).filter(([, s]) => s.error);

  return (
    <div className="flex h-full min-h-0">
      {parts}
      <aside className={cn("w-full shrink-0 flex-col border-r border-border md:flex md:w-72", open || params.new ? "hidden" : "flex")}>
        <div className="flex items-center justify-between gap-2 border-b border-border px-3 py-2">
          <h1 className="text-sm font-semibold">Chat</h1>
          <button type="button" className={BUTTON} onClick={() => nav.openPage("chat", { new: "1" })}>
            <MessageCirclePlus className="size-3.5" aria-hidden />
            新しいチャット
          </button>
        </div>
        <nav aria-label="チャット" className="min-h-0 flex-1 overflow-y-auto p-1.5">
          {errors.map(([id, s]) => (
            <p key={id} className="px-2 py-1 text-xs text-red-400">
              {machines.find((m) => m.id === id)?.name ?? id}：{s.error}
            </p>
          ))}
          {chats.length === 0 && <p className="px-2 py-3 text-xs text-muted-foreground">{allRead ? "チャットはまだありません。" : "読み込み中…"}</p>}
          <ul className="flex flex-col gap-0.5">
            {chats.map((c) => {
              const current = open?.chat.id === c.chat.id && open.machine.id === c.machine.id;
              return (
                <li key={`${c.machine.id}/${c.chat.id}`}>
                  <a
                    href={nav.pageHref("chat", { machine: c.machine.id, chat: c.chat.id })}
                    aria-current={current ? "page" : undefined}
                    className={cn(
                      "flex flex-col rounded-md px-2 py-1.5 text-sm hover:bg-surface-hover",
                      current ? "bg-surface-hover text-foreground" : "text-muted-foreground",
                    )}
                  >
                    <span className="truncate text-foreground">{c.title}</span>
                    <span className="truncate text-xs">
                      {[several ? c.machine.name : undefined, AGENT_NAMES[c.chat.agent], relativeTime(c.lastUsed, now)].filter(Boolean).join(" · ")}
                    </span>
                  </a>
                </li>
              );
            })}
          </ul>
        </nav>
      </aside>
      <main className={cn("min-h-0 min-w-0 flex-1 flex-col", open || params.new ? "flex" : "hidden md:flex")}>
        {open ? (
          <ChatView key={`${open.machine.id}/${open.chat.id}`} listed={open} reload={() => reload(open.machine.id)} />
        ) : params.chat && !waiting ? (
          <p className="p-6 text-sm text-muted-foreground">このチャットは見つかりません。削除されたか、その working server がオフラインです。</p>
        ) : waiting ? (
          <p className="p-6 text-sm text-muted-foreground">読み込み中…</p>
        ) : (
          <NewChat sources={sources} reload={reload} />
        )}
      </main>
    </div>
  );
}

