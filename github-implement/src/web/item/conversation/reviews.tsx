// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The reviews of a pull request, with what they decided, how many comments on lines of the code they hold (with a link
// to them on GitHub), the threads those start (review-thread.tsx) and their reactions (read with the comments',
// conversation-meta.ts). A review of only replies in threads that other reviews show is one line that says where.
import { CircleAlert, CircleCheck, CircleSlash, Clock, ExternalLink, History, MessageSquareReply, MessageSquareText, type LucideIcon } from "lucide-react";
import { Fragment } from "react";
import { RelativeTime } from "@gasho/plugin-sdk";
import type { GitHubReview } from "../../../types.ts";
import { Badge, type BadgeTone } from "../../ui/badge.tsx";
import type { TimelineTone } from "../../ui/timeline.tsx";
import { Avatar, useAvatars } from "../avatar.tsx";
import { BodyMarkdown } from "../body-markdown.tsx";
import { useItem } from "../context.tsx";
import { useConversationMeta } from "../conversation-meta.ts";
import type { ConversationEntry, ConversationPart } from "../parts.ts";
import { Reactions } from "../reactions.tsx";
import { ReviewThreadView } from "../review-thread.tsx";

const STATE: Record<GitHubReview["state"], { label: string; badge: BadgeTone; tone: TimelineTone; icon: LucideIcon }> = {
  approved: { label: "承認", badge: "success", tone: "success", icon: CircleCheck },
  changes_requested: { label: "修正を依頼", badge: "warning", tone: "warning", icon: CircleAlert },
  commented: { label: "レビューのコメント", badge: "neutral", tone: "neutral", icon: MessageSquareText },
  dismissed: { label: "取り消されたレビュー", badge: "neutral", tone: "neutral", icon: CircleSlash },
  pending: { label: "未送信のレビュー", badge: "neutral", tone: "neutral", icon: Clock },
};

function useReviews(): ConversationEntry[] {
  const { item, now } = useItem();
  const meta = useConversationMeta().data;
  const avatarOf = useAvatars();
  const byId = new Map((meta?.reviews ?? []).map((m) => [m.id, m]));
  // A review not yet submitted is gh's login's own draft, which no one else sees yet.
  const metaOf = (r: GitHubReview) => (r.id && r.state !== "pending" ? byId.get(r.id) : undefined);
  // One that held only comments on lines, deleted since, has nothing left to show.
  const shown = (item.reviews ?? []).filter((r) => r.body.trim() || r.state !== "commented" || metaOf(r)?.lineComments !== 0);
  const shownIds = new Set(shown.flatMap((r) => r.id ?? []));
  const entries = shown.map((r, i): ConversationEntry => {
    const s = STATE[r.state];
    const m = metaOf(r);
    const empty = !r.body.trim();
    const key = r.id ?? `review${r.submittedAt}${i}`;
    // GitHub adds a reply to a thread as a review of its own, and shows it in the thread only. A review the thread is
    // under may be left out of the item here, as an old one of a large pull request is (fitDetail): the card stays then.
    if (m && empty && r.state === "commented" && m.threads.length === 0 && m.lineComments > 0 && m.replies.length === m.lineComments && m.replies.every((reply) => shownIds.has(reply.review))) {
      // The first reply in each file, on GitHub.
      const files = new Map<string, string>();
      for (const reply of m.replies) if (!files.has(reply.path)) files.set(reply.path, reply.url);
      return {
        key,
        at: r.submittedAt,
        icon: MessageSquareReply,
        title: (
          <span className="inline-flex flex-wrap items-center gap-1.5">
            <Avatar src={avatarOf(r.author)} />
            <span>
              <span className="font-medium text-foreground/90">{r.author ?? "不明"}</span> が行へのコメントに返信
            </span>
            {[...files].map(([path, url]) => (
              <Fragment key={path}>
                <span className="font-mono break-all">{path}</span>
                <a href={url} target="_blank" rel="noreferrer" className="inline-flex items-center gap-1 whitespace-nowrap text-foreground/80 hover:underline">
                  GitHub で読む <ExternalLink className="size-3" />
                </a>
              </Fragment>
            ))}
          </span>
        ),
        time: <RelativeTime at={r.submittedAt} now={now} />,
      };
    }
    return {
      key,
      at: r.submittedAt,
      icon: s.icon,
      tone: s.tone,
      title: (
        <span className="inline-flex flex-wrap items-center gap-1.5">
          <Avatar src={avatarOf(r.author)} />
          <span>
            <span className="font-medium text-foreground/90">{r.author ?? "不明"}</span> がレビュー
          </span>
          <Badge tone={s.badge}>{s.label}</Badge>
        </span>
      ),
      time: <RelativeTime at={r.submittedAt} now={now} />,
      body: (
        <>
          {!empty ? (
            <BodyMarkdown text={r.body} />
          ) : m?.lineComments ? null : r.state === "commented" ? (
            // Without its count: not among the latest 100 reviews, or the conversation's read is not done.
            <p className="text-sm text-muted-foreground">
              コードの行へのコメントは
              <a href={`${item.url}/files`} target="_blank" rel="noreferrer" className="mx-0.5 underline">
                GitHub
              </a>
              で読めます。
            </p>
          ) : (
            <p className="text-sm text-muted-foreground">（本文なし）</p>
          )}
          {m && m.lineComments > 0 && (
            <p className="text-sm text-muted-foreground">
              コードの行に {m.lineComments} 件
              {m.url && (
                <a href={m.url} target="_blank" rel="noreferrer" className="ml-1.5 inline-flex items-center gap-1 text-foreground/80 hover:underline">
                  GitHub で読む <ExternalLink className="size-3" />
                </a>
              )}
            </p>
          )}
          {m && m.threads.length > 0 && (
            <div className="mt-2.5 space-y-2.5">
              {m.threads.map((t) => (
                <ReviewThreadView key={t.comments[0]?.url ?? t.path} thread={t} />
              ))}
            </div>
          )}
          {m && <Reactions subject={m.id} reactions={m.reactions} of={`レビュー（${r.author ?? "不明"}）`} />}
        </>
      ),
    };
  });
  if (item.reviewsLeftOut) {
    entries.push({ key: "reviews-left-out", at: item.reviews?.[0]?.submittedAt ?? item.createdAt, pin: "bottom", icon: History, title: `古いレビュー ${item.reviewsLeftOut} 件は省いています。GitHub で読めます。` });
  }
  return entries;
}

export default { order: 30, useEntries: useReviews } satisfies ConversationPart;
