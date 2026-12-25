// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The panel 「覗く」 of a session (README.md「出すとき」): a question (optional) and 「覗く」, and the answers of the
// peeks as cards, the newest first, each with the time it was peeked at. When it opens, it reads the answers the daemon
// part kept for the session (`history`), below the peeks made meanwhile. Closing the panel stops the peeks that have not
// answered (`cancel`). While one has no answer, it asks which wait for their turn (`waiting`). It is made again for
// another session, not when /clear or /resume gives the session a new id.
import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { Eye, X } from "lucide-react";
import { Markdown, Panel, useCall, useNow, type PanelProps } from "@gasho/plugin-sdk";
import { MAX_QUESTION, type History, type HistoryParams, type Peek, type PeekParams, type Waiting } from "../types.ts";
import { useWaiting } from "./waiting.ts";

interface Card {
  waiter: string;
  question: string;
  answer?: string;
  /** When the fork was made. */
  at?: number;
  error?: string;
}

/** An id of this peek for `cancel`: crypto.randomUUID is not there on a page served over http. */
const newWaiter = () => `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;

/** The time a card was peeked at, "12:04:31", with the date when it is not of today: "11/17 12:04:31", "2025/12/31 12:04:31". */
export function timeOf(at: number, now: number): string {
  const d = new Date(at);
  const today = new Date(now);
  const time = d.toLocaleTimeString("ja-JP", { hour: "2-digit", minute: "2-digit", second: "2-digit" });
  if (d.toDateString() === today.toDateString()) return time;
  const date = d.toLocaleDateString("ja-JP", { ...(d.getFullYear() !== today.getFullYear() ? { year: "numeric" } : {}), month: "numeric", day: "numeric" });
  return `${date} ${time}`;
}

/** A key that belongs to the composition of Japanese text (an input method). */
const isComposing = (e: KeyboardEvent) => e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229;

const BUTTON =
  "inline-flex items-center gap-1.5 rounded-md border border-border px-3 py-1.5 text-sm outline-none transition-colors hover:bg-accent " +
  "hover:text-accent-foreground focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-50 disabled:hover:bg-transparent";

/**
 * Gasho draws a panel without a key of its session: the same panel may be drawn for another session, and after /clear
 * or /resume for the session's new id. Keyed by the session's first id, its cards go with the session alone.
 */
export function PeekPanel(props: PanelProps) {
  return <Peeks key={props.session.previousSessionIds?.[0] ?? props.session.sessionId} {...props} />;
}

function Peeks({ machine, session }: PanelProps) {
  const call = useCall();
  const [question, setQuestion] = useState("");
  const [cards, setCards] = useState<Card[]>([]);
  /** Why the answers kept for the session could not be read. */
  const [unread, setUnread] = useState<string>();
  const now = useNow();
  /** The peeks that have not answered, which closing the panel stops. */
  const pending = useRef(new Set<string>());
  const target = { machine: machine.id, sessionId: session.sessionId };
  const latest = useRef({ call, target });
  latest.current = { call, target };

  const unanswered = cards.filter((c) => c.answer === undefined && c.error === undefined).length;
  const waiting = useWaiting(async () => {
    const r = await latest.current.call<Waiting>({ ...latest.current.target, method: "waiting", params: {} });
    return r.ok ? r.data.waiters : undefined;
  }, unanswered);

  const cancel = (waiter: string) => void latest.current.call({ ...latest.current.target, method: "cancel", params: { waiter } });

  useEffect(() => {
    let open = true;
    const earlier = session.previousSessionIds;
    const params: HistoryParams = earlier?.length ? { previousSessionIds: earlier } : {};
    void latest.current.call<History>({ ...latest.current.target, method: "history", params }).then((r) => {
      if (!open) return;
      if (!r.ok) return setUnread(r.error);
      // Below the peeks made while they were read: those are newer.
      setCards((cs) => [...cs, ...r.data.peeks.map((p, i) => ({ waiter: `saved-${i}`, question: p.question, answer: p.answer, at: p.at }))]);
    });
    return () => {
      open = false;
      for (const waiter of pending.current) cancel(waiter);
      pending.current.clear();
    };
  }, []);

  const asked = question.trim();
  // The same question shares the fork that runs: a second press would add nothing.
  const asking = cards.some((c) => c.answer === undefined && c.error === undefined && c.question === asked);

  const peek = async () => {
    if (asking || asked.length > MAX_QUESTION) return;
    const waiter = newWaiter();
    setCards((cs) => [{ waiter, question: asked }, ...cs]);
    setQuestion("");
    pending.current.add(waiter);
    const account = session.account;
    const params: PeekParams = {
      waiter,
      ...(asked ? { question: asked } : {}),
      // Codex's and Antigravity's SessionInfo.model is the model's id; Claude Code's is its name, read by the daemon part.
      ...((session.agent ?? "claude") !== "claude" && session.model ? { model: session.model } : {}),
      ...(account !== undefined ? { account } : {}),
    };
    const r = await call<Peek>({ ...target, method: "peek", params });
    // Stopped, or the panel was closed.
    if (!pending.current.delete(waiter)) return;
    setCards((cs) => cs.map((c) => (c.waiter !== waiter ? c : r.ok ? { ...c, answer: r.data.answer, at: r.data.at } : { ...c, error: r.error })));
  };

  const stop = (waiter: string) => {
    if (!pending.current.delete(waiter)) return;
    cancel(waiter);
    setCards((cs) => cs.filter((c) => c.waiter !== waiter));
  };

  return (
    <Panel title="覗く" subtitle={`${machine.name} · ${session.name ?? session.cwd}`}>
      <div className="flex flex-col gap-3">
        <form
          className="flex flex-col gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            void peek();
          }}
        >
          <textarea
            value={question}
            onChange={(e) => setQuestion(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && (e.metaKey || e.ctrlKey) && !isComposing(e)) {
                e.preventDefault();
                void peek();
              }
            }}
            maxLength={MAX_QUESTION}
            rows={2}
            aria-label="質問（任意）"
            placeholder="質問（任意。空なら、いまの様子だけを聞く。⌘ + Enter で覗く）"
            className="w-full resize-y rounded-lg border border-border bg-transparent px-3 py-2 text-sm outline-none focus:border-foreground/40"
          />
          <div className="flex items-center justify-between gap-2">
            <p className="text-xs text-muted-foreground">会話には何も残さず、セッションも止めない</p>
            <button type="submit" className={BUTTON} disabled={asking}>
              <Eye className="size-3.5" aria-hidden />
              覗く
            </button>
          </div>
        </form>
        {unread !== undefined && <p className="text-xs text-red-600 dark:text-red-400">前に覗いた答えを読めませんでした（{unread}）</p>}
        <ul className="flex flex-col gap-2" aria-live="polite">
          {cards.map((c) => (
            <li key={c.waiter} className="flex flex-col gap-1.5 rounded-lg border border-border px-3 py-2 text-sm">
              <div className="flex items-start justify-between gap-2 text-xs text-muted-foreground">
                <span className="min-w-0 break-words">{c.question ? `質問: ${c.question}` : "いまの様子"}</span>
                {c.at !== undefined && <time dateTime={new Date(c.at).toISOString()}>{timeOf(c.at, now)} に覗いた</time>}
              </div>
              {c.answer !== undefined ? (
                <div className="min-w-0 break-words leading-relaxed">
                  <Markdown text={c.answer} />
                </div>
              ) : c.error !== undefined ? (
                <p className="text-red-600 dark:text-red-400">{c.error}</p>
              ) : (
                <div className="flex items-center justify-between gap-2 text-muted-foreground">
                  <span className="flex items-center gap-1.5">
                    <Eye className="size-3.5 animate-pulse" aria-hidden />
                    {waiting.includes(c.waiter) ? "順番を待っています…" : "覗いています…"}
                  </span>
                  <button type="button" className="rounded p-1 outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring" aria-label="止める" title="止める" onClick={() => stop(c.waiter)}>
                    <X className="size-3.5" aria-hidden />
                  </button>
                </div>
              )}
            </li>
          ))}
        </ul>
      </div>
    </Panel>
  );
}
