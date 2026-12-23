// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The rest of what GitHub's sidebar does to an item, after the buttons that change the state: lock and unlock the
// conversation, pin and unpin an issue and move it to another repository, and open a pull request that reverts a
// merged one. An Undo Toast can put a lock or a pin back. Moving gives the issue a new number in the other repository
// and reverting makes a new pull request, so neither can be put back that way: each asks first, and then says where
// the issue or pull request is, also on a screen left and opened again meanwhile (useMaking).
import { ArrowRight, ExternalLink, Lock, LockOpen, Pin, PinOff, RotateCcw } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Popover, useRequest } from "@gasho/plugin-sdk";
import type { LockReason } from "../../../daemon/ops/lock.ts";
import type { LockState } from "../../../daemon/ops/locked.ts";
import type { Reverted } from "../../../daemon/ops/revert.ts";
import type { Moved } from "../../../daemon/ops/transfer.ts";
import { readOp, useWriteOp } from "../../daemon.ts";
import { useRefreshOptions } from "../../tabs.ts";
import { Alert } from "../../ui/alert.tsx";
import { Badge } from "../../ui/badge.tsx";
import { Button, buttonClass } from "../../ui/button.tsx";
import { isComposing } from "../../ui/input.ts";
import { useToast } from "../../ui/toast.tsx";
import { useAfterChange, useItem, useKept } from "../context.tsx";
import { useOpenItem } from "../open.ts";
import type { ItemSection } from "../parts.ts";

const REASONS: Record<LockReason, string> = { off_topic: "話題から外れている", too_heated: "白熱しすぎている", resolved: "解決した", spam: "スパム" };

const MENU_ITEM = "flex w-full cursor-pointer items-center gap-1.5 rounded-md px-2 py-1.5 text-left text-xs hover:bg-surface-raised disabled:pointer-events-none disabled:opacity-40";

interface Failure {
  summary: string;
  error: string;
}

/** `made` stays while the page is open, until another one is made. `failed`: not said yet. */
interface Making<T> {
  running?: boolean;
  made?: T;
  failed?: Failure;
}

/**
 * Running `op`, which makes an issue or pull request `T` that no Undo takes back. How it goes is kept for the number,
 * not in the part: the screen made anew (a session's tab chosen and this one again) shows it still running, so that it
 * is not sent twice, and then what it made, or why it failed.
 */
function useMaking<T>(op: string) {
  const { machine, where } = useItem();
  const write = useWriteOp();
  const toast = useToast();
  const [kept, setKept] = useKept<Making<T>>(op);
  const say = ({ summary, error }: Failure) => toast({ title: `「${summary}」ができませんでした`, description: error, tone: "error" });
  const here = useRef(false);
  useEffect(() => {
    here.current = true;
    return () => {
      here.current = false;
    };
  }, []);
  const failed = kept?.failed;
  useEffect(() => {
    if (!failed) return;
    say(failed);
    setKept((k) => ({ ...k, failed: undefined }));
  }, [failed]);
  const make = async (params: Record<string, unknown>, summary: string, madeOf: (data: unknown) => T, done: (made: T) => string) => {
    setKept((k) => ({ ...k, running: true }));
    const res = await write(machine, op, { ...where, ...params }, summary);
    if (!res.ok) {
      const failure = { summary, error: res.error };
      say(failure);
      // The toasts of a screen left meanwhile went with it: the one opened next says it.
      setKept((k) => ({ ...k, running: false, failed: here.current ? undefined : failure }));
      return;
    }
    const made = madeOf(res.data);
    setKept({ made });
    toast({ title: done(made) });
  };
  return { running: kept?.running === true, made: kept?.made, make };
}

/** Where what was made is, under the buttons. */
function Made({ action, children }: { action: ReactNode; children: ReactNode }) {
  return (
    <div className="basis-full text-left">
      <Alert action={action}>{children}</Alert>
    </div>
  );
}

