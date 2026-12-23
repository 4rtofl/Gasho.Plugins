// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The cards of the kanban and the menu that opens from them (moved here from views/kanban.tsx of
// 4rtofl/Gasho.Legacy#8). A card shows why its board plugin put it in its column. Pressing a card opens its menu: the
// instructions its board plugin gave, to send to its Gasho session (started in its worktree when it has none), its
// Gasho sessions to open, or one to start there and open, and its pull request on GitHub. The pull request opens from
// the menu only, so a press meant for the menu does not leave for GitHub. The menu also puts the card in "Blocked",
// with a note of whom it waits for, and takes it out again; a Blocked card shows the note and how long it has waited.
import { ExternalLink, FolderGit2, GitBranch, GitMerge, GitPullRequest, GitPullRequestClosed, GitPullRequestDraft, Hand, Hourglass, Moon, Plus, Send, Server, Undo2, Zap, type LucideIcon } from "lucide-react";
import { Dialog, DropdownMenu } from "radix-ui";
import { createContext, useContext, useRef, useState, type ReactElement, type ReactNode } from "react";
import { cn, relativeTime, useCall, useLaunchSession, useNavigation, useSendInput, type MachineInfo, type SessionInfo } from "@gasho/plugin-sdk";
import { blockTarget, BOARD_COLUMNS, type BoardColumn, type CardAction, type KanbanCard, type PlacedCard } from "../cards.ts";
import { BLOCKED_NOTE_MAX, type BlockedRecord, type BlockTarget } from "../types.ts";
import { Button, PortalScope, Skeleton, StatusDot, sessionLabel } from "./ui/parts";
import { DIALOG_OVERLAY, DIALOG_PANEL, MENU, MENU_ITEM } from "./ui/styles";

/** Where the cards come from, on each card only when it is not obvious. */
export interface Where {
  machines: boolean;
  repos: boolean;
}

/** What a card's menu is doing or did, shown at the bottom of the page. */
export interface Notice {
  text: string;
  tone?: "danger";
  /** Still going: the notice stays until it is done. */
  busy?: boolean;
  /** The session it went to, to open from the notice. */
  session?: { machine: string; sessionId: string };
}

/**
 * What the cards ask of the page: to show a notice, to ask the person whether Claude Code may trust a folder or whom a
 * card waits for, and to count the sessions being started.
 */
export interface CardActions {
  notify: (n: Notice | undefined) => void;
  /** Takes `n` off, unless another notice has come since (another card's session to open, say). */
  dismiss: (n: Notice) => void;
  /** Asks the working server `machine` for its board again, once a card's menu changed it (Blocked). */
  reload: (machine: string) => void;
  askTrust: (q: { path: string; warnings: string[] }) => Promise<boolean>;
  /** Opens the BlockDialog for a card: in the page, as a card is drawn anew once it goes to another column. */
  askBlock: (row: PlacedCard) => void;
  /** Counts a session being started, its folder's question included, until the function it returns is called. */
  begin: () => () => void;
  /** How many sessions the cards are starting now. */
  starting: () => number;
}

export const CardActionsContext = createContext<CardActions>({
  notify: () => undefined,
  dismiss: () => undefined,
  reload: () => undefined,
  askTrust: async () => false,
  askBlock: () => undefined,
  begin: () => () => undefined,
  starting: () => 0,
});

/** The pull request's state, as an icon in GitHub's colors: none yet, open, draft, merged or closed. */
function prLook(card: KanbanCard): { Icon: LucideIcon; className: string; label: string } {
  if (!card.pr) return { Icon: GitBranch, className: "text-neutral-500", label: "PR なし" };
  if (card.pr.state === "merged") return { Icon: GitMerge, className: "text-violet-400", label: "マージ済み" };
  if (card.pr.state === "closed") return { Icon: GitPullRequestClosed, className: "text-red-400", label: "クローズ済み" };
  if (card.pr.draft) return { Icon: GitPullRequestDraft, className: "text-neutral-400", label: "Draft" };
  return { Icon: GitPullRequest, className: "text-emerald-400", label: "開いている PR" };
}

/** The pull request's state as an icon, named when the pointer rests on it. */
function PrIcon({ card, className }: { card: KanbanCard; className?: string }) {
  const look = prLook(card);
  return (
    <span title={look.label} className={cn("inline-flex shrink-0", className)}>
      <look.Icon className={cn("size-3.5", look.className)} aria-label={look.label} />
    </span>
  );
}

