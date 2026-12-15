// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// An open pull request's merge, as one line: the state as its heading with why under it, and the one thing that can be
// done now (open it on GitHub, turn auto-merge on or off, merge). The method and deleting the head branch are chosen in
// the menu of the merge button. Merging asks twice, as it cannot be undone here; turning auto-merge on or off can, with
// an Undo Toast. Read apart from the item (the operation "mergeable").
import { Ban, Check, CircleCheck, CircleDashed, Clock, ExternalLink, GitMerge, ListOrdered, TriangleAlert, Zap } from "lucide-react";
import { useState, type ReactNode } from "react";
import { cn, RelativeTime, useRequest } from "@gasho/plugin-sdk";
import type { MergeBlocker, MergeMethod, PullMerge } from "../../../daemon/ops/mergeable.ts";
import { useRefreshOptions } from "../../tabs.ts";
import { Alert } from "../../ui/alert.tsx";
import { Button, buttonClass } from "../../ui/button.tsx";
import { Skeleton } from "../../ui/skeleton.tsx";
import { SplitButton } from "../../ui/split-button.tsx";
import { readOp } from "../../daemon.ts";
import { useAfterChange, useItem } from "../context.tsx";
import type { ItemSection } from "../parts.ts";

const METHOD: Record<MergeMethod, { label: string; hint: string }> = {
  merge: { label: "Merge commit", hint: "コミットをそのまま残し、マージのコミットを足す" },
  squash: { label: "Squash", hint: "コミットを 1 つにまとめる" },
  rebase: { label: "Rebase", hint: "コミットを base の上に並べ直す" },
};

/** What keeps it from being merged, a phrase each: the line joins them with 「・」, so names within one take 「、」. */
function reasons(blockers: MergeBlocker[], base: string): string[] {
  return blockers.flatMap((b) => {
    switch (b.kind) {
      case "draft":
        return ["Draft です"];
      case "conflict":
        return [`${base} と衝突しています`];
      case "checks":
        return [...(b.failing.length > 0 ? [`${b.failing.join("、")} が通っていません`] : []), ...(b.pending.length > 0 ? [`${b.pending.join("、")} が終わっていません`] : [])];
      case "review":
        return [b.decision === "changes_requested" ? "修正の依頼が出ています" : "承認がそろっていません"];
      case "behind":
        return [`${base} より古くなっています`];
      case "unknown":
        return ["GitHub がマージできるかを確かめています"];
      case "rule":
        return [`${base} のルールセットを満たしていません`];
    }
  });
}

/** What auto-merge waits for; GitHub merges once they are done. */
const WAITS = new Set<MergeBlocker["kind"]>(["checks", "review", "behind", "rule"]);

/** The line the section shows: a mark of the state, the state with why under it, and what can be done now. */
function Line({ mark, accent = false, title, why, children }: { mark: ReactNode; accent?: boolean; title: ReactNode; why?: ReactNode; children?: ReactNode }) {
  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
      <div className="flex min-w-0 flex-1 basis-48 items-center gap-3">
        <span
          aria-hidden
          className={cn(
            "grid size-8 shrink-0 place-items-center rounded-full [&_svg]:size-4",
            accent ? "bg-emerald-500/10 text-emerald-600 dark:text-emerald-400" : "bg-surface-raised text-muted-foreground",
          )}
        >
          {mark}
        </span>
        <div className="min-w-0">
          <p className="text-sm font-medium text-foreground">{title}</p>
          {why && <p className="break-words text-muted-foreground">{why}</p>}
        </div>
      </div>
      {children && <div className="ml-auto flex shrink-0 items-center gap-2">{children}</div>}
    </div>
  );
}

