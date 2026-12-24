// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Main Conversession page (#/p/conversession/conversession):
// Left sidebar with "+ 新しい会議" and day-grouped meetings across working servers;
// Right main pane showing either the open meeting (MeetingView) or new meeting setup (NewMeeting).
// On narrow screens (< md), shows either the list or the open meeting / setup screen (Spec 9).
import { cn, useDaemonReady, useMachines, useNavigation, useNow, useRequest, type MachineInfo, type PageProps } from "@gasho/plugin-sdk";
import { Plus } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { MeetingListResponse } from "../types.ts";
import { MeetingView } from "./meeting-view.tsx";
import { byDay, DAY_NAMES, listMeetings, type ListedMeeting } from "./models.ts";
import { NewMeeting } from "./new-meeting.tsx";
import { LIST_MS, useReadAgain } from "./polling.ts";

export interface Source {
  ready: boolean;
  list?: MeetingListResponse;
  error?: string;
  loading: boolean;
  reload: () => void;
}

export type Sources = Record<string, Source>;

function MeetingSource({ machine, onSource }: { machine: MachineInfo; onSource: (id: string, s: Source | undefined) => void }) {
  const ready = useDaemonReady(machine.id).ready && machine.connected;
  const r = useRequest<MeetingListResponse>(ready ? { machine: machine.id, method: "list" } : undefined, { staleSeconds: 10 });
  // Until the list is asked for, useRequest gives the one kept since the page was last open as if it were just read.
  const [asked, setAsked] = useState(false);

  useEffect(() => {
    if (!ready) return;
    r.reload();
    setAsked(true);
  }, [ready, r.reload]);
  useReadAgain(r.reload, ready ? LIST_MS : undefined);
  // useRequest has no error while it reads again: the last one stays until the list is read.
  const lastError = useRef<string>(undefined);
  if (r.error || !r.loading) lastError.current = r.error;
  const error = lastError.current;

  useEffect(() => {
    onSource(machine.id, {
      ready,
      loading: r.loading || (ready && !asked),
      reload: r.reload,
      ...(r.data ? { list: r.data } : {}),
      ...(error ? { error } : {}),
    });
  }, [machine.id, ready, asked, r.data, error, r.loading, r.reload, onSource]);

  useEffect(() => () => onSource(machine.id, undefined), [machine.id, onSource]);
  return null;
}

function useSources(machines: MachineInfo[]): { sources: Sources; parts: React.ReactNode } {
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
  const parts = machines.map((m) => <MeetingSource key={m.id} machine={m} onSource={onSource} />);
  return { sources, parts };
}

interface MeetingRef {
  machine?: string;
  meeting: string;
}

