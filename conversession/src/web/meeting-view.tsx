// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Live & archived meeting view: alternating left/right AI messages, centered human card,
// dashed muted monologues, typing & research indicators, auto hand-raise + pause button,
// departed AI rejoin, and Markdown minutes with copy button.
import { cn, Markdown, useCall, useEvent, useNavigation, type MachineInfo } from "@gasho/plugin-sdk";
import { ArrowLeft, Check, Copy, Flag, Hand, Pause, Play, RotateCcw, Search, Send, Trash2 } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  MAX_MESSAGE_CHARS,
  phaseOf,
  remainingMs,
  type DiscussionPhase,
  type MeetingEntry,
  type MeetingEvent,
  type MeetingSnapshot,
  type Participant,
} from "../types.ts";
import { computeTimelineSides, formatClock, nextSideForSpeaker, styleOfParticipant } from "./models.ts";
import { BUTTON, DANGER, ICON_BUTTON, PRIMARY, TEXTAREA } from "./ui.ts";

const PHASE_LABEL: Record<DiscussionPhase, string> = {
  early: "序盤",
  mid: "中盤",
  late: "終盤",
};

const DRAFT_KEY = (machineId: string, meetingId: string) => `conversession:draft:${machineId}:${meetingId}`;

function readDraft(machineId: string, meetingId: string): string {
  try {
    return window.localStorage.getItem(DRAFT_KEY(machineId, meetingId)) ?? "";
  } catch {
    return "";
  }
}

function writeDraft(machineId: string, meetingId: string, text: string): void {
  try {
    if (text) window.localStorage.setItem(DRAFT_KEY(machineId, meetingId), text);
    else window.localStorage.removeItem(DRAFT_KEY(machineId, meetingId));
  } catch {
    // storage unavailable
  }
}

function statusBadge(m: MeetingSnapshot, now: number): string {
  if (m.status === "opening") return "最初の一巡";
  if (m.status === "discussing") return `${PHASE_LABEL[phaseOf(m, now)]}・残り ${formatClock(remainingMs(m, now))}`;
  if (m.status === "closing") return "ラスト1周";
  if (m.status === "minutes") return m.minutesError ? "議事録の作成に失敗" : "議事録を作成中…";
  return "終了";
}

function isCoarsePointer(): boolean {
  return typeof window !== "undefined" && typeof window.matchMedia === "function" && window.matchMedia("(pointer: coarse)").matches;
}

function mergeSnapshot(prev: MeetingSnapshot | undefined, next: MeetingSnapshot, requestedAfterSeq: number): MeetingSnapshot {
  if (!prev || prev.id !== next.id || requestedAfterSeq === 0) return next;
  if (next.entries.length === 0) return { ...next, entries: prev.entries };
  const existing = new Set(prev.entries.map((e) => e.seq));
  const appended = next.entries.filter((e) => !existing.has(e.seq));
  return { ...next, entries: [...prev.entries, ...appended] };
}