function Merge() {
  const { machine, where } = useItem();
  const r = useRequest<PullMerge>(readOp(machine, "mergeable", { repo: where.repo, number: where.number }), useRefreshOptions());
  useAfterChange(r.reload);
  const m = r.data;
  return (
    <section aria-label="マージ" className="space-y-2.5 rounded-xl border border-border px-3.5 py-3 text-xs">
      {r.error && (
        <Alert
          tone="danger"
          action={
            <Button size="xs" onClick={r.reload} isLoading={r.loading}>
              読み直す
            </Button>
          }
        >
          {r.error}
        </Alert>
      )}
      {!m && !r.error && (
        <div role="status" aria-label="マージの状態を読み込み中" className="flex items-center gap-3">
          <Skeleton className="size-8 shrink-0 rounded-full" />
          <div className="flex-1 space-y-1.5">
            <Skeleton className="h-4 w-40" />
            <Skeleton className="h-3 w-2/3" />
          </div>
        </div>
      )}
      {m && <MergeBody m={m} reload={r.reload} />}
    </section>
  );
}

const MENU_ROW =
  "flex w-full cursor-pointer gap-2 rounded-md px-2.5 py-1.5 text-left text-xs hover:bg-surface-raised has-[:disabled]:pointer-events-none has-[:disabled]:opacity-40 has-[:focus-visible]:ring-2 has-[:focus-visible]:ring-ring/50";