/** How the worktree's HEAD is detached, in a few words, and why. */
function detachedLook(card: KanbanCard): { text: string; detail: string } | undefined {
  if (!card.detached) return undefined;
  if (card.rebasing) return { text: "rebase 中", detail: `${card.branch ?? "ブランチ"} の rebase が止まっている（HEAD が detached）` };
  return { text: "detached", detail: "HEAD が detached（ブランチに乗っていない）" };
}

/** What a Claude Code session started outside Gasho is doing; Gasho's own show with their names instead. */
const AGENT: Record<"busy" | "waiting" | "idle", { Icon: LucideIcon; text: string }> = {
  busy: { Icon: Zap, text: "Claude Code 作業中" },
  waiting: { Icon: Hand, text: "Claude Code 答え待ち" },
  idle: { Icon: Moon, text: "Claude Code 指示待ち" },
};

/** What a Blocked card waits for, as the person wrote it. */
const blockedNote = (b: BlockedRecord): string => b.note || "一言なし";
/** When a card was put in "Blocked", in full: shown when the pointer rests on how long ago. */
const blockedSince = (b: BlockedRecord): string => `${new Date(b.at).toLocaleString("ja-JP")} に Blocked にした`;

/** The column a card was in before the board plugins were read again after Claude's work ("自分の番から"). */
const fromText = (from: BoardColumn): string => `${BOARD_COLUMNS.find((c) => c.id === from)?.label ?? from}から`;
/** The frame of a card the board plugins read again after Claude's work moved. */
const MOVED = "border-blue-400 shadow-[0_0_0_3px_rgba(96,165,250,0.13)] dark:border-blue-400";

/**
 * One line: the pull request's state, the name and the age (on a Blocked card, how long it has waited). Pressing it
 * opens the card's menu. `from`: the column it was in before the board plugins were read again.
 */
export function CompactCard({ row, now, where, from }: { row: PlacedCard; now: number; where: Where; from?: BoardColumn | undefined }) {
  const { machine, card } = row;
  const updated = card.updatedAt ? Date.parse(card.updatedAt) : undefined;
  const tip = [
    where.machines && machine.name,
    where.repos && card.repo,
    card.title,
    card.blocked && `Blocked：${blockedNote(card.blocked)}（${relativeTime(card.blocked.at, now)}）`,
    card.reason?.text,
    from && fromText(from),
    detachedLook(card)?.detail,
    ...(card.marks ?? []).map((m) => m.detail ?? m.text),
  ]
    .filter(Boolean)
    .join("\n");
  return (
    <CardMenu row={row}>
      <button
        type="button"
        title={tip}
        className={cn(
          "flex w-full min-w-0 cursor-pointer items-center gap-2 rounded-lg border border-black/[0.06] bg-black/[0.015] px-2.5 py-1.5 text-left text-xs text-neutral-800 transition-colors outline-none hover:border-black/[0.12] focus-visible:ring-2 focus-visible:ring-ring/50 data-[state=open]:border-border-hover dark:border-white/[0.06] dark:bg-white/[0.02] dark:text-neutral-200 dark:hover:border-white/[0.12] dark:hover:bg-white/[0.035]",
          from && MOVED,
        )}
      >
        <PrIcon card={card} />
        <span className="min-w-0 flex-1 truncate">{card.label}</span>
        {from && <span className="shrink-0 text-[10px] text-blue-400">{fromText(from)}</span>}
        {card.marks
          ?.filter((m) => m.active)
          .map((m, i) => (
            <span key={i} className={cn(MARK, MARK_ACTIVE, "h-4 px-1.5 text-[10px]")}>
              {m.text}
            </span>
          ))}
        {card.sessions.some((s) => s.status === "busy" || s.status === "waiting") && (
          <StatusDot status={card.sessions.some((s) => s.status === "waiting") ? "waiting" : "busy"} />
        )}
        {card.blocked ? (
          <span className="inline-flex shrink-0 items-center gap-1 text-[11px] text-rose-700 tabular-nums dark:text-rose-300">
            <Hourglass className="size-3" />
            {relativeTime(card.blocked.at, now)}
          </span>
        ) : (
          updated !== undefined && <span className="shrink-0 text-[11px] text-neutral-500 tabular-nums">{relativeTime(updated, now)}</span>
        )}
      </button>
    </CardMenu>
  );
}