function LockControl() {
  const { machine, where, busy, run } = useItem();
  const r = useRequest<LockState>(readOp(machine, "locked", { repo: where.repo, number: where.number }), useRefreshOptions());
  useAfterChange(r.reload);
  const [open, setOpen] = useState(false);
  const id = `#${where.number}`;
  if (!r.data) {
    return r.error ? (
      <span className="text-xs text-muted-foreground" title={r.error}>
        ロックの状態を読めませんでした
      </span>
    ) : null;
  }
  const unlock = { op: "lock", params: { lock: false }, summary: `${id} の会話のロックを外す` };
  if (r.data.locked) {
    const reason = r.data.reason;
    return (
      <>
        <Badge tone="warning" icon={<Lock />}>
          ロック中{reason ? `（${REASONS[reason]}）` : ""}
        </Badge>
        <Button
          variant="ghost"
          size="xs"
          leftIcon={<LockOpen />}
          disabled={busy !== undefined}
          isLoading={busy === "unlock"}
          loadingText="外しています…"
          onClick={() =>
            void run({ id: "unlock", ...unlock, done: "会話のロックを外しました", undo: { op: "lock", params: { lock: true, ...(reason && { reason }) }, summary: `${id} の会話をロックし直す` } })
          }
        >
          ロックを外す
        </Button>
      </>
    );
  }
  const lock = (reason?: LockReason) => {
    setOpen(false);
    void run({
      id: "lock",
      op: "lock",
      params: { lock: true, ...(reason && { reason }) },
      summary: `${id} の会話をロックする${reason ? `（${REASONS[reason]}）` : ""}`,
      done: "会話をロックしました",
      undo: unlock,
    });
  };
  return (
    <Popover
      label="会話をロックする"
      open={open}
      onOpenChange={setOpen}
      className="w-64 p-1"
      trigger={
        <Button variant="ghost" size="xs" leftIcon={<Lock />} disabled={busy !== undefined} isLoading={busy === "lock"} loadingText="ロックしています…">
          会話をロックする
        </Button>
      }
    >
      <p className="px-2 pt-1.5 pb-1 text-xs text-muted-foreground">ロックすると、書き込みの権限がある人だけがコメントできます。理由を選んでください。</p>
      <button type="button" onClick={() => lock()} className={MENU_ITEM}>
        理由を付けない
      </button>
      {(Object.keys(REASONS) as LockReason[]).map((k) => (
        <button key={k} type="button" onClick={() => lock(k)} className={MENU_ITEM}>
          {REASONS[k]}
        </button>
      ))}
    </Popover>
  );
}

function PinControl() {
  const { item, where, busy, run } = useItem();
  const id = `#${where.number}`;
  const pin = { op: "pin", params: { pin: true }, summary: `${id} をピン留めする` };
  const unpin = { op: "pin", params: { pin: false }, summary: `${id} のピン留めを外す` };
  return item.pinned ? (
    <>
      <Badge icon={<Pin />}>ピン留め中</Badge>
      <Button variant="ghost" size="xs" leftIcon={<PinOff />} disabled={busy !== undefined} isLoading={busy === "unpin"} loadingText="外しています…" onClick={() => void run({ id: "unpin", ...unpin, done: "ピン留めを外しました", undo: pin })}>
        ピン留めを外す
      </Button>
    </>
  ) : (
    <Button
      variant="ghost"
      size="xs"
      leftIcon={<Pin />}
      title="repo の Issue の一覧の上に出す（3 件まで）"
      disabled={busy !== undefined}
      isLoading={busy === "pin"}
      loadingText="ピン留めしています…"
      onClick={() => void run({ id: "pin", ...pin, done: "ピン留めしました", undo: unpin })}
    >
      ピン留めする
    </Button>
  );
}

