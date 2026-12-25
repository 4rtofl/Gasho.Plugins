// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The Chat page (#/p/just-chat/chat): the chats of every working server on the left, and on the right the one open
// (chat-view.tsx) or the first screen of a new one (new-chat.tsx). Its params: `machine` and `chat` (the chat open), or
// `new` (the first screen). Without them, the chat used last opens, and stays open until the person opens another one or
// removes it, whichever is used meanwhile; without any chat, the first screen.
import { cn, useDaemonReady, useMachines, useNavigation, useNow, useRequest, type MachineInfo, type PageProps } from "@gasho/plugin-sdk";
import { SquarePen } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import type { ChatList } from "../types.ts";
import { AgentMark } from "./agents.tsx";
import { byDay, DAY_NAMES, listChats, startsChats, type ListedChat } from "./chats.ts";
import { ChatView } from "./chat-view.tsx";
import { NewChat } from "./new-chat.tsx";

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
  // The chats removed here: left out before their working server's list is read again.
  const [removed, setRemoved] = useState<string[]>([]);
  const chats = useMemo(() => listChats(machines, lists).filter((c) => !removed.includes(c.chat.id)), [machines, lists, removed]);

  // The chat of the params; one removed here is as none, until the page is opened without it.
  const named = params.chat && !removed.includes(params.chat) ? params.chat : undefined;
  // The chat opened without params, which stays the one asked for.
  const [first, setFirst] = useState<{ machine: string; chat: string }>();
  const asked = named ? { machine: params.machine ?? "", chat: named } : params.new ? undefined : first;
  // Without params: the chat used last, once every working server's list has come.
  const read = (s: Source | undefined) => s !== undefined && (!s.ready || s.list !== undefined || s.error !== undefined);
  const allRead = machines.filter(startsChats).every((m) => read(sources[m.id]));
  const open: ListedChat | undefined = asked
    ? chats.find((c) => c.machine.id === asked.machine && c.chat.id === asked.chat)
    : !params.new && allRead
      ? chats[0]
      : undefined;
  useEffect(() => {
    if (named || params.new) setFirst(undefined);
    else if (!first && open) setFirst({ machine: open.machine.id, chat: open.chat.id });
  }, [named, params.new, first, open]);
  // A chat asked for waits for its working server's list; one that is offline or does not run the daemon part has none.
  const waiting = !params.new && !open && (asked ? !read(sources[asked.machine]) && machines.some((m) => m.id === asked.machine && startsChats(m)) : !allRead);

  const reload = (machine: string) => sources[machine]?.reload();
  const onRemoved = ({ machine, chat }: ListedChat) => {
    setRemoved((cur) => [...cur, chat.id]);
    setFirst(undefined);
    reload(machine.id);
    nav.openPage("chat");
  };
  const errors = Object.entries(sources).filter(([, s]) => s.error);

  return (
    <div className="flex h-full min-h-0">
      {parts}
      <aside className={cn("w-full shrink-0 flex-col border-r border-border bg-surface md:flex md:w-72", open || params.new ? "hidden" : "flex")}>
        <div className="p-2">
          <button
            type="button"
            className="inline-flex h-9 w-full cursor-pointer items-center justify-center gap-2 rounded-lg border border-border bg-background text-sm text-foreground hover:bg-surface-hover focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/50"
            onClick={() => nav.openPage("chat", { new: "1" })}
          >
            <SquarePen className="size-4" aria-hidden />
            新しいチャット
          </button>
        </div>
        <nav aria-label="チャット" className="min-h-0 flex-1 overflow-y-auto px-2 pb-2">
          {errors.map(([id, s]) => (
            <p key={id} className="px-2 py-1 text-xs text-red-400">
              {machines.find((m) => m.id === id)?.name ?? id}：{s.error}
            </p>
          ))}
          {chats.length === 0 && <p className="px-2 py-3 text-xs text-muted-foreground">{allRead ? "チャットはまだありません。" : "読み込み中…"}</p>}
          {byDay(chats, now).map((group) => (
            <section key={group.day} aria-labelledby={`just-chat-day-${group.day}`} className="mt-2 first:mt-0">
              <h3 id={`just-chat-day-${group.day}`} className="px-2 py-1 text-xs font-medium text-muted-foreground">
                {DAY_NAMES[group.day]}
              </h3>
              <ul className="flex flex-col gap-0.5">
                {group.chats.map((c) => {
                  const current = open?.chat.id === c.chat.id && open.machine.id === c.machine.id;
                  return (
                    <li key={`${c.machine.id}/${c.chat.id}`}>
                      <a
                        href={nav.pageHref("chat", { machine: c.machine.id, chat: c.chat.id })}
                        aria-current={current ? "page" : undefined}
                        className={cn(
                          "flex items-center gap-2 rounded-md px-2 py-1.5 text-sm hover:bg-surface-hover",
                          current ? "bg-surface-hover font-medium text-foreground" : "text-muted-foreground hover:text-foreground",
                        )}
                      >
                        <AgentMark agent={c.chat.agent} />
                        <span className="min-w-0 flex-1 truncate">{c.title}</span>
                      </a>
                    </li>
                  );
                })}
              </ul>
            </section>
          ))}
        </nav>
      </aside>
      <main className={cn("min-h-0 min-w-0 flex-1 flex-col", open || params.new ? "flex" : "hidden md:flex")}>
        {open ? (
          <ChatView key={`${open.machine.id}/${open.chat.id}`} listed={open} reload={() => reload(open.machine.id)} onRemoved={() => onRemoved(open)} />
        ) : asked && !waiting ? (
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