/**
 * The full card. Pressing it anywhere but its session buttons opens the card's menu: a button covers the card under
 * its content, and only the session buttons of the content take the pointer. `from`: the column it was in before the
 * board plugins were read again after Claude's work.
 */
export function Card({ row, now, where, from }: { row: PlacedCard; now: number; where: Where; from?: BoardColumn | undefined }) {
  const { machine, card } = row;
  const nav = useNavigation();
  const updated = card.updatedAt ? Date.parse(card.updatedAt) : undefined;
  const managed = card.sessions.flatMap((s) => {
    const info = s.managed ? machine.sessions.find((x) => x.sessionId === s.sessionId) : undefined;
    return info ? [{ s, info }] : [];
  });
  return (
    <article
      className={cn(
        "relative flex min-w-0 flex-col rounded-xl border border-black/[0.06] bg-black/[0.015] transition-colors hover:border-black/[0.12] dark:border-white/[0.06] dark:bg-white/[0.02] dark:hover:border-white/[0.12] dark:hover:bg-white/[0.035]",
        from && MOVED,
      )}
    >
      <CardMenu row={row}>
        <button
          type="button"
          aria-label={`${card.label} のメニュー`}
          className="absolute inset-0 cursor-pointer rounded-xl outline-none focus-visible:ring-2 focus-visible:ring-ring/50 data-[state=open]:ring-1 data-[state=open]:ring-border-hover"
        />
      </CardMenu>
      <div className="pointer-events-none relative flex flex-col gap-2 p-3">
        <div className="flex items-baseline gap-2">
          <PrIcon card={card} className="self-center" />
          <span className="min-w-0 flex-1 truncate text-[13px] font-medium text-neutral-900 dark:text-neutral-100" title={card.path ?? card.branch}>
            {card.label}
          </span>
          {updated !== undefined && (
            <span className="shrink-0 text-[11px] text-neutral-500 tabular-nums" title="PR の最終更新">
              {relativeTime(updated, now)}
            </span>
          )}
        </div>
        {card.pr ? (
          <p className="-mt-1 line-clamp-2 text-xs break-words text-neutral-600 dark:text-neutral-400">{card.title}</p>
        ) : (
          <p className="-mt-1 truncate font-mono text-[11px] text-neutral-500">{card.title}</p>
        )}
        {card.blocked && (
          <p className="-mt-1 flex items-start gap-1.5 text-[11px] text-rose-700 dark:text-rose-300">
            <Hourglass className="mt-px size-3 shrink-0" aria-label="Blocked" />
            <span className={cn("line-clamp-2 min-w-0 flex-1 break-words", !card.blocked.note && "text-neutral-500")}>{blockedNote(card.blocked)}</span>
            <span className="shrink-0 text-neutral-500 tabular-nums" title={blockedSince(card.blocked)}>
              {relativeTime(card.blocked.at, now)}
            </span>
          </p>
        )}
        {(card.reason || from) && (
          <p className="-mt-1 flex min-w-0 items-baseline gap-2 text-[11px]">
            {card.reason && <span className={cn("min-w-0 truncate", reasonTone(card))}>{card.reason.text}</span>}
            {from && <span className="shrink-0 text-blue-400">{fromText(from)}</span>}
          </p>
        )}
        <Chips machine={machine} card={card} where={where}>
          {managed.map(({ s, info }) => (
            <button
              key={s.sessionId}
              type="button"
              onClick={() => nav.openSession(machine.id, s.sessionId)}
              className={cn(CHIP, "pointer-events-auto max-w-full cursor-pointer text-neutral-700 hover:bg-black/[0.08] dark:text-neutral-300 dark:hover:bg-white/[0.1]")}
              title="このセッションを開く"
            >
              <StatusDot status={s.status} />
              <span className="truncate">{sessionLabel(info)}</span>
            </button>
          ))}
        </Chips>
      </div>
    </article>
  );
}

/** A reason in the muted color of the card's details; one the board plugin failed to give in amber. */
const reasonTone = (card: KanbanCard): string => (card.reason?.error ? "text-amber-700 dark:text-amber-300" : "text-neutral-500");

