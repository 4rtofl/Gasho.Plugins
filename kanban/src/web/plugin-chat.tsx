// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The board's 「プラグインを作る」 panel: a conversation with Claude Code about a board plugin, in a Gasho session started in
// the working server's board plugins' folder (where AGENTS.md tells how to write one), beside the board. A new plugin
// gets its folder (a copy of the sample, if asked) and the repositories chosen once the first message goes. What is
// written stays till it is sent: that of a new plugin whose folder was made goes on in its conversation. Each
// plugin's last conversation is kept by the daemon part (chats.json) and shows again; one whose Claude Code ended is
// opened again where it was (useResumeSession). While Claude works on the plugins, the panel tells the page (onHold),
// which keeps the board as it was until the work ends. On a phone the panel takes the screen in place of the board.
import { ArrowUp, ChevronLeft, LoaderCircle, Plus, X } from "lucide-react";
import { useContext, useEffect, useRef, useState, type ReactNode } from "react";
import {
  cn,
  MessageInput,
  Transcript,
  useCall,
  useLaunchSession,
  usePluginState,
  useRequest,
  useResumeSession,
  useSendInput,
  useSessionActivity,
  type MachineInfo,
} from "@gasho/plugin-sdk";
import type { PluginProblem, PluginSet } from "../board-code.ts";
import { BOARD_COLUMNS, type BoardColumn } from "../cards.ts";
import { chatSession, fixMessage, IDEAS, leftAfter, newPluginMessage, newPluginProblem, pluginMessage } from "../chat.ts";
import type { Board } from "../types.ts";
import { CardActionsContext } from "./card";
import { Button, DrawCheckbox, Select } from "./ui/parts";

/** A session the panel just started or opened again shows in Gasho's list a little later: it is waited for, not opened again. */
const FRESH_MS = 30_000;
/** A message sent shows as work a moment later (Claude Code's hooks): the board waits that long for it. */
const SEND_WAIT_MS = 20_000;
const PLACEHOLDER = "どのカードを、どの列に置くかを書く";

/**
 * Whether Gasho's screen has the conversation parts (plugin API 1.24): the manifest's api stays at what gasho-daemon
 * runs (1.21), so an older screen may draw the board, which then shows no way to the panel.
 */
export const CHAT_RUNS = [Transcript, MessageInput, useResumeSession].every((part) => typeof part === "function");

/** The plugin the panel shows: a board plugin of a working server, or `plugin: null` for a new one. */
export interface ChatTarget {
  machine: string;
  plugin: string | null;
}

/** What the page asks of the panel: to open a plugin's conversation and send what keeps it from loading. */
export interface ChatRequest {
  n: number;
  machine: string;
  plugin: string;
  problems: PluginProblem[];
}

/** The plugin Claude works on, on which working server. */
export interface ChatHold {
  machine: string;
  plugin: string;
}

/** The cards a reload after Claude's work moved, shown under the conversation on a phone. */
export interface Reloaded extends ChatHold {
  moved: { label: string; from: BoardColumn; to: BoardColumn }[];
}

/** What is written for a new board plugin of a working server. */
interface NewDraft {
  name: string;
  /** The repositories to use it for, by primary checkout. */
  repos: string[];
  sample: boolean;
  text: string;
}
const NEW_DRAFT: NewDraft = { name: "", repos: [], sample: true, text: "" };

/** What is written to a board plugin there is and not sent yet, in the panel's own box. */
interface Draft {
  text: string;
  /** The plugin was just made: Claude has not been told yet what it is for (newPluginMessage). */
  made?: { repos: string[]; sample: boolean };
}

/** `all` with `value` at `key`, or without `key` when there is none. */
function put<T>(all: Record<string, T>, key: string, value: T | undefined): Record<string, T> {
  const { [key]: _, ...others } = all;
  return value === undefined ? others : { ...others, [key]: value };
}

const columnLabel = (id: BoardColumn): string => BOARD_COLUMNS.find((c) => c.id === id)?.label ?? id;

