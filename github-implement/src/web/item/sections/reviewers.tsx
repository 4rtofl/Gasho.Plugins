// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// A pull request's reviewers with their pictures and where each stands (waiting, approved, changes requested,
// commented), a picker that asks one more, an × that takes a request back, and on the badge of one who reviewed a button
// that asks them again, as GitHub's does (an Undo Toast can put each back).
import { CircleAlert, CircleCheck, CircleSlash, Clock, MessageSquareText, RefreshCw, type LucideIcon } from "lucide-react";
import { cn, useRequest } from "@gasho/plugin-sdk";
import type { GitHubReviewer } from "../../../daemon/detail/reviewers.ts";
import type { RepoMeta } from "../../../types.ts";
import { readOp } from "../../daemon.ts";
import { Badge, type BadgeTone } from "../../ui/badge.tsx";
import { Avatar, useAvatars } from "../avatar.tsx";
import { useItem } from "../context.tsx";
import type { ItemSection } from "../parts.ts";
import { assignableSearch, Picker, type Choice } from "../picker.tsx";
import { SIDE_PART, useInSide } from "../row.tsx";

const STATE: Record<GitHubReviewer["state"], { label: string; tone: BadgeTone; icon: LucideIcon }> = {
  requested: { label: "待ち", tone: "neutral", icon: Clock },
  approved: { label: "承認", tone: "success", icon: CircleCheck },
  changes_requested: { label: "修正を依頼", tone: "warning", icon: CircleAlert },
  commented: { label: "コメント", tone: "neutral", icon: MessageSquareText },
  dismissed: { label: "取り消し", tone: "neutral", icon: CircleSlash },
};

function Reviewers() {
  const { machine, item, where, busy, run } = useItem();
  const meta = useRequest<RepoMeta>(readOp(machine, "meta", { repo: where.repo }), { staleSeconds: 300 });
  const avatarOf = useAvatars();
  const side = useInSide();
  const reviewers = item.reviewers ?? [];
  const open = item.state === "open";
  if (!open && reviewers.length === 0) return null;
  const id = `#${where.number}`;
  const waiting = new Set(reviewers.filter((r) => r.state === "requested").map((r) => r.name));
  const change = (name: string, add: boolean) =>
    void run({
      id: `reviewer${add ? "+" : "-"}${name}`,
      op: "reviewers",
      params: add ? { add: [name] } : { remove: [name] },
      summary: add ? `${id} のレビューを ${name} に頼む` : `${id} の ${name} へのレビューの依頼を取り消す`,
      done: add ? `${name} にレビューを頼みました` : `${name} へのレビューの依頼を取り消しました`,
      undo: add
        ? { op: "reviewers", params: { remove: [name] }, summary: `${id} の ${name} へのレビューの依頼を取り消す` }
        : { op: "reviewers", params: { add: [name] }, summary: `${id} のレビューを ${name} に頼み直す` },
    });
  // The author cannot be asked; one who reviewed can be asked again.
  const choice = (a: string): Choice | undefined => (a === item.author || waiting.has(a) ? undefined : { key: a, name: a, text: <span>{a}</span>, pick: () => change(a, true) });
  const choices = meta.data?.assignable.flatMap((a) => choice(a) ?? []);
  const search = meta.data?.assignableMore ? assignableSearch(machine, where.repo, choice) : undefined;
  return (
    <section aria-label="レビュアー" className={cn("text-xs", side ? SIDE_PART : "rounded-xl border border-border px-3 py-2")}>
      {side && <span className="block font-medium text-muted-foreground">レビュアー</span>}
      <div className="flex flex-wrap items-center gap-1.5">
        {!side && <span className="shrink-0 text-muted-foreground">レビュアー</span>}
        {reviewers.map((r) => {
          const s = STATE[r.state];
          const Icon = s.icon;
          return (
            <Badge
              key={r.name}
              variant="outline"
              tone={s.tone}
              icon={<Icon />}
              {...(open &&
                (r.state === "requested"
                  ? { onRemove: () => change(r.name, false), removeLabel: `${r.name} へのレビューの依頼を取り消す`, removeDisabled: busy !== undefined }
                  : { action: { icon: <RefreshCw className="size-3" />, label: `${r.name} にレビューを頼み直す`, onPress: () => change(r.name, true), disabled: busy !== undefined } }))}
            >
              <Avatar src={avatarOf(r.name)} />
              {r.name}
              <span className="font-normal opacity-80">{s.label}</span>
            </Badge>
          );
        })}
        {reviewers.length === 0 && <span className="text-muted-foreground">なし</span>}
        {open && <Picker label="レビューを頼む" error={meta.error} disabled={busy !== undefined} choices={choices} {...(search && { search })} />}
      </div>
    </section>
  );
}

export default { order: 45, kinds: ["pulls"], side: 10, View: Reviewers } satisfies ItemSection;
