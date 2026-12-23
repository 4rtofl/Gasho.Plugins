// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// A chat open on the Chat page: its name (which can be changed), its working server and agent, and its conversation
// with a chat box (the SDK's Transcript and MessageInput, whose pickers change the model and the effort from the next
// message on; a Gasho without them, or with the Beta feature just-chat-pickers Off, shows the chat box without them). Its session's process is stopped by gasho-daemon when nobody
// uses it for a while (hibernation), and a message sent to it brings it back (`claude --resume`, Codex's thread/resume);
// when that fails, 「もう一度再開」 asks again (useWakeSession). A chat whose session Gasho no longer lists (Claude Code
// ended and gasho-daemon forgot it) is opened again when it is opened (useResumeSession), as a chat; not one another
// screen is removing, whose session it ended (useChatState).
import {
  MessageInput,
  Transcript,
  useCall,
  useNavigation,
  usePluginState,
  useRemoveSession,
  useWakeSession,
  type SessionInfo,
} from "@gasho/plugin-sdk";
import { ArrowLeft, Pencil, Trash2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { ChatWithDir } from "../types.ts";
import { AGENT_NAMES, AgentMark } from "./agents.tsx";
import { chatTitle, type ListedChat } from "./chats.ts";
import { freshFor, START_ERRORS, useChatState, useFreshSessions, useLaunchChat, useResumeChat } from "./start.ts";
import { BUTTON, DANGER, ICON_BUTTON, INPUT, PRIMARY } from "./ui.ts";

/** How often (ms) a chat another screen is removing is asked for again: whether it is gone, or stays after all. */
const REMOVAL_CHECK_MS = 2_000;

export function ChatView({ listed, reload, onRemoved }: { listed: ListedChat; reload: () => void; onRemoved: () => void }) {
  const { machine, chat, session } = listed;
  const nav = useNavigation();
  const call = useCall();
  const removeSession = useRemoveSession();
  const launchChat = useLaunchChat();
  const [startErrors, setStartErrors] = usePluginState<Record<string, string>>(START_ERRORS, {});
  const [renaming, setRenaming] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState<"rename" | "remove" | "start" | "resume">();
  const [error, setError] = useState<string>();
  const title = chatTitle(chat, session);

  // A session Gasho lists no more: its conversation is opened again, once by itself when the chat is opened (again on
  // 「もう一度開く」 after it failed). One this page just started or opened again is waited for a while instead (FRESH).
  const resumeChat = useResumeChat();
  const chatState = useChatState();
  const [removing, setRemoving] = useState(false);
  const [fresh] = useFreshSessions();
  const [resumeError, setResumeError] = useState<string>();
  const [warning, setWarning] = useState<string>();
  const tried = useRef<string>(undefined);
  const gone = machine.connected && !session && chat.sessionId ? chat.sessionId : undefined;
  const waitFor = freshFor(gone ? fresh[gone] : undefined, Date.now());
  const [, tick] = useState(0);
  useEffect(() => {
    if (!waitFor) return;
    const t = setTimeout(() => tick((n) => n + 1), waitFor);
    return () => clearTimeout(t);
  }, [gone, waitFor > 0]);
  const resume = async (sessionId: string) => {
    tried.current = sessionId;
    setBusy("resume");
    setResumeError(undefined);
    const now = await chatState(machine.id, chat.id);
    setRemoving(now.ok && now.state === "removing");
    const r = !now.ok ? now : now.state === "here" ? await resumeChat(machine.id, { ...chat, sessionId }) : { ok: false as const, lost: now.state };
    setBusy(undefined);
    if (!r.ok) {
      if ("error" in r) return setResumeError(r.error);
      if (r.lost === "removing") return setRemoving(true);
    } else if (r.warning) setWarning(r.warning);
    reload();
  };
  // Listed again, maybe under the id it had: when it goes once more, that is another time.
  useEffect(() => {
    if (session) tried.current = undefined;
  }, [session]);
  // One waited for is not opened again yet, but may be gone because its chat is being removed.
  useEffect(() => {
    if (!gone || waitFor <= 0) return;
    void chatState(machine.id, chat.id).then((now) => {
      if (now.ok && now.state === "removing") setRemoving(true);
      if (now.ok && now.state === "gone") reload();
    });
  }, [gone, waitFor > 0]);
  useEffect(() => {
    if (!gone || waitFor > 0 || busy !== undefined || tried.current === gone) return;
    void resume(gone);
  }, [gone, waitFor > 0, busy]);
  useEffect(() => {
    if (!removing || !gone || busy !== undefined) return;
    const t = setTimeout(() => void resume(gone), REMOVAL_CHECK_MS);
    return () => clearTimeout(t);
  }, [removing, gone, busy]);

  // The session went on under another id (/clear and the like): the list keeps the one it has now.
  const keeping = useRef<string>(undefined);
  useEffect(() => {
    const now = session?.sessionId;
    if (!now || now === chat.sessionId || keeping.current === now) return;
    keeping.current = now;
    void call<ChatWithDir>({ machine: machine.id, method: "attach", params: { id: chat.id, sessionId: now }, summary: "チャットのセッションを覚え直す" }).then(
      (r) => r.ok && reload(),
    );
  }, [session?.sessionId, chat.sessionId, chat.id, machine.id]);

  const rename = async (next: string) => {
    setBusy("rename");
    setError(undefined);
    const r = await call({ machine: machine.id, method: "rename", params: { id: chat.id, title: next }, summary: "チャットの名前を変える" });
    setBusy(undefined);
    if (!r.ok) return setError(r.error);
    setRenaming(false);
    reload();
  };

  const remove = async () => {
    setBusy("remove");
    setError(undefined);
    const change = (method: string, summary: string) => call({ machine: machine.id, method, params: { id: chat.id }, summary });
    const stop = (message: string) => {
      setBusy(undefined);
      setConfirming(false);
      setError(message);
    };
    // Told before the session ends: another screen with this chat open would open its conversation again.
    const begun = await change("startRemove", "チャットの削除を始める");
    if (!begun.ok) {
      reload();
      return stop(begun.error);
    }
    const giveUp = async (message: string) => {
      await change("cancelRemove", "チャットの削除をやめる");
      stop(message);
    };
    // The session first: its agent should not go on in a folder that is gone. Its conversation stays on the working
    // server. One just started may not be listed yet, and goes on all the same.
    const awaited = chat.sessionId && freshFor(fresh[chat.sessionId], Date.now()) > 0 ? chat.sessionId : undefined;
    const sessionId = session?.sessionId ?? awaited;
    if (sessionId) {
      const r = await removeSession({ machine: machine.id, sessionId });
      if (!r.ok) return giveUp(`セッションを終了できませんでした：${r.error}`);
    }
    const r = await change("remove", "チャットを削除する");
    if (!r.ok) return giveUp(r.error);
    onRemoved();
  };

  const start = async () => {
    setBusy("start");
    setError(undefined);
    const r = await launchChat(machine.id, chat);
    setBusy(undefined);
    setStartErrors((cur) => {
      const next = { ...cur };
      delete next[chat.id];
      return next;
    });
    if (!r.ok) setError(r.error);
    reload();
  };

  const startError = startErrors[chat.id];

  return (
    <div className="flex h-full min-h-0 flex-col">
      <header className="flex items-center gap-2 border-b border-border px-3 py-2">
        <a href={nav.pageHref("chat")} className="text-muted-foreground hover:text-foreground md:hidden" aria-label="チャットの一覧">
          <ArrowLeft className="size-4" aria-hidden />
        </a>
        <div className="min-w-0 flex-1">
          {renaming ? (
            <RenameForm initial={chat.title ?? ""} placeholder={title} busy={busy === "rename"} onSubmit={rename} onCancel={() => setRenaming(false)} />
          ) : (
            <h2 className="truncate text-sm font-semibold">{title}</h2>
          )}
          <p className="flex items-center gap-1 truncate text-xs text-muted-foreground">
            <AgentMark agent={chat.agent} className="size-3.5" decorative />
            {machine.name} · {AGENT_NAMES[chat.agent]}
          </p>
        </div>
        {!renaming && !confirming && (
          <div className="flex shrink-0 items-center gap-0.5">
            <button
              type="button"
              className={ICON_BUTTON}
              aria-label="名前を変える"
              title="名前を変える"
              onClick={() => setRenaming(true)}
              disabled={busy !== undefined || !machine.connected}
            >
              <Pencil className="size-4" aria-hidden />
            </button>
            <button
              type="button"
              className={ICON_BUTTON}
              aria-label="削除"
              title="削除"
              onClick={() => setConfirming(true)}
              disabled={busy !== undefined || !machine.connected}
            >
              <Trash2 className="size-4" aria-hidden />
            </button>
          </div>
        )}
        {confirming && (
          <div role="group" aria-label="チャットの削除" className="flex shrink-0 items-center gap-1.5">
            <span className="text-xs text-muted-foreground">セッションも終了します。</span>
            <button type="button" className={DANGER} onClick={() => void remove()} disabled={busy !== undefined}>
              {busy === "remove" ? "削除しています…" : "削除する"}
            </button>
            <button type="button" className={BUTTON} onClick={() => setConfirming(false)} disabled={busy !== undefined}>
              やめる
            </button>
          </div>
        )}
      </header>
      {error && (
        <p role="alert" className="border-b border-border px-3 py-1.5 text-xs text-red-400">
          {error}
        </p>
      )}
      {warning && <p className="border-b border-border px-3 py-1.5 text-xs text-muted-foreground">{warning}</p>}
      {session && machine.connected && <WakeBar machine={machine.id} session={session} />}
      <div className="min-h-0 flex-1">
        {!machine.connected ? (
          <Notice>{machine.name} はオフラインです。つながると、続きから会話できます。</Notice>
        ) : session ? (
          <Transcript
            machine={machine.id}
            sessionId={session.sessionId}
            footer={<MessageInput machine={machine.id} sessionId={session.sessionId} pickers className="mx-auto w-full max-w-3xl px-3 pb-3" />}
          />
        ) : !chat.sessionId ? (
          <Notice>
            <p>このチャットのセッションは、まだ起動していません。</p>
            {startError && <p className="mt-1 text-red-400">{startError}</p>}
            <button type="button" className={`${PRIMARY} mt-3`} onClick={() => void start()} disabled={busy !== undefined}>
              {busy === "start" ? "起動しています…" : "起動する"}
            </button>
          </Notice>
        ) : resumeError && busy !== "resume" ? (
          <Notice>
            <p>このチャットの会話を、続きから開けませんでした。</p>
            <p role="alert" className="mt-1 text-red-400">
              {resumeError}
            </p>
            <div className="mt-3 flex flex-wrap gap-2">
              <button type="button" className={PRIMARY} onClick={() => gone && void resume(gone)} disabled={busy !== undefined}>
                もう一度開く
              </button>
              <button type="button" className={BUTTON} onClick={() => nav.openPage("chat", { new: "1" })}>
                新しいチャットを始める
              </button>
            </div>
          </Notice>
        ) : removing ? (
          <Notice>このチャットは、削除の途中です。</Notice>
        ) : (
          <Notice>{waitFor > 0 && busy !== "resume" ? "セッションを待っています…" : "会話を続きから開いています…"}</Notice>
        )}
      </div>
    </div>
  );
}

/** A hibernated session that could not be brought back: why, and 「もう一度再開」 (useWakeSession). */
function WakeBar({ machine, session }: { machine: string; session: SessionInfo }) {
  const wake = useWakeSession();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  if (session.hibernation !== "hibernated" || !session.resumeError) return null;
  const again = async () => {
    setBusy(true);
    setError(undefined);
    const r = await wake({ machine, sessionId: session.sessionId });
    setBusy(false);
    if (!r.ok) setError(r.error);
  };
  return (
    <div role="group" aria-label="セッションの再開" className="flex items-center gap-2 border-b border-border px-3 py-1.5 text-xs">
      <p className="min-w-0 flex-1 text-red-400">
        セッションを再開できませんでした：{session.resumeError}
        {error && `（もう一度再開できませんでした：${error}）`}
      </p>
      <button type="button" className={BUTTON} onClick={() => void again()} disabled={busy}>
        {busy ? "再開しています…" : "もう一度再開"}
      </button>
    </div>
  );
}

function Notice({ children }: { children: React.ReactNode }) {
  return <div className="mx-auto max-w-lg p-6 text-sm text-muted-foreground">{children}</div>;
}

function RenameForm(props: { initial: string; placeholder: string; busy: boolean; onSubmit: (title: string) => void; onCancel: () => void }) {
  const [value, setValue] = useState(props.initial);
  return (
    <form
      className="flex items-center gap-1.5"
      onSubmit={(e) => {
        e.preventDefault();
        props.onSubmit(value);
      }}
    >
      <input
        className={INPUT}
        aria-label="チャットの名前"
        value={value}
        placeholder={props.placeholder}
        maxLength={200}
        autoFocus
        onChange={(e) => setValue(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Escape") props.onCancel();
        }}
        disabled={props.busy}
      />
      <button type="submit" className={BUTTON} disabled={props.busy}>
        {props.busy ? "保存しています…" : "保存"}
      </button>
      <button type="button" className={BUTTON} onClick={props.onCancel} disabled={props.busy}>
        やめる
      </button>
    </form>
  );
}