export function PluginChat({
  shown,
  wide,
  machines,
  sources,
  request,
  reloaded,
  onHold,
  onClose,
  onBoard,
}: {
  /** Off: the panel keeps going (the board waits for Claude's work) without showing. */
  shown: boolean;
  wide: boolean;
  /** The working servers whose daemon part runs. */
  machines: MachineInfo[];
  sources: Record<string, { board?: Board; pluginSet?: PluginSet; reload: () => void } | undefined>;
  request: ChatRequest | undefined;
  reloaded: Reloaded | undefined;
  onHold: (hold: ChatHold | undefined) => void;
  onClose: () => void;
  /** On a phone: shows the board in place of the panel. */
  onBoard: () => void;
}) {
  const call = useCall();
  const launch = useLaunchSession();
  const resume = useResumeSession();
  const send = useSendInput();
  const actions = useContext(CardActionsContext);

  const [target, setTarget] = usePluginState<ChatTarget | undefined>("chatTarget", undefined);
  const machine = machines.find((m) => m.id === target?.machine) ?? machines[0];
  const source = machine ? sources[machine.id] : undefined;
  const set = source?.pluginSet;
  const board = source?.board;

  const chats = useRequest<Record<string, string>>(machine ? { machine: machine.id, method: "chats" } : undefined, { staleSeconds: 0 });
  const known = chats.data ?? {};
  // Not chosen yet: the plugin the first watched repository uses, or one there is, or a new one.
  const fallback = Object.values(board?.plugins ?? {}).find((n) => set?.names.includes(n)) ?? set?.names.find((n) => n !== "example") ?? null;
  const plugin = target && machine && target.machine === machine.id ? target.plugin : fallback;
  const names = [...new Set([...(set?.names ?? []), ...Object.keys(known), ...(plugin ? [plugin] : [])])].sort((a, b) => a.localeCompare(b));
  const remembered = plugin ? known[plugin] : undefined;
  const session = chatSession(machine, remembered);

  // Sessions just started or opened again, by id, with when: Gasho lists them a little later.
  const [fresh, setFresh] = usePluginState<Record<string, number>>("freshChats", {});
  // The sessions this panel started or opened again, and whether Gasho has listed each: one never listed is not opened
  // again, as gasho-daemon does not list sessions in the board plugins' folder without its Beta feature.
  const [listed, setListed] = usePluginState<Record<string, boolean>>("listedChats", {});
  const [now, setNow] = useState(Date.now());
  const isFresh = (id: string | undefined) => id !== undefined && now - (fresh[id] ?? 0) < FRESH_MS;
  const waitFor = remembered && !session ? FRESH_MS - (now - (fresh[remembered] ?? 0)) : 0;
  useEffect(() => {
    if (waitFor <= 0) return;
    const t = setTimeout(() => setNow(Date.now()), waitFor);
    return () => clearTimeout(t);
  }, [remembered, waitFor > 0]);
  const markFresh = (id: string) => {
    const at = Date.now();
    setNow(at);
    setFresh((cur) => ({ ...Object.fromEntries(Object.entries(cur).filter(([, t]) => at - t < FRESH_MS)), [id]: at }));
    setListed((cur) => (id in cur ? cur : { ...cur, [id]: false }));
  };
  useEffect(() => {
    if (session && remembered && listed[remembered] === false) setListed((cur) => ({ ...cur, [remembered]: true }));
  }, [session?.sessionId, remembered, remembered && listed[remembered]]);
  const unlisted = remembered !== undefined && !session && waitFor <= 0 && listed[remembered] === false;

  const [busy, setBusy] = useState<string>();
  const [error, setError] = useState<string>();
  const [resumeError, setResumeError] = useState<string>();
  const [warning, setWarning] = useState<string>();

  // The board waits while Claude works on a plugin of this panel: from a message sent (and the folder made for a new
  // plugin) till its session's turn ends.
  const [sending, setSending] = useState<{ plugin: string; sent?: boolean }>();
  const activity = useSessionActivity(machine?.id ?? "", session?.sessionId ?? "");
  const working = (id: string | undefined) => {
    const s = chatSession(machine, id);
    return s !== undefined && (s.status === "busy" || s.status === "waiting");
  };
  const selectedWorks = session !== undefined && (activity.turnStartedAt !== undefined || activity.tool !== undefined || working(remembered));
  const busyPlugin = (plugin && selectedWorks ? plugin : undefined) ?? Object.entries(known).find(([, id]) => working(id))?.[0];
  useEffect(() => {
    if (sending?.sent && busyPlugin === sending.plugin) setSending(undefined);
  }, [busyPlugin, sending]);
  useEffect(() => {
    if (!sending?.sent) return;
    const t = setTimeout(() => setSending(undefined), SEND_WAIT_MS);
    return () => clearTimeout(t);
  }, [sending]);
  const holding = machine && (sending?.plugin ?? busyPlugin);
  useEffect(() => {
    onHold(machine && holding ? { machine: machine.id, plugin: holding } : undefined);
  }, [machine?.id, holding]);
  useEffect(() => () => onHold(undefined), []);

  const remember = async (m: string, name: string, sessionId: string | undefined) => {
    const r = await call({ machine: m, method: "rememberChat", params: { plugin: name, ...(sessionId ? { sessionId } : {}) }, summary: `カンバン用のプラグイン ${name} の会話を覚える` });
    if (!r.ok) setError(r.error);
    chats.reload();
  };

  /** Starts a session in the board plugins' folder, asking first when Claude Code does not trust it yet. */
  const start = async (m: MachineInfo, cwd: string): Promise<string | undefined> => {
    setBusy("セッションを起動しています…");
    let r = await launch({ machine: m.id, cwd });
    if (!r.ok && r.needsTrust) {
      if (!(await actions.askTrust({ path: cwd, warnings: r.trustWarnings ?? [] }))) return undefined;
      r = await launch({ machine: m.id, cwd, trust: true });
    }
    if (!r.ok) {
      setError(r.error);
      return undefined;
    }
    markFresh(r.sessionId);
    return r.sessionId;
  };

  /** Opens the conversation `sessionId` of `name` again, as a new session that goes on with it; its id. */
  const reopen = async (m: MachineInfo, name: string, sessionId: string): Promise<string | undefined> => {
    setBusy("会話を続きから開いています…");
    setResumeError(undefined);
    const r = await resume({ machine: m.id, sessionId });
    if (!r.ok) {
      setResumeError(r.error);
      return undefined;
    }
    if (r.warning) setWarning(r.warning);
    markFresh(r.sessionId);
    await remember(m.id, name, r.sessionId);
    return r.sessionId;
  };

  /** Sends `text` to the session of the conversation of `name`; whether it was sent. */
  const sendTo = async (m: MachineInfo, name: string, sessionId: string, text: string): Promise<boolean> => {
    setBusy("送っています…");
    const r = await send({ machine: m.id, sessionId, text });
    if (!r.ok) {
      setError(r.error);
      return false;
    }
    setSending({ plugin: name, sent: true });
    return true;
  };

  /**
   * Sends to the conversation of `name`: the one going on, the last one opened again when its Claude Code ended, or
   * a new one started in the folder.
   */
  const deliver = async (m: MachineInfo, name: string, text: string): Promise<boolean> => {
    const cwd = sources[m.id]?.pluginSet?.dir;
    if (!cwd) return false;
    setError(undefined);
    setSending({ plugin: name });
    try {
      const kept = await call<Record<string, string>>({ machine: m.id, method: "chats" });
      const last = kept.ok ? kept.data[name] : undefined;
      let sessionId = chatSession(m, last)?.sessionId ?? (last && (isFresh(last) || listed[last] === false) ? last : undefined);
      if (!sessionId && last) sessionId = await reopen(m, name, last);
      if (!sessionId) {
        sessionId = await start(m, cwd);
        if (!sessionId) return false;
        await remember(m.id, name, sessionId);
      }
      return await sendTo(m, name, sessionId, text);
    } finally {
      setBusy(undefined);
      setSending((s) => (s?.sent ? s : undefined));
    }
  };

  // A conversation whose session Gasho lists no more is opened again where it was, once, when it shows.
  const tried = useRef<string>(undefined);
  const gone = shown && machine?.connected && plugin && remembered && !session && waitFor <= 0 && !unlisted ? remembered : undefined;
  useEffect(() => {
    if (!gone || !machine || !plugin || busy !== undefined || tried.current === gone) return;
    tried.current = gone;
    void reopen(machine, plugin, gone).finally(() => setBusy(undefined));
  }, [gone, busy]);
  // The session went on under another id (/clear and the like): the daemon part keeps the one it has now.
  useEffect(() => {
    if (machine && plugin && session && remembered && session.sessionId !== remembered) void remember(machine.id, plugin, session.sessionId);
  }, [session?.sessionId, remembered]);

  // 「Claude に直してもらう」 on the board: that plugin's conversation, with what keeps it from loading. The panel may
  // be drawn for the first time with it.
  const asked = useRef<number>(undefined);
  useEffect(() => {
    if (!request || request.n === asked.current) return;
    asked.current = request.n;
    const m = machines.find((x) => x.id === request.machine);
    if (!m) return;
    setTarget({ machine: m.id, plugin: request.plugin });
    void deliver(m, request.plugin, fixMessage(request.plugin, request.problems));
  }, [request?.n]);

  // What is written, kept while Gasho's page is open: the parts it is written in go when the connection to the working
  // server is lost, and when the panel shows another plugin.
  const [newDrafts, setNewDrafts] = usePluginState<Record<string, NewDraft>>("newPluginDrafts", {});
  const [drafts, setDrafts] = usePluginState<Record<string, Draft>>("chatDrafts", {});
  const draftKey = (m: string, name: string) => `${m}/${name}`;
  const setNewDraft = (m: string, draft: NewDraft) => setNewDrafts((cur) => put(cur, m, draft));
  const setDraft = (m: string, name: string, draft: Draft | undefined) => setDrafts((cur) => put(cur, draftKey(m, name), draft));
  /** Once `sent` was sent: what was typed after it stays, and no longer says what a new plugin is for (`made`). */
  const dropSent = (m: string, name: string, sent: string) =>
    setDrafts((cur) => {
      const text = leftAfter(cur[draftKey(m, name)]?.text ?? "", sent);
      return put(cur, draftKey(m, name), text ? { text } : undefined);
    });
  const draft = machine && plugin ? drafts[draftKey(machine.id, plugin)] : undefined;
  const pick = (value: string) => {
    if (!machine) return;
    setError(undefined);
    setResumeError(undefined);
    setWarning(undefined);
    if (value === "") setTarget({ machine: machine.id, plugin: null });
    else {
      const [m, name] = JSON.parse(value) as [string, string];
      setTarget({ machine: m, plugin: name });
    }
  };
  const newConversation = () => {
    if (!machine || !plugin) return;
    tried.current = undefined;
    setResumeError(undefined);
    setWarning(undefined);
    void remember(machine.id, plugin, undefined);
  };
  const sendDraft = async () => {
    if (!machine || !plugin || !draft?.text.trim()) return;
    const { text: asked, made } = draft;
    const message = made ? newPluginMessage(plugin, made.repos, made.sample, asked) : pluginMessage(plugin, asked);
    if (await deliver(machine, plugin, message)) dropSent(machine.id, plugin, asked);
  };
  /** Makes a new board plugin and uses it for the repositories chosen; then its conversation is what sends the request. */
  const create = async (m: MachineInfo, { name, repos, sample, text: asked }: NewDraft) => {
    const cwd = set?.dir;
    if (!cwd || !board) return;
    setError(undefined);
    // The board waits from now: the new folder, and the plugin chosen for the repositories, show once the work ends.
    setSending({ plugin: name });
    try {
      setBusy(`${name} を作っています…`);
      const made = await call({ machine: m.id, method: "createPlugin", params: { name, sample }, summary: `カンバン用のプラグイン ${name} を作る` });
      if (!made.ok) {
        setError(made.error);
        return;
      }
      const used = board.repos.filter((r) => repos.includes(r.primary.path));
      const repoNames = used.map((r) => r.repo);
      // The name is taken from now on, so what was written cannot be sent from 「新しく作る」 again: it goes on in the
      // plugin's conversation as it is now, read from the state, as more may be typed since `asked`.
      let written = asked;
      setNewDrafts((cur) => {
        written = cur[m.id]?.text ?? asked;
        return put(cur, m.id, undefined);
      });
      setDraft(m.id, name, { text: written, made: { repos: repoNames, sample } });
      setTarget({ machine: m.id, plugin: name });
      if (used.length > 0) {
        const plugins = { ...(board.plugins ?? {}), ...Object.fromEntries(used.map((r) => [r.primary.path, name])) };
        const w = await call({ machine: m.id, method: "watch", params: { paths: board.watched, plugins }, summary: `${used.length} 個の repo で、カンバン用のプラグイン ${name} を使う` });
        if (!w.ok) setError(w.error);
        source?.reload();
      }
      const sessionId = await start(m, cwd);
      if (!sessionId) return;
      await remember(m.id, name, sessionId);
      if (await sendTo(m, name, sessionId, newPluginMessage(name, repoNames, sample, asked))) dropSent(m.id, name, asked);
    } finally {
      setBusy(undefined);
      setSending((s) => (s?.sent ? s : undefined));
    }
  };

  const usedBy = plugin && board ? board.repos.filter((m) => board.plugins?.[m.primary.path] === plugin).map((m) => m.repo) : [];
  const holdHere = holding !== undefined && holding === plugin;
  const movedHere = !wide && reloaded && reloaded.machine === machine?.id && reloaded.plugin === plugin ? reloaded : undefined;
  const severalMachines = machines.length > 1;
  // Without a session to show: why, or what is going on.
  const note =
    unlisted && busy === undefined ? (
      <Note>
        このセッションは Gasho の一覧に出ていないので、会話を出せません。Beta 機能「カンバン用のプラグインを Claude と話しながら作る」を On にすると出ます（gasho-daemon 1.57.0 から）。
      </Note>
    ) : busy !== undefined || (remembered && (waitFor > 0 || !resumeError)) ? (
      <Note busy>{busy ?? (waitFor > 0 ? "セッションを待っています…" : "会話を続きから開いています…")}</Note>
    ) : undefined;
  // The panel's own box: before the conversation has a session, and with one till what was written in it is sent, as
  // MessageInput takes no text from here.
  const composer =
    machine && plugin && (draft || (!session && !note && !resumeError)) ? (
      <Composer
        value={draft?.text ?? ""}
        onChange={(text) => setDraft(machine.id, plugin, text || draft?.made ? { ...draft, text } : undefined)}
        onSend={() => void sendDraft()}
        disabled={!set?.dir}
        busy={busy !== undefined}
        wide={wide}
      />
    ) : undefined;

  return (
    <aside
      aria-label="プラグインを作る"
      hidden={!shown}
      className={cn(
        "flex min-h-0 flex-col bg-background",
        wide ? "h-full w-[400px] shrink-0 border-l border-border" : "fixed inset-0 z-[80]",
        !shown && "hidden",
      )}
    >
      <div className="flex shrink-0 flex-col gap-2.5 border-b border-border px-4 pt-3.5 pb-3">
        <div className="flex items-center gap-2">
          {!wide && (
            <button type="button" onClick={onBoard} className="-ml-1 inline-flex h-9 cursor-pointer items-center gap-0.5 pr-1 text-sm text-neutral-300 hover:text-foreground">
              <ChevronLeft className="size-4" aria-hidden />
              ボード
            </button>
          )}
          <h2 className="text-[15px] font-semibold text-foreground">プラグインを作る</h2>
          <div className="ml-auto flex items-center gap-1">
            {plugin && remembered && (
              <Button size="sm" onClick={newConversation} disabled={busy !== undefined}>
                新しい会話
              </Button>
            )}
            {wide && (
              <button type="button" aria-label="閉じる" onClick={onClose} className="grid size-8 cursor-pointer place-items-center rounded-lg text-muted-foreground hover:bg-surface-hover hover:text-foreground">
                <X className="size-4" />
              </button>
            )}
          </div>
        </div>
        <div className="flex items-end gap-2">
          <label className="flex min-w-0 flex-1 flex-col gap-1 text-[11px] text-muted-foreground">
            プラグイン
            <Select
              value={plugin && machine ? JSON.stringify([machine.id, plugin]) : ""}
              onChange={(e) => pick(e.target.value)}
              className="h-8 rounded-lg border border-border bg-surface text-[13px] text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring/50"
            >
              {machines.flatMap((m) => {
                const list = m.id === machine?.id ? names : (sources[m.id]?.pluginSet?.names ?? []);
                return list.map((n) => (
                  <option key={`${m.id}/${n}`} value={JSON.stringify([m.id, n])}>
                    {severalMachines ? `${m.name} · ${n}` : n}
                  </option>
                ));
              })}
              <option value="">新しく作る</option>
            </Select>
          </label>
          <Button size="sm" leftIcon={<Plus />} onClick={() => pick("")} disabled={!machine}>
            新しく作る
          </Button>
        </div>
        {plugin && <p className="text-xs text-muted-foreground">使っている repo：{usedBy.length > 0 ? usedBy.join("・") : "なし"}</p>}
      </div>

      {error && (
        <p role="alert" className="shrink-0 border-b border-border px-4 py-2 text-xs break-words text-red-400">
          {error}
        </p>
      )}
      {warning && <p className="shrink-0 border-b border-border px-4 py-2 text-xs text-muted-foreground">{warning}</p>}

      <div className="flex min-h-0 flex-1 flex-col">
        {!machine ? (
          <Note>カンバンの daemon の部分が動く working server がつながると、プラグインを作れます。</Note>
        ) : plugin === null ? (
          <NewPlugin
            key={machine.id}
            machine={machine}
            machines={machines}
            onMachine={(id) => setTarget({ machine: id, plugin: null })}
            set={set}
            board={board}
            taken={names}
            busy={busy}
            wide={wide}
            draft={newDrafts[machine.id] ?? NEW_DRAFT}
            onDraft={(d) => setNewDraft(machine.id, d)}
            onCreate={(d) => void create(machine, d)}
          />
        ) : !machine.connected ? (
          <Note>{machine.name} はオフラインです。つながると、続きから会話できます。</Note>
        ) : session ? (
          <Transcript
            machine={machine.id}
            sessionId={session.sessionId}
            footer={
              <div className="flex flex-col gap-2 px-3 pb-3">
                {holdHere && <WorkingNote />}
                {movedHere && <MovedCards moved={movedHere.moved} onBoard={onBoard} />}
                {composer ?? (
                  <MessageInput
                    machine={machine.id}
                    sessionId={session.sessionId}
                    placeholder={PLACEHOLDER}
                    onSent={(r) => {
                      if (r.ok) setSending({ plugin, sent: true });
                    }}
                  />
                )}
              </div>
            }
          />
        ) : (
          <>
            <div className={cn("min-h-0 flex-1 overflow-y-auto", !note && "p-4")}>
              {note ??
                (resumeError ? (
                  <div className="space-y-2 text-sm">
                    <p className="text-muted-foreground">前の会話を、続きから開けませんでした。</p>
                    <p role="alert" className="text-xs break-words text-red-400">
                      {resumeError}
                    </p>
                    <div className="flex flex-wrap gap-2 pt-1">
                      <Button size="sm" variant="primary" onClick={() => remembered && void reopen(machine, plugin, remembered).finally(() => setBusy(undefined))}>
                        もう一度開く
                      </Button>
                      <Button size="sm" onClick={newConversation}>
                        新しい会話
                      </Button>
                    </div>
                  </div>
                ) : (
                  <p className="text-sm leading-relaxed text-muted-foreground">
                    {plugin} の列の決め方や、カードに出すものを頼めます。Claude Code は置き場の {plugin}/ を書き換え、作業が終わるとボードを描き直します。
                  </p>
                ))}
            </div>
            {composer && <div className="shrink-0 p-3">{composer}</div>}
          </>
        )}
      </div>
    </aside>
  );
}