export function MeetingView({
  machine,
  meetingId,
  reloadList,
  onRemoved,
}: {
  machine: MachineInfo;
  meetingId: string;
  reloadList: () => void;
  onRemoved?: () => void;
}) {
  const nav = useNavigation();
  const call = useCall();
  const callRef = useRef(call);
  callRef.current = call;
  const event = useEvent<MeetingEvent>("meeting", { machine: machine.id });

  const [meeting, setMeeting] = useState<MeetingSnapshot>();
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string>();
  const [actionError, setActionError] = useState<string>();
  const [busy, setBusy] = useState<string>();
  const [confirming, setConfirming] = useState<"wrapUp" | "delete" | null>(null);
  const confirmTriggerRef = useRef<"header-wrapUp" | "banner-wrapUp" | "delete" | null>(null);
  const headerWrapUpBtnRef = useRef<HTMLButtonElement>(null);
  const bannerWrapUpBtnRef = useRef<HTMLButtonElement>(null);
  const deleteBtnRef = useRef<HTMLButtonElement>(null);
  const confirmPrimaryRef = useRef<HTMLButtonElement>(null);
  const [copied, setCopied] = useState(false);
  const [now, setNow] = useState(() => Date.now());

  // Human draft & local hand-raise tracking.
  const [draft, setDraft] = useState(() => readDraft(machine.id, meetingId));
  const localRaisedSourceRef = useRef<"typing" | "button" | null>(null);
  const lastSeqRef = useRef(0);
  const fetchInFlightRef = useRef(false);
  const pendingRefetchRef = useRef(false);
  const logRef = useRef<HTMLDivElement>(null);
  const stickBottomRef = useRef(true);

  const fetchSnapshot = useCallback(
    async (full = false) => {
      if (!machine.connected) return;
      if (fetchInFlightRef.current) {
        pendingRefetchRef.current = true;
        return;
      }
      fetchInFlightRef.current = true;
      const afterSeq = full ? 0 : lastSeqRef.current;
      try {
        const r = await callRef.current<MeetingSnapshot>({
          machine: machine.id,
          method: "get",
          params: { id: meetingId, afterSeq },
        });
        if (!r.ok) {
          setError(r.error);
          return;
        }
        setError(undefined);
        lastSeqRef.current = Math.max(lastSeqRef.current, r.data.lastSeq);
        setMeeting((prev) => mergeSnapshot(prev, r.data, afterSeq));
      } finally {
        fetchInFlightRef.current = false;
        setLoading(false);
        if (pendingRefetchRef.current) {
          pendingRefetchRef.current = false;
          void fetchSnapshot(false);
        }
      }
    },
    [machine.connected, machine.id, meetingId],
  );

  // Initial load on mount / meeting change.
  useEffect(() => {
    lastSeqRef.current = 0;
    setMeeting(undefined);
    setLoading(true);
    setError(undefined);
    setDraft(readDraft(machine.id, meetingId));
    localRaisedSourceRef.current = null;
    void fetchSnapshot(true);
  }, [machine.id, meetingId, fetchSnapshot]);

  // Incremental refresh whenever daemon emits an event for this meeting.
  useEffect(() => {
    if (!event || event.id !== meetingId) return;
    void fetchSnapshot(false);
  }, [event?.revision, event?.id, meetingId, fetchSnapshot]);

  // Live 1-second timer tick while the meeting clock is running.
  const clockRunning = meeting !== undefined && meeting.runningSince !== null && !meeting.paused && meeting.status !== "finished";
  useEffect(() => {
    if (!clockRunning) return;
    setNow(Date.now());
    const t = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(t);
  }, [clockRunning]);

  // Keep draft persisted per device (Spec 7.1).
  useEffect(() => {
    writeDraft(machine.id, meetingId, draft);
  }, [machine.id, meetingId, draft]);

  // Clear wrap-up confirmation automatically if the meeting advances to closing/minutes/finished.
  const canWrapUp = meeting !== undefined && (meeting.status === "opening" || meeting.status === "discussing");
  useEffect(() => {
    if (!canWrapUp) setConfirming((cur) => (cur === "wrapUp" ? null : cur));
  }, [canWrapUp]);

  // Move focus into inline confirmation when it opens (WCAG 2.4.3).
  useEffect(() => {
    if (confirming !== null) {
      confirmPrimaryRef.current?.focus();
    }
  }, [confirming]);

  const openConfirm = (kind: "wrapUp" | "delete", trigger: "header-wrapUp" | "banner-wrapUp" | "delete") => {
    confirmTriggerRef.current = trigger;
    setConfirming(kind);
  };

  const cancelConfirm = () => {
    const trigger = confirmTriggerRef.current;
    confirmTriggerRef.current = null;
    setConfirming(null);
    queueMicrotask(() => {
      if (trigger === "header-wrapUp") headerWrapUpBtnRef.current?.focus();
      else if (trigger === "banner-wrapUp") bannerWrapUpBtnRef.current?.focus();
      else if (trigger === "delete") deleteBtnRef.current?.focus();
    });
  };

  // Heartbeat every 10s while this browser actively holds hand-raise (so 30s timeout only fires if browser closes).
  // It must not start over when the draft changes, or it never fires while the person keeps typing.
  const canSpeak = meeting !== undefined && (meeting.status === "opening" || meeting.status === "discussing" || meeting.status === "closing");
  useEffect(() => {
    if (!canSpeak || !machine.connected) return;
    const t = setInterval(() => {
      const current = localRaisedSourceRef.current;
      if (!current) return;
      void callRef.current({
        machine: machine.id,
        method: "handRaise",
        params: { id: meetingId, raised: true, source: current },
      });
    }, 10_000);
    return () => clearInterval(t);
  }, [canSpeak, machine.connected, machine.id, meetingId]);

  // Auto-scroll timeline to bottom when new entries arrive and reader was at the bottom.
  const entryCount = meeting?.entries.length ?? 0;
  const speakingKey = meeting?.speakingParticipantIds.join(",") ?? "";
  useEffect(() => {
    const el = logRef.current;
    if (!el || !stickBottomRef.current) return;
    el.scrollTop = el.scrollHeight;
  }, [entryCount, speakingKey, meeting?.minutes]);

  const onLogScroll = () => {
    const el = logRef.current;
    if (!el) return;
    stickBottomRef.current = el.scrollHeight - el.scrollTop - el.clientHeight < 64;
  };

  const applyResponse = (data: MeetingSnapshot) => {
    lastSeqRef.current = Math.max(lastSeqRef.current, data.lastSeq);
    setMeeting(data);
    reloadList();
  };

  const handleDraftChange = (next: string) => {
    const hadText = draft.trim().length > 0;
    const hasText = next.trim().length > 0;
    setDraft(next);
    if (!canSpeak || !machine.connected) return;
    if (hasText && localRaisedSourceRef.current === null) {
      localRaisedSourceRef.current = "typing";
      void callRef.current<MeetingSnapshot>({
        machine: machine.id,
        method: "handRaise",
        params: { id: meetingId, raised: true, source: "typing" },
      }).then((r) => {
        if (r.ok) applyResponse(r.data);
      });
    } else if (hadText && !hasText) {
      if (localRaisedSourceRef.current === "typing") {
        localRaisedSourceRef.current = null;
      }
      void callRef.current<MeetingSnapshot>({
        machine: machine.id,
        method: "handRaise",
        params: { id: meetingId, raised: false, source: "typing" },
      }).then((r) => {
        if (r.ok) applyResponse(r.data);
      });
    }
  };

  const toggleHandRaiseButton = async () => {
    if (!meeting || !canSpeak || !machine.connected) return;
    setActionError(undefined);
    const currentlyRaised = meeting.handRaised !== null;
    const nextRaised = !currentlyRaised;
    localRaisedSourceRef.current = nextRaised ? "button" : null;
    const r = await call<MeetingSnapshot>({
      machine: machine.id,
      method: "handRaise",
      params: { id: meetingId, raised: nextRaised, source: "button" },
      summary: nextRaised ? "挙手する" : "挙手を取り下げる",
    });
    if (!r.ok) {
      if (nextRaised) localRaisedSourceRef.current = null; // or the heartbeat raises it later
      setActionError(r.error);
      return;
    }
    applyResponse(r.data);
  };

  const sendHumanMessage = async () => {
    const text = draft.trim();
    if (!text || !canSpeak || !machine.connected || busy) return;
    setBusy("send");
    setActionError(undefined);
    const r = await call<MeetingSnapshot>({
      machine: machine.id,
      method: "send",
      params: { id: meetingId, text },
      summary: "会議に発言する",
    });
    setBusy(undefined);
    if (!r.ok) {
      setActionError(r.error);
      return;
    }
    localRaisedSourceRef.current = null;
    setDraft("");
    writeDraft(machine.id, meetingId, "");
    stickBottomRef.current = true;
    applyResponse(r.data);
  };

  const togglePause = async () => {
    if (!meeting || !machine.connected || busy) return;
    const isPausedOrPending = meeting.manualPaused || meeting.paused;
    const method = isPausedOrPending ? "resume" : "pause";
    setBusy(method);
    setActionError(undefined);
    const r = await call<MeetingSnapshot>({
      machine: machine.id,
      method,
      params: { id: meetingId },
      summary: method === "pause" ? "会議を一時停止する" : "会議を再開する",
    });
    setBusy(undefined);
    if (!r.ok) {
      setActionError(r.error);
      return;
    }
    if (method === "resume") localRaisedSourceRef.current = null;
    applyResponse(r.data);
  };

  const wrapUp = async () => {
    if (!meeting || !machine.connected || busy) return;
    setBusy("wrapUp");
    setActionError(undefined);
    const r = await call<MeetingSnapshot>({
      machine: machine.id,
      method: "wrapUp",
      params: { id: meetingId },
      summary: "会議のまとめに入る",
    });
    setBusy(undefined);
    setConfirming(null);
    if (!r.ok) {
      setActionError(r.error);
      return;
    }
    localRaisedSourceRef.current = null;
    applyResponse(r.data);
  };

  const rejoin = async (participantId: string) => {
    if (!meeting || !machine.connected || busy) return;
    setBusy(`rejoin:${participantId}`);
    setActionError(undefined);
    const r = await call<MeetingSnapshot>({
      machine: machine.id,
      method: "rejoin",
      params: { id: meetingId, participantId },
      summary: "退席した AI を会議に戻す",
    });
    setBusy(undefined);
    if (!r.ok) {
      setActionError(r.error);
      return;
    }
    applyResponse(r.data);
  };

  const retryMinutes = async () => {
    if (!meeting || !machine.connected || busy) return;
    setBusy("retryMinutes");
    setActionError(undefined);
    const r = await call<MeetingSnapshot>({
      machine: machine.id,
      method: "retryMinutes",
      params: { id: meetingId },
      summary: "議事録をもう一度作る",
    });
    setBusy(undefined);
    if (!r.ok) {
      setActionError(r.error);
      return;
    }
    applyResponse(r.data);
  };

  const removeMeeting = async () => {
    if (!machine.connected || busy) return;
    setBusy("remove");
    setActionError(undefined);
    const r = await call<{ id: string }>({
      machine: machine.id,
      method: "remove",
      params: { id: meetingId },
      summary: "会議を削除する",
    });
    setBusy(undefined);
    setConfirming(null);
    if (!r.ok) {
      setActionError(r.error);
      return;
    }
    writeDraft(machine.id, meetingId, "");
    onRemoved?.();
    reloadList();
    nav.openPage("conversession");
  };

  const copyMinutes = async () => {
    if (!meeting?.minutes) return;
    try {
      await navigator.clipboard.writeText(meeting.minutes);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      setActionError("クリップボードにコピーできませんでした。");
    }
  };

  const participantsById = useMemo(
    () => new Map<string, Participant>((meeting?.participants ?? []).map((p) => [p.id, p])),
    [meeting?.participants],
  );
  const sides = useMemo(() => computeTimelineSides(meeting?.entries ?? []), [meeting?.entries]);

  if (loading && !meeting) {
    return <p className="p-6 text-sm text-muted-foreground">読み込み中…</p>;
  }

  if (error && !meeting) {
    return (
      <div className="p-6 text-sm">
        <p role="alert" className="text-red-400">
          {error}
        </p>
        <button type="button" className={cn(BUTTON, "mt-3")} onClick={() => void fetchSnapshot(true)}>
          読み込み直す
        </button>
      </div>
    );
  }

  if (!meeting) {
    return <p className="p-6 text-sm text-muted-foreground">会議が見つかりません。</p>;
  }

  const researchingAIs = meeting.participants.filter((p) => p.researching !== null);
  const departedAIs = meeting.participants.filter((p) => p.status === "departed");
  const isPausedOrPending = meeting.manualPaused || meeting.paused;
  const pausePending = !meeting.paused && (meeting.manualPaused || meeting.handRaised !== null) && meeting.speakingParticipantIds.length > 0;

  return (
    <div className="flex h-full min-h-0 flex-col">
      {/* Header */}
      <header className="flex flex-wrap items-center gap-2 border-b border-border px-3 py-2">
        <a
          href={nav.pageHref("conversession", { list: "1" })}
          className="inline-flex size-9 shrink-0 items-center justify-center rounded-md text-muted-foreground hover:bg-surface-hover hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/50 md:hidden"
          aria-label="会議の一覧"
        >
          <ArrowLeft className="size-4" aria-hidden />
        </a>
        <div className="min-w-0 flex-1">
          <h2 className="truncate text-sm font-semibold" title={meeting.topic}>
            {meeting.topic}
          </h2>
          <p className="flex flex-wrap items-center gap-x-3 gap-y-0.5 text-xs text-muted-foreground">
            <span>{statusBadge(meeting, now)}</span>
            <span>
              発言 {meeting.aiTurnCount} / {meeting.maxTurns}
            </span>
            <span>{machine.name}</span>
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          {canSpeak && confirming === null && (
            <>
              <button
                type="button"
                className={BUTTON}
                onClick={() => void togglePause()}
                disabled={busy !== undefined || !machine.connected}
              >
                {isPausedOrPending ? <Play className="size-3.5" aria-hidden /> : <Pause className="size-3.5" aria-hidden />}
                {isPausedOrPending ? "再開" : "一時停止"}
              </button>
              {canWrapUp && (
                <button
                  ref={headerWrapUpBtnRef}
                  type="button"
                  className={BUTTON}
                  onClick={() => openConfirm("wrapUp", "header-wrapUp")}
                  disabled={busy !== undefined || !machine.connected}
                >
                  <Flag className="size-3.5" aria-hidden />
                  まとめに入る
                </button>
              )}
            </>
          )}
          {confirming === "wrapUp" && canWrapUp && (
            <div role="group" aria-label="まとめの確認" aria-live="polite" className="flex flex-wrap items-center gap-1.5">
              <span className="text-xs text-muted-foreground">議論を終えてまとめに進みますか？</span>
              <button ref={confirmPrimaryRef} type="button" className={PRIMARY} onClick={() => void wrapUp()} disabled={busy !== undefined}>
                {busy === "wrapUp" ? "移行中…" : "まとめに進む"}
              </button>
              <button type="button" className={BUTTON} onClick={cancelConfirm} disabled={busy !== undefined}>
                やめる
              </button>
            </div>
          )}
          {confirming === null && (
            <button
              ref={deleteBtnRef}
              type="button"
              className={ICON_BUTTON}
              aria-label="会議を削除"
              title="会議を削除"
              onClick={() => openConfirm("delete", "delete")}
              disabled={busy !== undefined || !machine.connected}
            >
              <Trash2 className="size-4" aria-hidden />
            </button>
          )}
          {confirming === "delete" && (
            <div role="group" aria-label="会議の削除" aria-live="polite" className="flex flex-wrap items-center gap-1.5">
              <span className="text-xs text-muted-foreground">会議を削除しますか？</span>
              <button ref={confirmPrimaryRef} type="button" className={DANGER} onClick={() => void removeMeeting()} disabled={busy !== undefined}>
                {busy === "remove" ? "削除中…" : "削除する"}
              </button>
              <button type="button" className={BUTTON} onClick={cancelConfirm} disabled={busy !== undefined}>
                やめる
              </button>
            </div>
          )}
        </div>
      </header>

      {/* Participant status bar */}
      <div className="flex flex-wrap items-center gap-1.5 border-b border-border bg-surface/60 px-3 py-1.5 text-xs">
        {meeting.participants.map((p) => {
          const style = styleOfParticipant(p.colorIndex);
          const departed = p.status === "departed";
          return (
            <div
              key={p.id}
              className={cn(
                "inline-flex items-center gap-1.5 rounded-full border px-2 py-0.5",
                departed ? "border-border bg-background/60 text-muted-foreground" : cn(style.border, style.badgeBg),
              )}
              title={`${p.name}（${p.modelLabel}${p.effort ? ` / ${p.effort}` : ""}）`}
            >
              <span className={departed ? "text-muted-foreground" : style.text} aria-hidden>
                {style.symbol}
              </span>
              <span className={cn("font-medium", departed && "line-through")}>{p.name}</span>
              <span className="text-[11px] text-muted-foreground">{p.turnCount}</span>
              {departed && (
                <>
                  {p.departedReason && <span className="text-[11px] text-red-400">({p.departedReason})</span>}
                  {canSpeak && (
                    <button
                      type="button"
                      aria-label={`${p.name} を戻す`}
                      className="ml-0.5 inline-flex h-6 cursor-pointer items-center rounded border border-border bg-background px-2 text-xs text-foreground hover:bg-surface-hover focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/50 disabled:opacity-50"
                      onClick={() => void rejoin(p.id)}
                      disabled={busy !== undefined || !machine.connected}
                    >
                      戻す
                    </button>
                  )}
                </>
              )}
            </div>
          );
        })}
      </div>

      {/* Banners: offline, action errors, pause/hand-raise status, active web searches */}
      {!machine.connected && (
        <p role="alert" className="border-b border-border bg-red-500/10 px-3 py-1.5 text-xs text-red-400">
          {machine.name} はオフラインです。つながると最新の状態を読み込みます。
        </p>
      )}
      {actionError && (
        <p role="alert" className="border-b border-border bg-red-500/10 px-3 py-1.5 text-xs text-red-400">
          {actionError}
        </p>
      )}

      {/* Too few AIs banner (Spec 8) */}
      {meeting.systemPausedReason === "too_few_ais" && canSpeak && (
        <div role="status" className="flex flex-wrap items-center gap-2 border-b border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs">
          <span className="min-w-0 flex-1">参加できる AI が 1 体以下になったため一時停止しています。AI を戻すか、まとめに入ってください。</span>
          <div className="flex flex-wrap items-center gap-1.5">
            {departedAIs.map((p) => (
              <button
                key={p.id}
                type="button"
                className={BUTTON}
                onClick={() => void rejoin(p.id)}
                disabled={busy !== undefined || !machine.connected}
              >
                <RotateCcw className="size-3" aria-hidden />
                {p.name} を戻す
              </button>
            ))}
            {canWrapUp && confirming !== "wrapUp" && (
              <button
                ref={bannerWrapUpBtnRef}
                type="button"
                className={BUTTON}
                onClick={() => openConfirm("wrapUp", "banner-wrapUp")}
                disabled={busy !== undefined || !machine.connected}
              >
                <Flag className="size-3" aria-hidden />
                まとめに入る
              </button>
            )}
          </div>
        </div>
      )}

      {/* Restart / Manual pause / Hand-raise status banner (Spec 7 & 9) */}
      {canSpeak && meeting.systemPausedReason !== "too_few_ais" && (meeting.paused || pausePending) && (
        <div role="status" className="flex flex-wrap items-center justify-between gap-2 border-b border-border bg-surface px-3 py-2 text-xs">
          {pausePending ? (
            <span className="text-muted-foreground">
              {meeting.manualPaused ? "一時停止を予約しました" : "挙手中"}（生成中の発言が終わると会議とタイマーが止まります…）
            </span>
          ) : meeting.systemPausedReason === "restarted" ? (
            <span>{machine.name} が再起動したため一時停止しています。「再開」を押すか、発言を送ると再開します。</span>
          ) : meeting.manualPaused ? (
            <span>一時停止ボタンで停止しています。「再開」を押すか、発言を送ると再開します。</span>
          ) : meeting.handRaised?.source === "button" ? (
            <span>挙手中で停止しています。発言を送るか、もう一度「挙手」を押すと再開します。</span>
          ) : (
            <span>入力による自動挙手で停止しています。発言を送るか、入力欄を空にすると再開します。</span>
          )}
          {meeting.paused && (
            <button type="button" className={BUTTON} onClick={() => void togglePause()} disabled={busy !== undefined || !machine.connected}>
              <Play className="size-3" aria-hidden />
              再開
            </button>
          )}
        </div>
      )}

      {/* Active Web search indicators (Spec 6) */}
      {researchingAIs.length > 0 && (
        <div role="status" className="flex flex-col gap-1 border-b border-border bg-surface/40 px-3 py-1.5 text-xs text-muted-foreground">
          {researchingAIs.map((p) => (
            <div key={p.id} className="flex items-center gap-1.5">
              <Search className="size-3.5 shrink-0 animate-pulse" aria-hidden />
              <span className="truncate">
                {p.name} が調べています：{p.researching?.query}
              </span>
            </div>
          ))}
        </div>
      )}

      {/* Timeline */}
      <div
        ref={logRef}
        role="log"
        aria-label="会議のログ"
        onScroll={onLogScroll}
        className="min-h-0 flex-1 overflow-y-auto px-3 py-4 md:px-6"
      >
        <div className="mx-auto flex w-full max-w-4xl flex-col gap-3">
          {/* Topic card */}
          <div className="rounded-lg border border-border bg-surface/60 px-3.5 py-2.5 text-xs">
            <span className="font-medium text-muted-foreground">議題</span>
            <p className="mt-1 whitespace-pre-wrap text-sm text-foreground">{meeting.topic}</p>
          </div>

          {meeting.entries.map((entry) => (
            <TimelineEntry
              key={entry.seq}
              entry={entry}
              participant={entry.kind === "ai" ? participantsById.get(entry.participantId) : undefined}
              side={entry.kind === "ai" ? (sides.get(entry.seq) ?? "left") : undefined}
            />
          ))}

          {/* Typing / generating indicators (Spec 9) */}
          {meeting.speakingParticipantIds.map((pid) => {
            const p = participantsById.get(pid);
            if (!p) return null;
            const style = styleOfParticipant(p.colorIndex);
            const side = nextSideForSpeaker(meeting.entries, pid);
            return (
              <div
                key={`typing-${pid}`}
                role="status"
                className={cn("flex flex-col", side === "right" ? "items-end" : "items-start")}
              >
                <div className={cn("flex items-center gap-1.5 text-xs", side === "right" && "flex-row-reverse")}>
                  <span className={style.text} aria-hidden>
                    {style.symbol}
                  </span>
                  <span className="font-medium">{p.name}</span>
                  <span className="text-muted-foreground">入力中…</span>
                </div>
              </div>
            );
          })}

          {/* Minutes section at the end of timeline (Spec 3.4 & 9) */}
          {(meeting.status === "minutes" || meeting.status === "finished") && (
            <section aria-label="議事録" className="mt-4 rounded-xl border border-border bg-surface p-4">
              <div className="mb-3 flex items-center justify-between gap-2 border-b border-border pb-2">
                <h3 className="text-sm font-semibold">議事録</h3>
                {meeting.minutes && (
                  <button type="button" className={BUTTON} onClick={() => void copyMinutes()}>
                    {copied ? <Check className="size-3.5 text-emerald-400" aria-hidden /> : <Copy className="size-3.5" aria-hidden />}
                    {copied ? "コピーしました" : "Markdown をコピー"}
                  </button>
                )}
              </div>
              {meeting.generatingMinutes ? (
                <p role="status" className="text-sm text-muted-foreground">
                  議事録を作成しています…
                </p>
              ) : meeting.minutesError ? (
                <div className="flex flex-col items-start gap-2 text-sm">
                  <p role="alert" className="text-red-400">
                    議事録を作成できませんでした：{meeting.minutesError}
                  </p>
                  <button type="button" className={PRIMARY} onClick={() => void retryMinutes()} disabled={busy !== undefined || !machine.connected}>
                    <RotateCcw className="size-3.5" aria-hidden />
                    もう一度作る
                  </button>
                </div>
              ) : meeting.minutes ? (
                <div className="prose-sm text-sm leading-relaxed">
                  <Markdown text={meeting.minutes} />
                </div>
              ) : null}
            </section>
          )}
        </div>
      </div>

      {/* Bottom human input bar (Spec 3.4 & 7) */}
      {canSpeak && (
        <div className="border-t border-border bg-surface/50 px-3 py-2.5 md:px-6">
          <form
            className="mx-auto flex w-full max-w-4xl items-end gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              void sendHumanMessage();
            }}
          >
            <button
              type="button"
              aria-pressed={meeting.handRaised !== null}
              className={cn(
                "inline-flex h-9 shrink-0 cursor-pointer items-center gap-1.5 rounded-md border px-2.5 text-xs font-medium focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/50 disabled:cursor-default disabled:opacity-50",
                meeting.handRaised !== null
                  ? "border-amber-500/50 bg-amber-500/15 text-amber-300"
                  : "border-border bg-background text-foreground hover:bg-surface-hover",
              )}
              onClick={() => void toggleHandRaiseButton()}
              disabled={busy !== undefined || !machine.connected}
            >
              <Hand className="size-3.5" aria-hidden />
              挙手
            </button>
            <div className="relative min-w-0 flex-1">
              <textarea
                rows={1}
                aria-label="会議への発言"
                placeholder="メッセージを入力…"
                className={cn(TEXTAREA, "max-h-32 min-h-9 resize-none py-2")}
                value={draft}
                maxLength={MAX_MESSAGE_CHARS}
                onChange={(e) => handleDraftChange(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing && !isCoarsePointer()) {
                    e.preventDefault();
                    void sendHumanMessage();
                  }
                }}
                disabled={busy === "send" || !machine.connected}
              />
            </div>
            <button
              type="submit"
              className={cn(PRIMARY, "h-9")}
              disabled={busy !== undefined || !machine.connected || draft.trim().length === 0}
            >
              <Send className="size-3.5" aria-hidden />
              送信
            </button>
          </form>
        </div>
      )}
    </div>
  );
}