function TransferControl() {
  const { machine, where, busy } = useItem();
  const { running, made, make } = useMaking<Moved & { to: string }>("transfer");
  const [open, setOpen] = useState(false);
  const [to, setTo] = useState<string>();
  const [query, setQuery] = useState("");
  // Read when the popup opens: one or two GraphQL points, kept for 10 minutes by gasho-daemon.
  const targets = useRequest<string[]>(open ? readOp(machine, "transfer-targets", { repo: where.repo }) : undefined, { staleSeconds: 300 });
  const id = `#${where.number}`;
  const q = query.trim().toLowerCase();
  const shown = targets.data?.filter((t) => !q || t.toLowerCase().includes(q));
  const close = (next: boolean) => {
    setOpen(next);
    if (!next) {
      setTo(undefined);
      setQuery("");
    }
  };
  const move = (target: string) => {
    close(false);
    void make({ to: target }, `${id} を ${target} に移す`, (data) => ({ ...(data as Moved), to: target }), () => `${target} に移しました`);
  };
  return (
    <>
      <Popover
        label="別の repo に移す"
        open={open}
        onOpenChange={close}
        className="w-72 p-1"
        trigger={
          <Button variant="ghost" size="xs" leftIcon={<ArrowRight />} disabled={busy !== undefined || running} isLoading={running} loadingText="移しています…">
            別の repo に移す
          </Button>
        }
      >
        {to ? (
          <div className="space-y-2 p-2 text-xs">
            <p>
              {id} を {to} に移します。移した先では番号が変わり、元に戻すにはもう一度移します（番号はまた変わります）。
            </p>
            <div className="flex gap-2">
              <Button variant="primary" size="xs" onClick={() => move(to)}>
                移す
              </Button>
              <Button size="xs" onClick={() => setTo(undefined)}>
                戻る
              </Button>
            </div>
          </div>
        ) : (
          <>
            {targets.data && targets.data.length > 0 && (
              <input
                autoFocus
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                onKeyDown={(e) => {
                  const first = shown?.[0];
                  if (e.key === "Enter" && first && !isComposing(e)) {
                    e.preventDefault();
                    setTo(first);
                  }
                }}
                placeholder="名前で探す"
                aria-label="移す先の repo：名前で探す"
                className="mb-1 w-full rounded-md border border-border bg-transparent px-2 py-1.5 text-xs outline-none focus:border-border-hover"
              />
            )}
            <div className="max-h-64 overflow-y-auto">
              {targets.error && <p className="px-2 py-1.5 text-xs text-red-500 dark:text-red-400">{targets.error}</p>}
              {!targets.data && !targets.error && <p className="px-2 py-1.5 text-xs text-muted-foreground">読み込み中…</p>}
              {targets.data?.length === 0 && <p className="px-2 py-1.5 text-xs text-muted-foreground">移せる repo がありません（同じ owner で、Issue があり、書き込める repo だけに移せます）。</p>}
              {targets.data && targets.data.length > 0 && shown?.length === 0 && <p className="px-2 py-1.5 text-xs text-muted-foreground">「{query}」に合う repo がありません。</p>}
              {shown?.map((t) => (
                <button key={t} type="button" onClick={() => setTo(t)} className={MENU_ITEM}>
                  {t}
                </button>
              ))}
            </div>
          </>
        )}
      </Popover>
      {made && (
        <Made
          action={
            made.url && (
              <a href={made.url} target="_blank" rel="noreferrer" className={buttonClass("secondary", "xs")}>
                GitHub で開く <ExternalLink />
              </a>
            )
          }
        >
          {id} を {made.to} に移しました{made.number ? `（移した先の番号は #${made.number}）` : ""}。この画面の番号では、もう読めません。
        </Made>
      )}
    </>
  );
}

function RevertControl() {
  const { where, busy } = useItem();
  const { running, made, make } = useMaking<Reverted>("revert");
  const openItem = useOpenItem();
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState(false);
  const id = `#${where.number}`;
  const revert = () => {
    setOpen(false);
    void make({ draft }, `${id} を Revert する Pull request を作る`, (data) => data as Reverted, (pr) => `Revert する Pull request #${pr.number} を作りました`);
  };
  return (
    <>
      <Popover
        label="Revert する Pull request を作る"
        open={open}
        onOpenChange={setOpen}
        className="w-72 p-2"
        trigger={
          <Button variant="ghost" size="xs" leftIcon={<RotateCcw />} disabled={busy !== undefined || running} isLoading={running} loadingText="作っています…">
            Revert する Pull request を作る
          </Button>
        }
      >
        <div className="space-y-2 text-xs">
          <p>{id} の変更を元に戻すコミットを新しいブランチに作り、その Pull request を開きます（GitHub の Revert ボタンと同じ）。</p>
          <label className="flex cursor-pointer items-center gap-1.5">
            <input type="checkbox" checked={draft} onChange={(e) => setDraft(e.target.checked)} />
            Draft で作る
          </label>
          <div className="flex gap-2">
            <Button variant="primary" size="xs" onClick={revert}>
              作る
            </Button>
            <Button size="xs" onClick={() => setOpen(false)}>
              やめる
            </Button>
          </div>
        </div>
      </Popover>
      {made && (
        <Made
          action={
            <span className="flex gap-1.5">
              <a {...openItem({ repo: where.repo, kind: "pulls", number: made.number })} className={buttonClass("secondary", "xs")}>
                #{made.number} を開く
              </a>
              <a href={made.url} target="_blank" rel="noreferrer" className={buttonClass("ghost", "xs")}>
                GitHub <ExternalLink />
              </a>
            </span>
          }
        >
          {id} を Revert する Pull request #{made.number} を作りました。
        </Made>
      )}
    </>
  );
}

function More() {
  const { item } = useItem();
  return (
    <>
      <LockControl />
      {item.kind === "issues" && <PinControl />}
      {item.kind === "issues" && <TransferControl />}
      {item.kind === "pulls" && item.state === "merged" && <RevertControl />}
    </>
  );
}

export default { order: 15, kinds: ["issues", "pulls"], place: "actions", View: More } satisfies ItemSection;