/** Says the board waits for Claude's work (design: 「作業が終わったら、ボードを描き直します」). */
function WorkingNote() {
  return (
    <div role="status" className="flex items-center gap-2 rounded-xl border border-border bg-surface px-3 py-2 text-xs text-neutral-300">
      <span className="size-1.5 shrink-0 rounded-full bg-blue-400 motion-safe:animate-pulse" />
      作業が終わったら、ボードを描き直します
    </div>
  );
}

/** The cards the reload after Claude's work moved, and the way to the board, for a phone. */
function MovedCards({ moved, onBoard }: { moved: Reloaded["moved"]; onBoard: () => void }) {
  return (
    <div role="status" className="flex flex-col gap-2.5 rounded-xl border border-border bg-surface p-3">
      <span className="flex items-center gap-2 text-sm text-foreground">
        <span className="size-2 rounded-full bg-blue-400" />
        列が変わったカード {moved.length} 枚
      </span>
      {moved.length > 0 && (
        <ul className="space-y-0.5 text-[13px] leading-relaxed text-neutral-300">
          {moved.map((m, i) => (
            <li key={i} className="truncate">
              {m.label} → {columnLabel(m.to)}
            </li>
          ))}
        </ul>
      )}
      <Button className="h-11 border-blue-400 text-foreground" onClick={onBoard}>
        ボードで見る
      </Button>
    </div>
  );
}

