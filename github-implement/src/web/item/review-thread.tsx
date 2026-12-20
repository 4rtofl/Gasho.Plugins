// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// A thread of comments on lines of the code, under the review that starts it (conversation/reviews.tsx), as GitHub's
// Conversation tab shows it: the file and its lines, the end of the diff, and the first comment with its replies, oldest
// first. A resolved or outdated one starts folded and is marked so; its header folds any of them, as the conversation's
// cards do (ui/timeline.tsx).
import { AnimatePresence, motion } from "framer-motion";
import { ChevronDown, ExternalLink } from "lucide-react";
import { useId, useState } from "react";
import { RelativeTime } from "@gasho/plugin-sdk";
import type { DiffLine, ReviewThread } from "../../daemon/threads.ts";
import { Badge } from "../ui/badge.tsx";
import { buttonClass } from "../ui/button.tsx";
import { motionTransitions } from "../ui/motion.ts";
import { Avatar, useAvatars } from "./avatar.tsx";
import { BodyMarkdown } from "./body-markdown.tsx";
import { useItem } from "./context.tsx";

// GitHub's colors for the lines a diff adds and takes away, as the files tab's counts have them.
const LINE: Record<DiffLine["kind"], { mark: string; row: string }> = {
  add: { mark: "+", row: "bg-emerald-500/10" },
  del: { mark: "−", row: "bg-red-500/10" },
  same: { mark: "", row: "" },
};

function threadLines(t: Pick<ReviewThread, "line" | "startLine" | "old">): string {
  if (t.line === undefined) return "ファイルへのコメント";
  const lines = t.startLine !== undefined ? `${t.startLine}〜${t.line} 行目` : `${t.line} 行目`;
  // The numbers of the diff's left column.
  return t.old ? `${lines}（変更前）` : lines;
}

function Diff({ lines }: { lines: DiffLine[] }) {
  const number = "w-px px-2 text-right whitespace-nowrap text-muted-foreground/70 tabular-nums select-none";
  return (
    <div className="overflow-x-auto border-t border-border bg-background">
      <table aria-label="差分" className="w-full border-collapse font-mono text-[11px] leading-5">
        <tbody>
          {lines.map((l, i) => (
            <tr key={i} className={LINE[l.kind].row}>
              <td className={number}>{l.old}</td>
              <td className={number}>{l.new}</td>
              <td className="w-px pr-1 text-muted-foreground select-none">{LINE[l.kind].mark}</td>
              <td className="pr-3 whitespace-pre text-foreground/90">{l.text}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

export function ReviewThreadView({ thread }: { thread: ReviewThread }) {
  const { now } = useItem();
  const avatarOf = useAvatars();
  const id = useId();
  const folded = thread.resolved || thread.outdated;
  const [open, setOpen] = useState(!folded);
  // One resolved or outdated since, as a read again finds, folds as it would start.
  const [wasFolded, setWasFolded] = useState(folded);
  if (folded !== wasFolded) {
    setWasFolded(folded);
    setOpen(!folded);
  }
  const first = thread.comments[0];
  const where = threadLines(thread);
  const name = `${thread.path} の${where}`;
  return (
    <section aria-label={name} className="overflow-hidden rounded-lg border border-border">
      <header onClick={() => setOpen((o) => !o)} className="flex cursor-pointer flex-wrap items-center gap-x-2 gap-y-1 bg-surface/60 px-3 py-1.5 text-xs text-muted-foreground">
        <span className="min-w-0 font-mono break-all text-foreground/90">{thread.path}</span>
        <span className="whitespace-nowrap">{where}</span>
        {thread.resolved && <Badge tone="success">解決済み</Badge>}
        {thread.outdated && (
          <Badge tone="warning" title="コメントのあとで、この行のコードが変わりました（GitHub の Outdated）">
            古いコード
          </Badge>
        )}
        {/* Together, so that a header that wraps keeps both on the right. */}
        <span className="ml-auto flex items-center gap-1">
          {first && (
            <a href={first.url} target="_blank" rel="noreferrer" aria-label="GitHub で開く" title="GitHub で開く" onClick={(e) => e.stopPropagation()} className={buttonClass("ghost", "icon")}>
              <ExternalLink />
            </a>
          )}
          {/* Its click goes up to the header, which folds the thread. Whether it is open, aria-expanded says. */}
          <button type="button" aria-expanded={open} aria-controls={id} aria-label={name} className={buttonClass("ghost", "icon")}>
            <motion.span animate={{ rotate: open ? 180 : 0 }} transition={{ duration: 0.2 }}>
              <ChevronDown />
            </motion.span>
          </button>
        </span>
      </header>
      <AnimatePresence initial={false}>
        {open && (
          <motion.div id={id} initial={{ opacity: 0, height: 0 }} animate={{ opacity: 1, height: "auto" }} exit={{ opacity: 0, height: 0 }} transition={motionTransitions.springGentle} className="overflow-hidden">
            {thread.diff.length > 0 && <Diff lines={thread.diff} />}
            <ol className="divide-y divide-border border-t border-border">
              {thread.comments.map((c) => (
                <li key={c.url} className="px-3 py-2.5">
                  <p className="mb-1 flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground">
                    <Avatar src={avatarOf(c.author)} />
                    <span className="font-medium text-foreground/90">{c.author ?? "不明"}</span>
                    <RelativeTime at={c.createdAt} now={now} />
                  </p>
                  {c.minimized ? (
                    <p className="text-sm text-muted-foreground">GitHub で非表示にされたコメントです。</p>
                  ) : c.body.trim() ? (
                    <BodyMarkdown text={c.body} />
                  ) : (
                    <p className="text-sm text-muted-foreground">（本文なし）</p>
                  )}
                </li>
              ))}
            </ol>
            {thread.more > 0 && first && (
              <p className="border-t border-border px-3 py-2 text-xs text-muted-foreground">
                ほかの返信 {thread.more} 件は
                <a href={first.url} target="_blank" rel="noreferrer" className="mx-0.5 underline">
                  GitHub
                </a>
                で読めます。
              </p>
            )}
          </motion.div>
        )}
      </AnimatePresence>
    </section>
  );
}