function MergeBody({ m, reload }: { m: PullMerge; reload: () => void }) {
  const { item, where, busy, run, now } = useItem();
  const id = `#${where.number}`;
  const base = m.base ?? item.base ?? "base";
  const off = busy !== undefined;
  const [chosen, setChosen] = useState<MergeMethod>();
  const usable = (x: MergeMethod) => x !== "rebase" || m.rebaseable;
  const method = [chosen, m.preferred, ...m.methods].find((x): x is MergeMethod => x !== undefined && m.methods.includes(x) && usable(x));
  // Not kept between pull requests: deleting a branch is asked for each one.
  const [deleteBranch, setDeleteBranch] = useState(false);
  const [menu, setMenu] = useState(false);
  // The head commit the confirmation was asked with: the merge is of that commit, and GitHub refuses it once the branch
  // has moved. A read that shows another head asks again, before the button can merge.
  const [confirming, setConfirming] = useState<{ head?: string }>();
  const head = m.headOid ? { head: m.headOid } : {};
  const moved = confirming !== undefined && confirming.head !== m.headOid;

  const openOnGitHub = (
    <a href={item.url} target="_blank" rel="noreferrer" className={buttonClass("secondary", "sm")}>
      GitHub で開く
      <ExternalLink />
    </a>
  );

  if (m.queued) {
    return (
      <Line mark={<ListOrdered />} title="マージキューに入っています" why="順番が来ると、GitHub がマージします">
        {openOnGitHub}
      </Line>
    );
  }

  if (m.auto.on) {
    const on = m.auto.on;
    return (
      <Line
        mark={<Zap />}
        accent
        title="自動マージが入っています"
        why={
          <>
            {METHOD[on.method].label}・
            {on.by && on.at ? (
              <>
                {on.by} が<RelativeTime at={on.at} now={now} />
                に入れました
              </>
            ) : (
              "条件がそろうと、GitHub がマージします"
            )}
          </>
        }
      >
        {m.auto.canDisable ? (
          <Button
            aria-label="自動マージをやめる"
            onClick={() =>
              void run({
                id: "auto-off",
                op: "merge",
                params: { action: "cancel-auto" },
                summary: `${id} の自動マージをやめる`,
                done: "自動マージをやめました",
                undo: { op: "merge", params: { action: "auto", method: on.method }, summary: `${id} の自動マージを入れ直す` },
              })
            }
            disabled={off}
            isLoading={busy === "auto-off"}
            loadingText="やめています…"
          >
            やめる
          </Button>
        ) : (
          openOnGitHub
        )}
      </Line>
    );
  }

  const blocked = m.blockers.length > 0;
  const waitsOnly = m.blockers.every((b) => WAITS.has(b.kind));
  // A merge queue takes a pull request that still waits, and merges it once it is ready.
  const mergeable = !blocked || (m.queue && waitsOnly);
  // gh merges at once when --auto is asked for a pull request that can be merged now, so auto-merge is offered only
  // for one that waits; a draft or a conflict needs a person first.
  const auto = !m.queue && blocked && waitsOnly && m.auto.allowed && m.auto.canEnable;
  const canDelete = !m.queue && m.head !== undefined && !m.deletesBranch;
  const deleting = canDelete && deleteBranch;
  const merge = () => {
    if (!method || !confirming || moved) return;
    setConfirming(undefined);
    void run({
      id: "merge",
      op: "merge",
      params: { action: "merge", method, deleteBranch: deleting, ...(confirming.head ? { head: confirming.head } : {}) },
      summary: m.queue ? `${id} をマージキューに入れる` : `${id} を ${METHOD[method].label} でマージする${deleting ? `（${m.head} を消す）` : ""}`,
      done: m.queue ? "マージキューに入れました" : deleting ? `マージして、${m.head} を消しました` : "マージしました",
    });
  };

  if (confirming && method && mergeable) {
    if (moved) {
      return (
        <Line
          mark={<TriangleAlert />}
          title="確認のあとに、head のブランチに push がありました"
          why={`${confirming.head && m.headOid ? `${confirming.head.slice(0, 7)} → ${m.headOid.slice(0, 7)}・` : ""}中身を確かめてから、もう一度確認してください`}
        >
          <Button onClick={() => setConfirming(undefined)} disabled={off}>
            やめる
          </Button>
          <Button variant="primary" onClick={() => setConfirming(head)} disabled={off}>
            もう一度確認する
          </Button>
        </Line>
      );
    }
    return (
      <Line
        mark={<GitMerge />}
        accent
        title={m.queue ? "マージキューに入れますか？" : `${METHOD[method].label} でマージしますか？`}
        why={deleting ? `${m.head} も消します・ここでは元に戻せません` : "ここでは元に戻せません"}
      >
        <Button onClick={() => setConfirming(undefined)} disabled={off}>
          やめる
        </Button>
        <Button variant="primary" onClick={merge} disabled={off}>
          {m.queue ? "マージキューに入れる" : "マージする"}
        </Button>
      </Line>
    );
  }

  const why = reasons(m.blockers, base);
  // The one wait the line can name as such: required checks that have not finished, and nothing else.
  const pendingOnly = m.blockers.length === 1 && m.blockers[0]?.kind === "checks" && m.blockers[0].failing.length === 0 ? m.blockers[0].pending : undefined;
  const waiting = pendingOnly ? { mark: <Clock />, title: "チェックを待っています", why: `${pendingOnly.join("、")} が終わると、マージできます` } : undefined;

  if (blocked && m.blockers.every((b) => b.kind === "unknown")) {
    return (
      <Line mark={<CircleDashed />} title="マージできるかを確かめています" why="GitHub がまだ確かめています。少し待って読み直してください">
        <Button onClick={reload}>読み直す</Button>
      </Line>
    );
  }

  if (!method) {
    return (
      <Line mark={<Ban />} title="マージできません" why={[...why, m.methods.length === 0 ? "この repo では、どのマージの方法も許されていません" : "衝突するので、Rebase で並べ直せません"].join("・")}>
        {openOnGitHub}
      </Line>
    );
  }

  if (!mergeable) {
    return (
      <Line mark={waiting?.mark ?? <Ban />} title={waiting?.title ?? "マージできません"} why={waiting?.why ?? why.join("・")}>
        {auto ? (
          <Button
            onClick={() =>
              void run({
                id: "auto-on",
                op: "merge",
                params: { action: "auto", method, ...head },
                summary: `${id} の自動マージを入れる（${METHOD[method].label}）`,
                done: "自動マージを入れました。条件がそろうと、GitHub がマージします",
                undo: { op: "merge", params: { action: "cancel-auto" }, summary: `${id} の自動マージをやめる` },
              })
            }
            disabled={off}
            isLoading={busy === "auto-on"}
            loadingText="入れています…"
          >
            自動マージを入れる
          </Button>
        ) : (
          openOnGitHub
        )}
      </Line>
    );
  }

  const ask = () => {
    setMenu(false);
    setConfirming(head);
  };

  if (m.queue) {
    return (
      <Line mark={waiting?.mark ?? <CircleCheck />} accent={!blocked} title={blocked ? (waiting?.title ?? "マージできません") : "マージできます"} why={blocked ? (waiting?.why ?? why.join("・")) : "マージキューに入れると、順番が来たときに GitHub がマージします"}>
        <Button variant="primary" leftIcon={<GitMerge />} onClick={ask} disabled={off} isLoading={busy === "merge"} loadingText="入れています…">
          マージキューに入れる…
        </Button>
      </Line>
    );
  }

  const branch = canDelete ? (deleteBranch ? "マージしたらブランチを消す" : "ブランチは残す") : m.deletesBranch && m.head ? "マージしたら GitHub がブランチを消す（repo の設定）" : undefined;
  const line = [...(m.unstable.length > 0 ? [`必須でないチェック ${m.unstable.join("、")} が通っていません`] : []), METHOD[method].label, ...(branch ? [branch] : [])].join("・");
  const choices = m.methods.length > 1 || (m.head !== undefined && (canDelete || m.deletesBranch));
  const mergeButton = { leftIcon: <GitMerge />, onClick: ask, disabled: off, isLoading: busy === "merge", loadingText: "マージしています…", children: "マージする…" };

  return (
    <Line mark={<CircleCheck />} accent title="マージできます" why={line}>
      {choices ? (
        <SplitButton
          {...mergeButton}
          menuLabel="マージの方法を選ぶ"
          open={menu}
          onOpenChange={setMenu}
          menu={
            <>
              <fieldset>
                <legend className="sr-only">マージの方法</legend>
                {m.methods.map((x) => (
                  <label key={x} className={MENU_ROW}>
                    <input
                      type="radio"
                      name={`merge-method-${where.number}`}
                      value={x}
                      checked={x === method}
                      disabled={!usable(x) || off}
                      onChange={() => {
                        setChosen(x);
                        setMenu(false);
                      }}
                      className="sr-only"
                    />
                    <Check className={cn("mt-0.5 size-3.5 shrink-0", x !== method && "invisible")} />
                    <span className="flex min-w-0 flex-col">
                      <span className="text-foreground">{METHOD[x].label}</span>
                      <span className="text-muted-foreground">{usable(x) ? METHOD[x].hint : "衝突するので、並べ直せません"}</span>
                    </span>
                  </label>
                ))}
              </fieldset>
              {m.head && (canDelete || m.deletesBranch) && (
                <>
                  <div className="mx-1.5 my-1 h-px bg-border" />
                  <label className={cn(MENU_ROW, m.deletesBranch && "has-[:disabled]:opacity-100")}>
                    <input type="checkbox" checked={m.deletesBranch || deleteBranch} disabled={m.deletesBranch || off} onChange={(e) => setDeleteBranch(e.target.checked)} className="sr-only" />
                    <Check className={cn("mt-0.5 size-3.5 shrink-0", !(m.deletesBranch || deleteBranch) && "invisible")} />
                    <span className="flex min-w-0 flex-col">
                      <span className="text-foreground">マージしたらブランチを消す{m.deletesBranch && "（repo の設定）"}</span>
                      <span className="font-mono break-all text-muted-foreground">{m.head}</span>
                    </span>
                  </label>
                </>
              )}
            </>
          }
        />
      ) : (
        <Button variant="primary" {...mergeButton} />
      )}
    </Line>
  );
}

function MergeSection() {
  const { item } = useItem();
  return item.state === "open" ? <Merge /> : null;
}

export default { order: 50, kinds: ["pulls"], View: MergeSection } satisfies ItemSection;