function Note({ children, busy = false }: { children: ReactNode; busy?: boolean }) {
  return (
    <div role="status" className="flex items-center gap-2 p-4 text-sm text-muted-foreground">
      {busy && <LoaderCircle className="size-4 shrink-0 motion-safe:animate-spin" />}
      {children}
    </div>
  );
}

/** The box for a message in place of MessageInput, which needs a session and shows no text of the panel's. */
function Composer({
  value,
  onChange,
  onSend,
  disabled,
  busy,
  wide,
  hint,
}: {
  value: string;
  onChange: (text: string) => void;
  onSend: () => void;
  disabled?: boolean;
  busy: boolean;
  wide: boolean;
  hint?: string;
}) {
  const off = disabled || busy || !value.trim();
  return (
    <form
      className="flex flex-col gap-2 rounded-2xl border border-border bg-surface p-2.5"
      onSubmit={(e) => {
        e.preventDefault();
        if (!off) onSend();
      }}
    >
      <textarea
        aria-label="頼むこと"
        rows={wide ? 3 : 2}
        value={value}
        placeholder={PLACEHOLDER}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
            e.preventDefault();
            if (!off) onSend();
          }
        }}
        className="resize-none border-0 bg-transparent text-[13px] leading-relaxed text-foreground outline-none placeholder:text-muted-foreground"
      />
      <div className="flex items-center gap-2">
        {hint && <span className="min-w-0 flex-1 text-xs text-muted-foreground">{hint}</span>}
        <button
          type="submit"
          aria-label="送る"
          disabled={off}
          className={cn(
            "ml-auto grid shrink-0 cursor-pointer place-items-center rounded-full bg-foreground text-background transition-opacity disabled:cursor-not-allowed disabled:opacity-40",
            wide ? "size-8" : "size-11",
          )}
        >
          {busy ? <LoaderCircle className="size-4 motion-safe:animate-spin" /> : <ArrowUp className="size-4" />}
        </button>
      </div>
    </form>
  );
}