export function ConversessionPage({ params }: PageProps) {
  const machines = useMachines();
  const nav = useNavigation();
  const now = useNow();
  const { sources, parts } = useSources(machines);

  const lists = useMemo(() => Object.fromEntries(Object.entries(sources).map(([id, s]) => [id, s.list?.meetings])), [sources]);
  const meetings = useMemo(() => listMeetings(machines, lists), [machines, lists]);

  const read = (s: Source | undefined) => s !== undefined && (!s.ready || s.list !== undefined || s.error !== undefined);
  const allRead = machines.every((m) => read(sources[m.id]));

  // Opened without choosing: what is shown first (the newest meeting, or "new") stays until the person opens something
  // else. It is chosen once every list is read, not from the lists kept since the page was last open.
  const [kept, setKept] = useState<MeetingRef | "new">();
  // The list still has it until it is read again.
  const [removedId, setRemovedId] = useState<string>();
  let first = kept;
  if (params.new || params.list || params.meeting) {
    first = undefined;
  } else if (!first && allRead && !Object.values(sources).some((s) => s.loading)) {
    const newest = meetings.find((m) => m.meeting.id !== removedId);
    first = newest ? { machine: newest.machine.id, meeting: newest.meeting.id } : "new";
  }
  if (first !== kept) setKept(first);

  const chosen: MeetingRef | undefined = params.meeting ? { machine: params.machine, meeting: params.meeting } : first === "new" ? undefined : first;
  const open: ListedMeeting | undefined =
    !params.new && !params.list && chosen ? meetings.find((m) => m.machine.id === chosen.machine && m.meeting.id === chosen.meeting) : undefined;
  const waiting =
    !params.new &&
    !params.list &&
    !open &&
    (chosen ? !read(sources[chosen.machine ?? ""]) && machines.some((m) => m.id === chosen.machine) : !first);

  const reload = (machineId: string) => sources[machineId]?.reload();
  const errors = Object.entries(sources).filter(([, s]) => s.error);

  const showingMain = Boolean(open || params.new || (params.meeting && !params.list));

  return (
    <div className="flex h-full min-h-0">
      {parts}
      <aside className={cn("w-full shrink-0 flex-col border-r border-border bg-surface md:flex md:w-72", showingMain ? "hidden" : "flex")}>
        <div className="p-2">
          <button
            type="button"
            className="inline-flex h-9 w-full cursor-pointer items-center justify-center gap-1.5 rounded-lg border border-border bg-background text-sm text-foreground hover:bg-surface-hover focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/50"
            onClick={() => nav.openPage("conversession", { new: "1" })}
          >
            <Plus className="size-4" aria-hidden />
            新しい会議
          </button>
        </div>

        <nav aria-label="会議の一覧" className="min-h-0 flex-1 overflow-y-auto px-2 pb-2">
          {errors.map(([id, s]) => (
            <p key={id} className="px-2 py-1 text-xs text-red-400">
              {machines.find((m) => m.id === id)?.name ?? id}：{s.error}
            </p>
          ))}
          {meetings.length === 0 && (
            <p className="px-2 py-3 text-xs text-muted-foreground">{allRead ? "会議はまだありません。" : "読み込み中…"}</p>
          )}
          {byDay(meetings, now).map((group) => (
            <section key={group.day} aria-labelledby={`conversession-day-${group.day}`} className="mt-2 first:mt-0">
              <h3 id={`conversession-day-${group.day}`} className="px-2 py-1 text-xs font-medium text-muted-foreground">
                {DAY_NAMES[group.day]}
              </h3>
              <ul className="flex flex-col gap-0.5">
                {group.items.map((item) => {
                  const current = open?.meeting.id === item.meeting.id && open.machine.id === item.machine.id;
                  const active = item.meeting.status !== "finished";
                  const statusLabel = !active ? "終了" : item.meeting.paused ? "一時停止中" : "進行中";
                  return (
                    <li key={`${item.machine.id}/${item.meeting.id}`}>
                      <a
                        href={nav.pageHref("conversession", { machine: item.machine.id, meeting: item.meeting.id })}
                        aria-current={current ? "page" : undefined}
                        className={cn(
                          "flex items-center gap-2 rounded-md border-l-2 px-2 py-1.5 text-sm hover:bg-surface-hover",
                          current
                            ? "border-primary bg-surface-hover font-medium text-foreground"
                            : "border-transparent text-muted-foreground hover:text-foreground",
                        )}
                      >
                        <span
                          aria-hidden
                          className={cn(
                            "size-2 shrink-0 rounded-full",
                            !active ? "bg-muted-foreground/40" : item.meeting.paused ? "bg-amber-400" : "bg-emerald-400",
                          )}
                        />
                        <span className="sr-only">{statusLabel}</span>
                        <span className="min-w-0 flex-1 truncate">{item.meeting.topic}</span>
                      </a>
                    </li>
                  );
                })}
              </ul>
            </section>
          ))}
        </nav>
      </aside>

      <main className={cn("min-h-0 min-w-0 flex-1 flex-col", showingMain ? "flex" : "hidden md:flex")}>
        {open ? (
          <MeetingView
            key={`${open.machine.id}/${open.meeting.id}`}
            machine={open.machine}
            meetingId={open.meeting.id}
            reloadList={() => reload(open.machine.id)}
            onRemoved={() => {
              setRemovedId(open.meeting.id);
              setKept(undefined);
            }}
          />
        ) : chosen && !waiting ? (
          <p className="p-6 text-sm text-muted-foreground">この会議は見つかりません。削除されたか、working server がオフラインです。</p>
        ) : waiting ? (
          <p className="p-6 text-sm text-muted-foreground">読み込み中…</p>
        ) : (
          <NewMeeting sources={sources} reload={reload} />
        )}
      </main>
    </div>
  );
}
