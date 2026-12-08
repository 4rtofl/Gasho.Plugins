// A chat open on the Chat page: its name (which can be changed), its working server and agent, and its conversation
// with a chat box (the SDK's Transcript and MessageInput). Its session's process is stopped by gasho-daemon when nobody
// uses it for a while (hibernation), and a message sent to it brings it back (`claude --resume`, Codex's thread/resume).
// A chat whose session Gasho no longer lists cannot go on: the SDK gives plugins no session.resume (README).
import {
  MessageInput,
  Transcript,
  useCall,
  useNavigation,
  usePluginState,
  useRemoveSession,
} from "@gasho/plugin-sdk";
import { ArrowLeft, Pencil, Trash2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { ChatWithDir } from "../types.ts";
import { AGENT_NAMES, chatTitle, type ListedChat } from "./chats.ts";
import { START_ERRORS } from "./new-chat.tsx";
import { useLaunchChat } from "./start.ts";
import { BUTTON, DANGER, INPUT, PRIMARY } from "./ui.ts";

const when = (ms: number) =>
  new Date(ms).toLocaleString("ja-JP", { year: "numeric", month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" });

export function ChatView({ listed, reload }: { listed: ListedChat; reload: () => void }) {
  const { machine, chat, session } = listed;
  const nav = useNavigation();
  const call = useCall();
  const removeSession = useRemoveSession();
  const launchChat = useLaunchChat();
  const [startErrors, setStartErrors] = usePluginState<Record<string, string>>(START_ERRORS, {});
  const [renaming, setRenaming] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState<"rename" | "remove" | "start">();
  const [error, setError] = useState<string>();
  const title = chatTitle(chat, session);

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
    // The session first: its agent should not go on in a folder that is gone. Its conversation stays on the working server.
    if (session) {
      const r = await removeSession({ machine: machine.id, sessionId: session.sessionId });
      if (!r.ok) {
        setBusy(undefined);
        setConfirming(false);
        return setError(`セッションを終了できませんでした：${r.error}`);
      }
    }
    const r = await call({ machine: machine.id, method: "remove", params: { id: chat.id }, summary: "チャットを削除する" });
    setBusy(undefined);
    setConfirming(false);
    if (!r.ok) return setError(r.error);
    reload();
    nav.openPage("chat");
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
  const details = [
    machine.name,
    AGENT_NAMES[chat.agent],
    chat.model,
    chat.effort && `effort ${chat.effort}`,
    `${when(chat.createdAt)} に作成`,
  ].filter(Boolean);

  return (
    <div className="flex h-full min-h-0 flex-col">
      <header className="flex items-start gap-2 border-b border-border px-3 py-2">
        <a href={nav.pageHref("chat")} className="mt-0.5 text-muted-foreground hover:text-foreground md:hidden" aria-label="チャットの一覧">
          <ArrowLeft className="size-4" aria-hidden />
        </a>
        <div className="min-w-0 flex-1">
          {renaming ? (
            <RenameForm initial={chat.title ?? ""} placeholder={title} busy={busy === "rename"} onSubmit={rename} onCancel={() => setRenaming(false)} />
          ) : (
            <h2 className="truncate text-sm font-semibold">{title}</h2>
          )}
          <p className="truncate text-xs text-muted-foreground">{details.join(" · ")}</p>
        </div>
        {!renaming && !confirming && (
          <div className="flex shrink-0 items-center gap-1.5">
            <button type="button" className={BUTTON} onClick={() => setRenaming(true)} disabled={busy !== undefined || !machine.connected}>
              <Pencil className="size-3.5" aria-hidden />
              名前を変える
            </button>
            <button type="button" className={BUTTON} onClick={() => setConfirming(true)} disabled={busy !== undefined || !machine.connected}>
              <Trash2 className="size-3.5" aria-hidden />
              削除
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
      <div className="min-h-0 flex-1">
        {!machine.connected ? (
          <Notice>{machine.name} はオフラインです。つながると、続きから会話できます。</Notice>
        ) : session ? (
          <Transcript
            machine={machine.id}
            sessionId={session.sessionId}
            footer={<MessageInput machine={machine.id} sessionId={session.sessionId} className="mx-auto w-full max-w-3xl px-3 pb-3" />}
          />
        ) : !chat.sessionId ? (
          <Notice>
            <p>このチャットのセッションは、まだ起動していません。</p>
            {startError && <p className="mt-1 text-red-400">{startError}</p>}
            <button type="button" className={`${PRIMARY} mt-3`} onClick={() => void start()} disabled={busy !== undefined}>
              {busy === "start" ? "起動しています…" : "起動する"}
            </button>
          </Notice>
        ) : (
          <Notice>
            <p>このチャットのセッションは、Gasho にもうありません（終了したか、削除されました）。続きから会話することはできません。</p>
            <p className="mt-1">会話の記録は working server に残っています。</p>
            <button type="button" className={`${PRIMARY} mt-3`} onClick={() => nav.openPage("chat", { new: "1" })}>
              新しいチャットを始める
            </button>
          </Notice>
        )}
      </div>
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