/** 「新しく作る」: the new plugin's name, the repositories that use it, whether it starts from the sample, and the first request. */
function NewPlugin({
  machine,
  machines,
  onMachine,
  set,
  board,
  taken,
  busy,
  wide,
  draft,
  onDraft,
  onCreate,
}: {
  machine: MachineInfo;
  machines: MachineInfo[];
  onMachine: (id: string) => void;
  set: PluginSet | undefined;
  board: Board | undefined;
  taken: string[];
  busy: string | undefined;
  wide: boolean;
  draft: NewDraft;
  onDraft: (draft: NewDraft) => void;
  onCreate: (draft: NewDraft) => void;
}) {
  const { name, repos, sample, text } = draft;
  const change = (part: Partial<NewDraft>) => onDraft({ ...draft, ...part });
  const [tried, setTried] = useState(false);
  const problem = newPluginProblem(name.trim(), taken);
  const watched = board?.repos ?? [];
  const using = watched.filter((m) => repos.includes(m.primary.path)).map((m) => m.repo.split("/").pop());
  const hint = name.trim() && !problem ? `送ると ${name.trim()} を作り${using.length > 0 ? `、${using.join("・")} で使います` : "ます"}` : undefined;
  const create = () => {
    setTried(true);
    if (!problem) onCreate({ ...draft, name: name.trim() });
  };
  return (
    <>
      <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto p-4">
        <section className="flex flex-col gap-3 rounded-xl border border-border bg-surface p-3.5">
          <h3 className="text-[13px] font-medium text-foreground">新しいプラグイン</h3>
          {machines.length > 1 && (
            <label className="flex flex-col gap-1.5 text-xs text-muted-foreground">
              working server
              <Select
                value={machine.id}
                onChange={(e) => onMachine(e.target.value)}
                className="h-8 rounded-lg border border-border bg-background text-[13px] text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring/50"
              >
                {machines.map((m) => (
                  <option key={m.id} value={m.id}>
                    {m.name}
                  </option>
                ))}
              </Select>
            </label>
          )}
          <label className="flex flex-col gap-1.5 text-xs text-muted-foreground">
            名前
            <input
              value={name}
              onChange={(e) => change({ name: e.target.value })}
              spellCheck={false}
              autoComplete="off"
              aria-invalid={tried && problem !== undefined}
              className={cn(
                "h-[34px] rounded-lg border bg-background px-2.5 font-mono text-[13px] text-foreground outline-none focus-visible:border-blue-400",
                tried && problem ? "border-red-500/60" : "border-border",
              )}
            />
            {tried && problem && <span className="text-red-400">{problem}</span>}
          </label>
          <fieldset className="flex flex-col gap-2">
            <legend className="mb-1 text-xs text-muted-foreground">使う repo</legend>
            {watched.length === 0 ? (
              <p className="text-xs text-muted-foreground">表示しているリポジトリがありません。「表示するリポジトリ」で選ぶと、ここで選べます。</p>
            ) : (
              watched.map((m) => {
                const now = board?.plugins?.[m.primary.path];
                return (
                  <div key={m.primary.path} className="flex items-center gap-2">
                    <DrawCheckbox
                      className="min-w-0 flex-1"
                      checked={repos.includes(m.primary.path)}
                      onChange={(on) => change({ repos: on ? [...repos, m.primary.path] : repos.filter((p) => p !== m.primary.path) })}
                      label={m.repo}
                    />
                    <span className="shrink-0 text-[11px] text-neutral-500">{now ? `今は ${now}` : "プラグインなし"}</span>
                  </div>
                );
              })
            )}
          </fieldset>
          <DrawCheckbox checked={sample} onChange={(on) => change({ sample: on })} label="見本（example）を写して始める" />
        </section>
        <div className="flex flex-col gap-2">
          <span className="text-xs text-muted-foreground">はじめに頼むこと</span>
          {IDEAS.map((idea) => (
            <button
              key={idea}
              type="button"
              onClick={() => change({ text: idea })}
              className="w-full cursor-pointer rounded-xl border border-border bg-surface px-3 py-2.5 text-left text-[13px] leading-snug text-neutral-200 transition-colors hover:border-border-hover"
            >
              {idea}
            </button>
          ))}
        </div>
      </div>
      {busy !== undefined && <Note busy>{busy}</Note>}
      <div className="shrink-0 p-3">
        <Composer value={text} onChange={(t) => change({ text: t })} onSend={create} disabled={!set?.dir || !board} busy={busy !== undefined} wide={wide} hint={hint} />
      </div>
    </>
  );
}