const CHIP = "inline-flex h-5 items-center gap-1 rounded-full bg-black/[0.05] px-2 text-[11px] whitespace-nowrap text-neutral-600 dark:bg-white/[0.06] dark:text-neutral-400";
/** A mark the board plugin put on the card; an active one (a deploy going on) in amber. */
const MARK = "inline-flex h-5 max-w-full shrink-0 items-center rounded-full px-2 text-[11px] font-medium whitespace-nowrap ring-1 ring-inset ring-sky-500/30 text-sky-700 dark:text-sky-300";
const MARK_ACTIVE = "bg-amber-500/15 ring-amber-500/30 text-amber-800 dark:text-amber-300";

function Chips({ machine, card, where, children }: { machine: MachineInfo; card: KanbanCard; where: Where; children: ReactNode }) {
  const pr = card.pr && card.label !== `PR #${card.pr.number}` ? card.pr : undefined;
  // Sessions Gasho did not start, once per state.
  const others = [...new Set(card.sessions.filter((s) => !s.managed && s.status !== "unknown").map((s) => s.status as keyof typeof AGENT))];
  const detached = detachedLook(card);
  const any = where.machines || where.repos || pr || card.issue !== undefined || !card.path || detached || (card.marks?.length ?? 0) > 0 || others.length > 0 || card.sessions.some((s) => s.managed);
  if (!any) return null;
  return (
    <div className="flex flex-wrap items-center gap-1">
      {where.machines && (
        <span className={CHIP}>
          <Server className="size-3" />
          {machine.name}
        </span>
      )}
      {where.repos && (
        <span className={CHIP}>
          <FolderGit2 className="size-3" />
          {card.repo.split("/").pop()}
        </span>
      )}
      {pr && <span className={CHIP}>PR #{pr.number}</span>}
      {card.issue !== undefined && <span className={CHIP}>Issue #{card.issue}</span>}
      {!card.path && <span className={cn(CHIP, "bg-transparent ring-1 ring-black/[0.1] ring-inset dark:bg-transparent dark:ring-white/[0.1]")}>worktree なし</span>}
      {detached && (
        <span className={cn(CHIP, "bg-transparent ring-1 ring-black/[0.1] ring-inset dark:bg-transparent dark:ring-white/[0.1]")}>{detached.text}</span>
      )}
      {card.marks?.map((m, i) => (
        <span key={`mark-${i}`} className={cn(MARK, m.active && MARK_ACTIVE)} title={m.detail}>
          <span className="truncate">{m.text}</span>
        </span>
      ))}
      {others.map((status) => {
        const a = AGENT[status];
        return (
          <span key={status} className={CHIP}>
            <a.Icon className={cn("size-3", status === "waiting" && "text-amber-400", status === "busy" && "text-emerald-400")} />
            {a.text}
          </span>
        );
      })}
      {children}
    </div>
  );
}

export function CardSkeleton() {
  return (
    <div className="space-y-2.5 rounded-xl border border-black/[0.06] p-3 dark:border-white/[0.06]">
      <Skeleton className="h-3.5 w-2/3" />
      <Skeleton className="h-3 w-full" />
      <Skeleton className="h-3 w-1/2" />
    </div>
  );
}

/** How a session started from Gasho was last used: its latest activity, or for one with no conversation, its start. */
const lastUsed = (s: SessionInfo): number => s.lastActivityAt ?? s.startedAt ?? 0;

/** The sessions Gasho started in a card's worktree, the one used last first. Only these open in Gasho. */
function gashoSessions({ machine, card }: PlacedCard): SessionInfo[] {
  const ids = new Set(card.sessions.filter((s) => s.managed).map((s) => s.sessionId));
  return machine.sessions.filter((s) => ids.has(s.sessionId)).sort((a, b) => lastUsed(b) - lastUsed(a));
}

/** A card's worktree on its working server. */
const worktreeKey = ({ machine, card }: PlacedCard): string => `${machine.id}\n${card.path}`;
/** The sessions being started, by worktree: kept here rather than in a card, which is drawn anew in another column. */
const launches = new Map<string, Promise<string | undefined>>();
/** The last instruction being sent, by worktree. */
const sends = new Map<string, Promise<void>>();

/**
 * Starts a session in a card's worktree; its id, or undefined (with the reason noticed) when it did not start. Asked
 * again before that one has started, it gives that one.
 */
function startSession(row: PlacedCard, launch: ReturnType<typeof useLaunchSession>, actions: CardActions): Promise<string | undefined> {
  const key = worktreeKey(row);
  const under = launches.get(key);
  if (under) return under;
  const started = launchIn(row, launch, actions).finally(() => launches.delete(key));
  launches.set(key, started);
  return started;
}

/** When Claude Code asks whether to trust the folder, the person is asked first, as in a terminal. */
async function launchIn({ machine, card }: PlacedCard, launch: ReturnType<typeof useLaunchSession>, actions: CardActions): Promise<string | undefined> {
  const cwd = card.path;
  if (!cwd) return undefined;
  const end = actions.begin();
  try {
    const starting: Notice = { text: `${card.label} でセッションを起動しています…`, busy: true };
    actions.notify(starting);
    let r = await launch({ machine: machine.id, cwd });
    if (!r.ok && r.needsTrust) {
      actions.dismiss(starting);
      if (!(await actions.askTrust({ path: cwd, warnings: r.trustWarnings ?? [] }))) return undefined;
      actions.notify(starting);
      r = await launch({ machine: machine.id, cwd, trust: true });
    }
    if (r.ok) return r.sessionId;
    actions.notify({ text: r.error, tone: "danger" });
    return undefined;
  } finally {
    end();
  }
}

/**
 * Sends an instruction of the board plugin to the Gasho session used last in a card's worktree, or to one started there
 * when it has none, once the instruction chosen before it there has been sent. The board stays where it is: the notice
 * opens the session.
 */
async function sendAction(
  row: PlacedCard,
  action: CardAction,
  launch: ReturnType<typeof useLaunchSession>,
  send: ReturnType<typeof useSendInput>,
  actions: CardActions,
): Promise<void> {
  const { machine, card } = row;
  const key = worktreeKey(row);
  const session = gashoSessions(row)[0]?.sessionId ?? startSession(row, launch, actions);
  const before = sends.get(key);
  const sending = (async () => {
    const sessionId = await session;
    await before?.catch(() => undefined);
    if (!sessionId) return;
    actions.notify({ text: `${card.label} に「${action.label}」を送っています…`, busy: true });
    const r = await send({ machine: machine.id, sessionId, text: action.text });
    actions.notify(r.ok ? { text: `${card.label} に「${action.label}」を送りました。`, session: { machine: machine.id, sessionId } } : { text: r.error, tone: "danger" });
  })();
  sends.set(key, sending);
  try {
    await sending;
  } finally {
    if (sends.get(key) === sending) sends.delete(key);
  }
}

/**
 * Puts a card in "Blocked" (`note`: whom it waits for), or takes it out (`note` undefined), on its working server; true
 * once done. The board is asked for again, so that the card moves at once; the other browsers see it at their next ask.
 */
async function setBlocked(row: PlacedCard, target: BlockTarget, note: string | undefined, call: ReturnType<typeof useCall>, actions: CardActions): Promise<boolean> {
  const { machine, card } = row;
  const r =
    note === undefined
      ? await call({ machine: machine.id, method: "unblock", params: { ...target }, summary: `${card.label} の Blocked を外す` })
      : await call({ machine: machine.id, method: "block", params: { ...target, note }, summary: `${card.label} を Blocked にする` });
  if (!r.ok) {
    actions.notify({ text: r.error, tone: "danger" });
    return false;
  }
  actions.reload(machine.id);
  actions.notify({ text: note === undefined ? `${card.label} の Blocked を外しました。` : `${card.label} を Blocked にしました。` });
  return true;
}

/** The record's card, without what it says of it. */
const targetOfRecord = ({ primary, path, pr }: BlockedRecord): BlockTarget => ({ primary, ...(path !== undefined ? { path } : {}), ...(pr !== undefined ? { pr } : {}) });

/**
 * The menu that opens from a card, from the edge nearest it (after EasyUI's OriginDropdown): the instructions its board
 * plugin gave (on a Blocked card too), its Gasho sessions to open, or one to start there and open; its pull request on
 * GitHub; and "Blocked にする", or "Blocked を外す" on a Blocked card. Instructions of one's own are written in the
 * session itself, not here.
 */
function CardMenu({ row, children }: { row: PlacedCard; children: ReactElement }) {
  const { machine, card } = row;
  const nav = useNavigation();
  const launch = useLaunchSession();
  const send = useSendInput();
  const call = useCall();
  const actions = useContext(CardActionsContext);
  const [open, setOpen] = useState(false);
  // The menu gives the focus back to the card only when it does not open the note's dialog.
  const opening = useRef(false);
  const target = blockTarget(card);
  // A touch opens the menu on a tap, not when the finger lands: a swipe over the cards must only scroll the page.
  const touch = useRef(false);
  const sessions = gashoSessions(row);
  const canStart = Boolean(card.path && machine.canLaunch);
  const hint = !card.path
    ? "worktree が無いので、セッションを起動できません。"
    : sessions.length === 0 && !canStart
      ? "この working server では、Gasho からセッションを起動できません。"
      : undefined;
  return (
    <DropdownMenu.Root open={open} onOpenChange={setOpen}>
      <DropdownMenu.Trigger
        asChild
        onPointerDown={(e) => {
          touch.current = e.pointerType !== "mouse";
          // Keeps Radix from opening the menu now.
          if (touch.current) e.preventDefault();
        }}
        onClick={() => {
          if (touch.current) setOpen((o) => !o);
          touch.current = false;
        }}
      >
        {children}
      </DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <PortalScope>
          <DropdownMenu.Content
            align="start"
            sideOffset={6}
            collisionPadding={12}
            onCloseAutoFocus={(e) => {
              if (!opening.current) return;
              opening.current = false;
              e.preventDefault();
            }}
            className={cn(
              MENU,
              "origin-(--radix-dropdown-menu-content-transform-origin) data-[side=bottom]:slide-in-from-top-1.5 data-[side=left]:slide-in-from-right-1.5 data-[side=right]:slide-in-from-left-1.5 data-[side=top]:slide-in-from-bottom-1.5",
            )}
          >
            <DropdownMenu.Label className="truncate px-2.5 pt-1 pb-1.5 text-xs text-muted-foreground">{card.label}</DropdownMenu.Label>
            {card.reason && (
              <p className={cn("max-w-64 px-2.5 pb-1.5 text-xs break-words", reasonTone(card))}>
                {card.reason.text}
                {card.reason.error && <span className="mt-0.5 block font-mono text-[11px] text-muted-foreground">{card.reason.error}</span>}
              </p>
            )}
            {card.blocked && (
              <p className="max-w-64 px-2.5 pb-1.5 text-xs break-words text-rose-700 dark:text-rose-300" title={blockedSince(card.blocked)}>
                Blocked：{blockedNote(card.blocked)}
              </p>
            )}
            {card.detached && <p className="max-w-64 px-2.5 pb-1.5 text-xs break-words text-muted-foreground">{detachedLook(card)?.detail}</p>}
            {card.marks && (
              <ul className="max-w-64 space-y-0.5 px-2.5 pb-1.5 text-xs break-words text-muted-foreground">
                {card.marks.map((m, i) => (
                  <li key={i} className={cn(m.active && "text-amber-700 dark:text-amber-300")}>
                    {m.detail ?? m.text}
                  </li>
                ))}
              </ul>
            )}
            {card.actions?.map((a, i) => (
              <DropdownMenu.Item
                key={i}
                disabled={sessions.length === 0 && !canStart}
                onSelect={() => void sendAction(row, a, launch, send, actions)}
                title={a.text}
                className={MENU_ITEM}
              >
                <Send />
                <span className="truncate">{a.label}</span>
              </DropdownMenu.Item>
            ))}
            {card.actions && (sessions.length > 0 || card.path || card.pr) && <DropdownMenu.Separator className="my-1 h-px bg-border" />}
            {sessions.map((s) => (
              <DropdownMenu.Item key={s.sessionId} onSelect={() => nav.openSession(machine.id, s.sessionId)} className={MENU_ITEM}>
                <span className="flex size-4 items-center justify-center">
                  <StatusDot status={s.status} />
                </span>
                <span className="truncate">{sessionLabel(s)} を開く</span>
              </DropdownMenu.Item>
            ))}
            {sessions.length === 0 && card.path && (
              <DropdownMenu.Item
                disabled={!canStart}
                onSelect={() =>
                  void startSession(row, launch, actions).then((sessionId) => {
                    if (!sessionId) return;
                    const session = { machine: machine.id, sessionId };
                    // Leaving the board, the question of another card still starting one would wait unseen till the
                    // person is back (board.tsx): the board stays, and the last to start is opened (the others are in
                    // the sidebar).
                    if (actions.starting() > 0) {
                      actions.notify({ text: `${card.label} でセッションを起動しました。ほかのカードの起動中だったので、カンバンのままにしました。`, session });
                      return;
                    }
                    actions.notify({ text: `${card.label} でセッションを起動しました。`, session });
                    nav.openSession(machine.id, sessionId);
                  })
                }
                className={MENU_ITEM}
              >
                <Plus />
                セッションを起動して開く
              </DropdownMenu.Item>
            )}
            {card.pr && (
              <DropdownMenu.Item asChild className={MENU_ITEM}>
                <a href={card.pr.url} target="_blank" rel="noopener noreferrer">
                  <ExternalLink />
                  PR #{card.pr.number} を GitHub で開く
                </a>
              </DropdownMenu.Item>
            )}
            {(card.blocked || target) && <DropdownMenu.Separator className="my-1 h-px bg-border" />}
            {card.blocked ? (
              <DropdownMenu.Item
                onSelect={() => {
                  if (card.blocked) void setBlocked(row, targetOfRecord(card.blocked), undefined, call, actions);
                }}
                className={MENU_ITEM}
              >
                <Undo2 />
                Blocked を外す
              </DropdownMenu.Item>
            ) : (
              target && (
                <DropdownMenu.Item
                  onSelect={() => {
                    opening.current = true;
                    actions.askBlock(row);
                  }}
                  className={MENU_ITEM}
                >
                  <Hourglass />
                  Blocked にする
                </DropdownMenu.Item>
              )
            )}
            {hint && <p className="max-w-64 px-2.5 pt-1.5 pb-1 text-xs text-muted-foreground">{hint}</p>}
          </DropdownMenu.Content>
        </PortalScope>
      </DropdownMenu.Portal>
    </DropdownMenu.Root>
  );
}

/**
 * Asks whom the card `row` waits for, and for what, before it goes in "Blocked": a line that may be left empty. The page
 * draws one anew for each card its menu asks for, `row` being the card as it was then.
 */
export function BlockDialog({ row, onClose }: { row: PlacedCard | undefined; onClose: () => void }) {
  const call = useCall();
  const actions = useContext(CardActionsContext);
  const [note, setNote] = useState("");
  const [saving, setSaving] = useState(false);
  const submit = async () => {
    const target = row && blockTarget(row.card);
    if (!target) return;
    setSaving(true);
    try {
      if (await setBlocked(row, target, note.trim(), call, actions)) onClose();
    } finally {
      setSaving(false);
    }
  };
  return (
    <Dialog.Root
      open={row !== undefined}
      onOpenChange={(next) => !next && onClose()}
    >
      <Dialog.Portal>
        <PortalScope>
          <Dialog.Overlay className={DIALOG_OVERLAY} />
          <Dialog.Content className={cn(DIALOG_PANEL, "flex flex-col gap-4")}>
            <div className="space-y-1.5">
              <Dialog.Title className="text-base font-semibold tracking-tight">Blocked にする</Dialog.Title>
              <Dialog.Description className="text-xs leading-relaxed text-muted-foreground">
                {row?.card.label} を「Blocked」の列に置きます。誰の何を待っているかを、一言で書いてください（空でもかまいません）。
              </Dialog.Description>
            </div>
            <form
              className="flex flex-col gap-4"
              onSubmit={(e) => {
                e.preventDefault();
                void submit();
              }}
            >
              <input
                aria-label="待っていること"
                value={note}
                maxLength={BLOCKED_NOTE_MAX}
                onChange={(e) => setNote(e.target.value)}
                placeholder="例：レビューした人の返事"
                className="h-9 rounded-lg border border-border bg-background px-3 text-sm outline-none transition-colors placeholder:text-muted-foreground focus:border-border-hover"
                spellCheck={false}
              />
              <div className="flex justify-end gap-2 border-t border-border pt-4">
                <Dialog.Close asChild>
                  <Button size="sm">やめる</Button>
                </Dialog.Close>
                <Button type="submit" size="sm" variant="primary" leftIcon={<Hourglass />} isLoading={saving} loadingText="保存中…">
                  Blocked にする
                </Button>
              </div>
            </form>
          </Dialog.Content>
        </PortalScope>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
