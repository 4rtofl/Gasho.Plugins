// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the page asks and tells around the rows' buttons: whether to start a session in a fork's code, whether Claude
// Code may trust a folder before a session starts there, whether to remove a review worktree, whether to ask the Agent
// to merge or to send it back (and to remove its review worktree once that is done), one of them on screen at a time,
// and a notice at the bottom of what a button is doing or did.
import { AnimatePresence, motion } from "framer-motion";
import { LoaderCircle, X } from "lucide-react";
import { Dialog } from "radix-ui";
import { useEffect, useRef, useState, useSyncExternalStore, type KeyboardEvent, type MouseEvent } from "react";
import { cn, removeWorktreeProblem } from "@gasho/plugin-sdk";
import { cleanable, type CleanupKind } from "../cleanup.ts";
import type { MergeMethod } from "../instructions.ts";
import { canPush, PROJECT_FILES, type Removed } from "../types.ts";
import { sessionsIn, type ForkQuestion, type Item, type Notice, type Spot } from "./actions";
import { Button, DrawCheckbox, PortalScope } from "./ui/parts";
import { DIALOG_OVERLAY, DIALOG_PANEL, motionTransitions } from "./ui/styles";

/**
 * The questions asked in the dialogs below, from the review page, the side panel of a pull request and the run of
 * "まとめてレビューさせる", in the order they are asked: only the first is on screen. Each dialog is drawn in the same
 * place, so one shown over another the person is reading would be answered in its stead.
 */
let asked: object[] = [];
const askedWatchers = new Set<() => void>();
function setAsked(next: object[]): void {
  asked = next;
  for (const w of askedWatchers) w();
}
function watchAsked(w: () => void): () => void {
  askedWatchers.add(w);
  return () => {
    askedWatchers.delete(w);
  };
}

/** `question` (undefined: none) while it is the one on screen; it waits in the line from when it is asked. */
function useOnScreen<Q extends object>(question: Q | undefined): Q | undefined {
  const first = useSyncExternalStore(watchAsked, () => asked[0]);
  useEffect(() => {
    if (!question) return;
    setAsked([...asked, question]);
    return () => setAsked(asked.filter((q) => q !== question));
  }, [question]);
  return question && first === question ? question : undefined;
}

/** How long after a question shows a press is not taken for its answer (ms). */
const SETTLE_MS = 500;

/**
 * A question shows in the place of the one answered or over the page at once, so what would answer it unseen is not
 * taken: a press begun before it showed or within SETTLE_MS of that (judged when the button went down, also when it
 * comes up later: a click, Enter, Space or Esc), the second of a double click, a key held down, and a click outside
 * the panel (`stayOpen`; the buttons and Esc answer). Such a press does not move the focus to its buttons either. Each
 * question gets a new panel (`key`), which puts the focus on its first button, the no.
 */
function useAnswer(shown: object | undefined, onAnswer: (yes: boolean) => void) {
  const shownAt = useRef(Infinity);
  const pressedAt = useRef<number>(undefined);
  useEffect(() => {
    shownAt.current = performance.now();
  }, [shown]);
  const early = (t: number) => t - shownAt.current < SETTLE_MS;
  return {
    onMouseDown: (e: MouseEvent) => {
      pressedAt.current = e.timeStamp;
      if (e.detail >= 2 || early(e.timeStamp)) e.preventDefault();
    },
    onKeyDown: (e: KeyboardEvent) => {
      if (e.repeat) e.preventDefault();
      else pressedAt.current = e.timeStamp;
    },
    onEscapeKeyDown: (e: globalThis.KeyboardEvent) => {
      if (e.repeat || early(e.timeStamp)) e.preventDefault();
    },
    answer: (yes: boolean) => (e: MouseEvent) => {
      const at = pressedAt.current ?? e.timeStamp;
      pressedAt.current = undefined;
      if (e.detail < 2 && !early(at)) onAnswer(yes);
    },
  };
}
const stayOpen = (e: Event) => e.preventDefault();