function TimelineEntry({
  entry,
  participant,
  side,
}: {
  entry: MeetingEntry;
  participant?: Participant;
  side?: "left" | "right";
}) {
  if (entry.kind === "system") {
    return (
      <p className="mx-auto max-w-xl rounded-full bg-surface px-3 py-1 text-center text-xs text-muted-foreground">
        {entry.text}
      </p>
    );
  }

  if (entry.kind === "human") {
    return (
      <article
        aria-label="あなたの発言"
        className="mx-auto w-full max-w-2xl rounded-xl border-2 border-primary/40 bg-primary/[0.08] px-4 py-3"
      >
        <div className="mb-1 text-xs font-semibold text-primary">あなた</div>
        <p className="whitespace-pre-wrap text-sm leading-relaxed text-foreground">{entry.text}</p>
      </article>
    );
  }

  const style = styleOfParticipant(participant?.colorIndex ?? 0);
  const name = participant?.name ?? entry.participantId;
  const isRight = side === "right";

  return (
    <article
      aria-label={`${name} の発言`}
      data-side={side}
      className={cn("flex flex-col gap-1.5", isRight ? "items-end" : "items-start")}
    >
      <div className={cn("flex items-center gap-1.5 text-xs font-medium", isRight && "flex-row-reverse")}>
        <span className={style.text} aria-hidden>
          {style.symbol}
        </span>
        <span>{name}</span>
        {entry.stage === "closing" && <span className="rounded bg-surface px-1.5 py-0.5 text-[10px] text-muted-foreground">まとめ</span>}
      </div>

      {entry.speech && (
        <div className={cn("max-w-[85%] rounded-xl border px-3.5 py-2.5 text-sm leading-relaxed md:max-w-[72%]", style.border, style.bg)}>
          <p className="whitespace-pre-wrap text-foreground">{entry.speech}</p>
          {entry.sources && entry.sources.length > 0 && (
            <ul className="mt-2 flex flex-col gap-0.5 border-t border-border/60 pt-1.5 text-xs text-muted-foreground">
              {entry.sources.map((url) => (
                <li key={url} className="truncate">
                  <a href={url} target="_blank" rel="noopener noreferrer" className="underline underline-offset-2 hover:text-foreground">
                    {url}
                  </a>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}

      {entry.monologue && (
        <div
          data-kind="monologue"
          className="max-w-[85%] rounded-xl border border-dashed border-border bg-background/50 px-3 py-2 text-xs leading-relaxed text-muted-foreground md:max-w-[72%]"
        >
          <span className="mr-1.5 font-medium text-muted-foreground/80">独り言</span>
          <span className="whitespace-pre-wrap">{entry.monologue}</span>
        </div>
      )}
    </article>
  );
}