/**
 * Claude Code asks whether to trust a folder before a session starts there: the person answers here. `note`: what else
 * a yes means where it is asked ("まとめてレビューさせる").
 */
export function TrustDialog({
  question,
  note,
  onAnswer,
}: {
  question: { path: string; warnings: string[] } | undefined;
  note?: string;
  onAnswer: (yes: boolean) => void;
}) {
  const shown = useOnScreen(question);
  const { answer, onMouseDown, onKeyDown, onEscapeKeyDown } = useAnswer(shown, onAnswer);
  return (
    <Dialog.Root open={Boolean(shown)} onOpenChange={(next) => !next && onAnswer(false)}>
      <Dialog.Portal>
        <PortalScope>
          <Dialog.Overlay className={DIALOG_OVERLAY} />
          <Dialog.Content
            key={shown?.path}
            onKeyDown={onKeyDown}
            onMouseDown={onMouseDown}
            onEscapeKeyDown={onEscapeKeyDown}
            onPointerDownOutside={stayOpen}
            className={cn(DIALOG_PANEL, "flex flex-col gap-4")}
          >
            <div className="space-y-1.5">
              <Dialog.Title className="text-base font-semibold tracking-tight">このフォルダーを信頼しますか</Dialog.Title>
              <Dialog.Description className="text-xs leading-relaxed text-muted-foreground">
                Claude Code は、このフォルダーをまだ信頼していません。信頼すると、セッションはこのフォルダーのファイルを読み書きし、コマンドを実行できます。
                {note && <span className="mt-1 block">{note}</span>}
              </Dialog.Description>
            </div>
            <p className="rounded-lg border border-border bg-background px-3 py-2 font-mono text-xs break-all">{shown?.path}</p>
            {(shown?.warnings.length ?? 0) > 0 && (
              <ul className="list-disc space-y-0.5 pl-5 text-xs text-amber-700 dark:text-amber-300">
                {shown?.warnings.map((w) => (
                  <li key={w}>{w}</li>
                ))}
              </ul>
            )}
            <div className="flex justify-end gap-2 border-t border-border pt-4">
              <Button size="sm" onClick={answer(false)}>
                やめる
              </Button>
              <Button size="sm" variant="primary" onClick={answer(true)}>
                信頼して起動する
              </Button>
            </div>
          </Dialog.Content>
        </PortalScope>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

/**
 * Before a session starts in a fork's code: Claude Code asks nothing there (it trusts the worktree as it trusts the
 * primary checkout), so the person is shown which of PROJECT_FILES the worktree has, and may leave it unstarted.
 */
export function ForkDialog({ question, onAnswer }: { question: ForkQuestion | undefined; onAnswer: (yes: boolean) => void }) {
  const shown = useOnScreen(question);
  const { answer, onMouseDown, onKeyDown, onEscapeKeyDown } = useAnswer(shown, onAnswer);
  const pr = shown?.pr;
  const files = shown?.files ?? [];
  return (
    <Dialog.Root open={Boolean(shown)} onOpenChange={(next) => !next && onAnswer(false)}>
      <Dialog.Portal>
        <PortalScope>
          <Dialog.Overlay className={DIALOG_OVERLAY} />
          <Dialog.Content
            key={shown?.path}
            onKeyDown={onKeyDown}
            onMouseDown={onMouseDown}
            onEscapeKeyDown={onEscapeKeyDown}
            onPointerDownOutside={stayOpen}
            className={cn(DIALOG_PANEL, "flex flex-col gap-4")}
          >
            <div className="space-y-1.5">
              <Dialog.Title className="text-base font-semibold tracking-tight">fork のコードでセッションを起動しますか</Dialog.Title>
              <Dialog.Description className="text-xs leading-relaxed text-muted-foreground">
                #{pr?.number}「{pr?.title}」は、{pr?.author ? `${pr.author} の ` : ""}fork からの Pull request です。Claude Code はこのフォルダーを確かめずに信頼し、fork が置いた設定（.claude/ の hooks はコマンドを実行します）や CLAUDE.md を読みます。
              </Dialog.Description>
            </div>
            <p className="rounded-lg border border-border bg-background px-3 py-2 font-mono text-xs break-all">{shown?.path}</p>
            {files.length > 0 ? (
              <div className="space-y-1 text-xs text-amber-700 dark:text-amber-300">
                <p>この worktree の一番上にあるもの。中身を確かめてから起動してください。</p>
                <ul className="list-disc space-y-0.5 pl-5 font-mono">
                  {files.map((f) => (
                    <li key={f}>{f}</li>
                  ))}
                </ul>
              </div>
            ) : (
              <p className="text-xs text-muted-foreground">worktree の一番上に {PROJECT_FILES.join("・")} はありません。</p>
            )}
            <div className="flex justify-end gap-2 border-t border-border pt-4">
              <Button size="sm" onClick={answer(false)}>
                起動しない
              </Button>
              <Button size="sm" variant="primary" onClick={answer(true)}>
                起動する
              </Button>
            </div>
          </Dialog.Content>
        </PortalScope>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

/**
 * Before a review worktree is removed: what goes (with the files git does not track, which are lost with it), and the
 * sessions that keep running in it.
 */
export function RemoveDialog({ question, onAnswer }: { question: { item: Item; spot: Spot; removal: Removed } | undefined; onAnswer: (yes: boolean) => void }) {
  const shown = useOnScreen(question);
  const wt = shown?.spot.worktree;
  const running = shown && wt ? sessionsIn(shown.spot.machine, wt.path).length : 0;
  const removal = shown?.removal;
  return (
    <Dialog.Root open={Boolean(shown)} onOpenChange={(next) => !next && onAnswer(false)}>
      <Dialog.Portal>
        <PortalScope>
          <Dialog.Overlay className={DIALOG_OVERLAY} />
          <Dialog.Content className={cn(DIALOG_PANEL, "flex flex-col gap-4")}>
            <div className="space-y-1.5">
              <Dialog.Title className="text-base font-semibold tracking-tight">worktree を片付けますか</Dialog.Title>
              <Dialog.Description className="text-xs leading-relaxed text-muted-foreground">
                {wt?.missing ? "フォルダーはもうありません。git に残っている worktree の登録" : "worktree のフォルダー"}{wt?.branch ? "とローカルのブランチ" : ""}を消します。{wt?.missing ? "" : "git が追跡しているファイルの変更と、"}push していない commit は無いことを確かめました。
              </Dialog.Description>
            </div>
            {removal && removal.fileCount > 0 && (
              <div className="space-y-1.5">
                <p className="text-xs leading-relaxed text-amber-700 dark:text-amber-300">
                  git が追跡していないファイル（追跡していないものと、.gitignore で無視されたもの）が {removal.fileCount} 件あり、一緒に消えます。
                </p>
                <ul className="max-h-40 space-y-0.5 overflow-y-auto rounded-lg border border-border bg-background px-3 py-2 font-mono text-xs break-all">
                  {removal.files.map((f) => (
                    <li key={f}>{f}</li>
                  ))}
                  {removal.fileCount > removal.files.length && <li className="font-sans text-muted-foreground">ほか {removal.fileCount - removal.files.length} 件</li>}
                </ul>
              </div>
            )}
            <dl className="space-y-1 rounded-lg border border-border bg-background px-3 py-2 text-xs">
              <div className="flex gap-2">
                <dt className="shrink-0 text-muted-foreground">フォルダー</dt>
                <dd className="font-mono break-all">{wt?.path}</dd>
              </div>
              {wt?.branch && (
                <div className="flex gap-2">
                  <dt className="shrink-0 text-muted-foreground">ブランチ</dt>
                  <dd className="font-mono break-all">{wt.branch}</dd>
                </div>
              )}
            </dl>
            {running > 0 && (
              <p className="text-xs text-amber-700 dark:text-amber-300">このフォルダーで、Gasho のセッションが {running} 個動いています。片付けても、セッションは止まりません。</p>
            )}
            <div className="flex justify-end gap-2 border-t border-border pt-4">
              <Button size="sm" onClick={() => onAnswer(false)}>
                やめる
              </Button>
              <Button size="sm" variant="primary" onClick={() => onAnswer(true)}>
                {removal && removal.fileCount > 0 ? "ファイルも消して片付ける" : "片付ける"}
              </Button>
            </div>
          </Dialog.Content>
        </PortalScope>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

const METHOD_TEXT: Record<MergeMethod, string> = { merge: "merge（マージコミットを作る）", squash: "squash", rebase: "rebase" };

/** What the Agent will do for "マージしてもらう" or "差し戻す", as the dialog lists it. */
export function askSteps(kind: CleanupKind, pr: Item["pr"], merge: { method: MergeMethod; deleteBranch: boolean }): string[] {
  if (kind === "sendBack") return ["レビュー結果のコメントを元に、request changes のレビューを付けます", "自分では直さず、push もしません"];
  return [
    canPush(pr) ? "base とのコンフリクトがあれば取り込んで解決し、push します。解決で中身が変わったときは、マージせずにコメントします" : "base とのコンフリクトがあれば、マージせずに止めます（head に push できないため）",
    "チェックが通るのを待ちます",
    pr.own ? "自分の Pull request なので、approve はしません" : "レビューの結果を元に approve します",
    pr.own ? `${METHOD_TEXT[merge.method]} で、ブランチのルール（approve が要る）を迂回して（--admin）マージします` : `${METHOD_TEXT[merge.method]} でマージします`,
    ...(merge.deleteBranch && !pr.fork ? [`GitHub の head のブランチ（${pr.branch}）を消します`] : []),
  ];
}

const ASK_TEXT: Record<CleanupKind, { title: string; ok: string; done: string }> = {
  merge: { title: "Agent にマージを頼みますか", ok: "マージを頼む", done: "マージされたら" },
  sendBack: { title: "Agent に差し戻しを頼みますか", ok: "差し戻しを頼む", done: "request changes のレビューが付いたら" },
};

/**
 * Before the Agent is asked to merge or to send it back: what it will do (with the settings of the merge), and whether
 * to remove the worktree once it is done ("終わったら片付ける", on unless it cannot be: the primary checkout, a send-back
 * from a worktree not made for the review, or Gasho cannot remove it).
 */
export function AskDialog({
  question,
  merge,
  onAnswer,
}: {
  question: { kind: CleanupKind; item: Item; spot: Spot } | undefined;
  merge: { method: MergeMethod; deleteBranch: boolean };
  onAnswer: (answer: { cleanup: boolean } | undefined) => void;
}) {
  const shown = useOnScreen(question);
  const pr = shown?.item.pr;
  const kind = shown?.kind ?? "merge";
  const text = ASK_TEXT[kind];
  const wt = shown?.spot.worktree;
  const cannot =
    !shown || !wt
      ? undefined
      : wt.path === shown.spot.primary
        ? "リポジトリの本体の checkout なので、片付けません。"
        : !cleanable(kind, wt, shown.spot.primary)
          ? "差し戻しのあとも作業が続くので、レビュー用の worktree（review-<リポジトリ名>-<番号>）だけを片付けます。"
          : removeWorktreeProblem(shown.spot.machine, { path: wt.path, repo: shown.spot.primary });
  const [cleanup, setCleanup] = useState(true);
  // Every question starts checked.
  useEffect(() => setCleanup(true), [shown]);
  const steps = pr ? askSteps(kind, pr, merge) : [];
  return (
    <Dialog.Root open={Boolean(shown)} onOpenChange={(next) => !next && onAnswer(undefined)}>
      <Dialog.Portal>
        <PortalScope>
          <Dialog.Overlay className={DIALOG_OVERLAY} />
          <Dialog.Content className={cn(DIALOG_PANEL, "flex flex-col gap-4")}>
            <div className="space-y-1.5">
              <Dialog.Title className="text-base font-semibold tracking-tight">{text.title}</Dialog.Title>
              <Dialog.Description className="text-xs leading-relaxed text-muted-foreground">
                #{pr?.number}「{pr?.title}」の worktree のセッションに指示を送ります。セッションが作業中なら、終わってから入力されます。
              </Dialog.Description>
            </div>
            <ol className="list-decimal space-y-1 rounded-lg border border-border bg-background py-2 pr-3 pl-7 text-xs">
              {steps.map((s) => (
                <li key={s}>{s}</li>
              ))}
            </ol>
            {kind === "merge" && <p className="text-[11px] text-muted-foreground">マージ方法とブランチを消すかは、設定で変えられます。</p>}
            <DrawCheckbox
              checked={cleanup && !cannot}
              onChange={setCleanup}
              disabled={Boolean(cannot)}
              label="終わったら worktree を片付ける"
              description={
                cannot ??
                `${text.done}、セッションの作業が終わるのを待って、${wt ? folderName(wt.path) : "worktree"}${wt?.branch ? "とローカルのブランチ" : ""}を消し、中のセッションも終わらせます。未コミットの変更か push していない commit があれば、消さずに行に理由を出します。`
              }
            />
            <div className="flex justify-end gap-2 border-t border-border pt-4">
              <Button size="sm" onClick={() => onAnswer(undefined)}>
                やめる
              </Button>
              <Button size="sm" variant="primary" onClick={() => onAnswer({ cleanup: cleanup && !cannot })}>
                {text.ok}
              </Button>
            </div>
          </Dialog.Content>
        </PortalScope>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

const folderName = (p: string): string => p.split("/").filter(Boolean).pop() ?? p;

/** A notice at the bottom of the page (after EasyUI's VelocityToast); it goes after a few seconds once nothing is going on. */
export function Toast({ notice, onClose }: { notice: Notice | undefined; onClose: () => void }) {
  // While a question shows, the notice cannot be pressed (the page under a modal dialog is not), and a press there would
  // say no to the question: its buttons wait, and so does its going, until no question is left.
  const asking = useSyncExternalStore(watchAsked, () => asked.length > 0);
  useEffect(() => {
    if (!notice || notice.busy || asking) return;
    const t = setTimeout(onClose, notice.action ? 10_000 : 6000);
    return () => clearTimeout(t);
    // Restarts only for a new notice, or once no question is left.
  }, [notice, asking]);
  return (
    <AnimatePresence>
      {notice && (
        <motion.div
          key={notice.text}
          role={notice.tone === "danger" ? "alert" : "status"}
          initial={{ opacity: 0, y: 16, scale: 0.98 }}
          animate={{ opacity: 1, y: 0, scale: 1 }}
          exit={{ opacity: 0, y: 8, scale: 0.98 }}
          transition={motionTransitions.springSnappy}
          className={cn(
            "fixed bottom-4 left-1/2 z-[95] flex w-max max-w-[calc(100vw-2rem)] -translate-x-1/2 items-center gap-3 rounded-xl border bg-surface px-4 py-2.5 text-sm shadow-xl",
            notice.tone === "danger" ? "border-red-500/40 text-red-600 dark:text-red-300" : "border-border text-foreground",
          )}
        >
          {notice.busy && <LoaderCircle className="size-4 shrink-0 text-muted-foreground motion-safe:animate-spin" />}
          <span className="min-w-0">{notice.text}</span>
          {notice.action && !asking && (
            <button
              type="button"
              onClick={() => {
                notice.action?.run();
                onClose();
              }}
              className="shrink-0 cursor-pointer text-xs font-medium text-blue-600 hover:underline dark:text-blue-400"
            >
              {notice.action.label}
            </button>
          )}
          {!notice.busy && !asking && (
            <button type="button" onClick={onClose} aria-label="閉じる" className="shrink-0 cursor-pointer text-muted-foreground hover:text-foreground">
              <X className="size-3.5" />
            </button>
          )}
        </motion.div>
      )}
    </AnimatePresence>
  );
}
