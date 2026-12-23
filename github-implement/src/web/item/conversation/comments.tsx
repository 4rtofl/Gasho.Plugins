// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The comments, and how many older ones are left out (GitHub has them). gh's login edits its own comments (an Undo
// Toast puts the old text back), presses their task lists' checkboxes, and deletes them once it is asked again. One
// comment is edited or asked about before it is deleted at a time; what was typed for the others stays. The comments of
// bots can be hidden, each run of them one line that shows them again. Which comments those are, and the reactions,
// come from conversation-meta.ts.
import { Bot, EyeOff, ExternalLink, History, MessageSquare, Pencil, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import { cn, RelativeTime, usePluginState, type TaskToggle } from "@gasho/plugin-sdk";
import { bodyEditParams, CUT_NOTE, textHash } from "../../../edit-was.ts";
import type { GitHubComment } from "../../../types.ts";
import { Alert } from "../../ui/alert.tsx";
import { Badge } from "../../ui/badge.tsx";
import { Button, buttonClass } from "../../ui/button.tsx";
import { afterFailed, editOf, INPUT, textNow, type TextEdit } from "../../ui/input.ts";
import { Avatar, useAvatars } from "../avatar.tsx";
import { BodyMarkdown } from "../body-markdown.tsx";
import { useAfterChange, useDraft, useItem } from "../context.tsx";
import { useConversationMeta } from "../conversation-meta.ts";
import type { ConversationEntry, ConversationPart } from "../parts.ts";
import { Reactions } from "../reactions.tsx";

function useComments(): ConversationEntry[] {
  const { item, where, now, busy, run } = useItem();
  const meta = useConversationMeta();
  useAfterChange(meta.reload);
  const avatarOf = useAvatars();
  const [hideBots, setHideBots] = usePluginState("hideBots", false);
  // By the comment's url, and the url of the one whose box is open: it is closed once its text is gone too.
  const [edits, setEdits] = useDraft<Record<string, TextEdit>>("comment-edits");
  const [opened, setOpened] = useDraft<string>("comment-opened");
  const setEdit = (url: string, next: (was: TextEdit | undefined) => TextEdit | undefined) =>
    setEdits(({ [url]: was, ...others } = {}) => {
      const e = next(was);
      return e ? { ...others, [url]: e } : others;
    });
  // The url of the comment asked about before it is deleted.
  const [deleting, setDeleting] = useState<string>();
  // The text a press of a checkbox saved, shown over the one it replaced until the item read after the save shows
  // another (as the body's, body.tsx).
  const [pressed, setPressed] = useState<{ url: string; text: string; over: string }>();
  const byUrl = new Map((meta.data?.comments ?? []).map((m) => [m.url, m]));
  const comments = item.comments ?? [];
  const pressedNow = pressed && comments.find((c) => c.url === pressed.url)?.body;
  useEffect(() => {
    if (pressed && pressedNow !== pressed.over) setPressed(undefined);
  }, [pressedNow]);
  const entries: ConversationEntry[] = [];
  let hidden: GitHubComment[] = [];
  const endHidden = () => {
    const first = hidden[0];
    if (!first) return;
    const authors = [...new Set(hidden.map((c) => c.author ?? "不明"))].join("、");
    entries.push({
      key: `bots-${first.url ?? first.createdAt}`,
      // Where the run starts when read newest first.
      at: (hidden.at(-1) ?? first).createdAt,
      icon: Bot,
      title: (
        <>
          bot のコメント {hidden.length} 件を隠しています（{authors}）
          <button type="button" onClick={() => setHideBots(false)} className={cn(buttonClass("ghost", "xs"), "ml-1.5 h-6 align-middle")}>
            表示する
          </button>
        </>
      ),
    });
    hidden = [];
  };
  comments.forEach((c, i) => {
    const m = c.url ? byUrl.get(c.url) : undefined;
    if (m?.bot && hideBots) {
      hidden.push(c);
      return;
    }
    endHidden();
    const editingThis = c.url !== undefined && opened === c.url ? edits?.[c.url] : undefined;
    const deletingThis = deleting !== undefined && deleting === c.url;
    const open = editingThis !== undefined || deletingThis;
    const edit = m?.editable && !c.minimized && !c.body.endsWith(CUT_NOTE) ? m : undefined;
    const current = editingThis ? textNow(editingThis, c.body) : c.body;
    const changed = editingThis !== undefined && editingThis.from !== current;
    const change = (next: TextEdit | undefined) => c.url && setEdit(c.url, () => next);
    // `base`: GitHub's comment the text is saved over.
    const save = async (sent: string, base: string) => {
      if (!edit) return;
      const id = `#${where.number} の自分のコメント`;
      const ok = await run({
        id: `comment-edit:${edit.id}`,
        op: "comment-edit",
        params: { id: edit.id, ...bodyEditParams(sent, base) },
        summary: `${id}を変える`,
        done: "コメントを変えました",
        undo: { op: "comment-edit", params: { id: edit.id, ...bodyEditParams(base, sent) }, summary: `${id}を戻す` },
      });
      // A comment changed while it was being saved stays in the box, to be saved again over the one just saved.
      if (ok) setEdit(edit.url, (e) => (!e || e.draft === sent ? undefined : { ...e, from: sent, over: base }));
      else setEdit(edit.url, (e) => e && afterFailed(e));
    };
    const shown = pressed && pressed.url === c.url && pressed.over === c.body ? pressed.text : c.body;
    const toggle = async ({ index, checked, text }: TaskToggle) => {
      if (!edit) return;
      setPressed({ url: edit.url, text, over: c.body });
      const what = `#${where.number} の自分のコメントの ${index + 1} 番目の項目`;
      const ok = await run({
        id: `comment-task:${edit.id}`,
        op: "comment-edit",
        // Saved only over the comment shown: the daemon part says so when GitHub's changed since it was read.
        params: { id: edit.id, body: text, was: { bodyHash: textHash(c.body) } },
        summary: checked ? `${what}にチェックを入れる` : `${what}のチェックを外す`,
        done: checked ? "チェックを入れました" : "チェックを外しました",
        undo: { op: "comment-edit", params: { id: edit.id, body: c.body, was: { bodyHash: textHash(text) } }, summary: `${what}のチェックを戻す` },
      });
      if (!ok) setPressed(undefined);
    };
    const remove = async () => {
      if (!m?.deletable) return;
      const ok = await run({ id: `comment-delete:${m.id}`, op: "comment-delete", params: { id: m.id }, summary: `#${where.number} の自分のコメントを削除する`, done: "コメントを削除しました" });
      if (!ok) return;
      setDeleting(undefined);
      setEdit(m.url, () => undefined);
    };
    const text = c.minimized ? (
      <p className="text-sm text-muted-foreground">GitHub で非表示にされたコメントです。</p>
    ) : shown.trim() ? (
      <BodyMarkdown text={shown} {...(edit && !open && busy === undefined && !pressed && { onTaskToggle: (t: TaskToggle) => void toggle(t) })} />
    ) : (
      <p className="text-sm text-muted-foreground">（本文なし）</p>
    );
    entries.push({
      // Not its place in the list: a comment deleted would hand its folding and its mark to the next one.
      key: c.url ?? `comment${c.createdAt}${i}`,
      at: c.createdAt,
      icon: m?.bot ? Bot : MessageSquare,
      title: (
        <span className="inline-flex flex-wrap items-center gap-1.5">
          <Avatar src={avatarOf(c.author)} />
          <span>
            <span className="font-medium text-foreground/90">{c.author ?? "不明"}</span> がコメント
          </span>
          {m?.bot && <Badge>bot</Badge>}
        </span>
      ),
      time: <RelativeTime at={c.createdAt} now={now} />,
      actions: (
        <>
          {m?.bot && (
            <Button variant="ghost" size="icon" onClick={() => setHideBots(true)} aria-label="bot のコメントを隠す" title="bot のコメントを隠す">
              <EyeOff />
            </Button>
          )}
          {!open && edit && (
            <Button variant="ghost" size="xs" leftIcon={<Pencil />} onClick={() => {
                setDeleting(undefined);
                // Goes on from what was typed for it; a box nothing was typed in starts from the comment as it is now.
                setEdit(edit.url, (e) => (e && e.draft !== e.from ? e : editOf(shown, c.body)));
                setOpened(edit.url);
              }} disabled={busy !== undefined}>
              編集
            </Button>
          )}
          {!open && m?.deletable && (
            <Button variant="ghost" size="icon" onClick={() => {
                setOpened(undefined);
                setDeleting(m.url);
              }} disabled={busy !== undefined} aria-label="コメントを削除する" title="コメントを削除する">
              <Trash2 />
            </Button>
          )}
          {c.url && (
            <a href={c.url} target="_blank" rel="noreferrer" aria-label="GitHub で開く" title="GitHub で開く" className={buttonClass("ghost", "icon")}>
              <ExternalLink />
            </a>
          )}
        </>
      ),
      body:
        editingThis ? (
          <div className="space-y-2">
            <textarea
              value={editingThis.draft}
              onChange={(e) => change({ ...editingThis, draft: e.target.value })}
              aria-label="コメント"
              rows={Math.min(30, Math.max(6, editingThis.draft.split("\n").length + 2))}
              className={cn(INPUT, "font-mono text-xs")}
            />
            {changed && (
              <Alert tone="warning">
                <p>編集を始めたあとに、GitHub でコメントが変わりました。このまま保存すると、その変更は消えます。</p>
                <details className="mt-1.5">
                  <summary className="cursor-pointer text-xs">GitHub の今のコメント</summary>
                  <pre className="mt-1.5 max-h-60 overflow-auto rounded-md border border-border bg-surface-raised p-2 font-mono text-xs whitespace-pre-wrap break-words">{c.body}</pre>
                </details>
                <div className="mt-2 flex flex-wrap gap-2">
                  <Button size="xs" onClick={() => change(editOf(c.body, c.body))} disabled={busy !== undefined}>
                    今のコメントから書き直す
                  </Button>
                  <Button size="xs" onClick={() => void save(editingThis.draft, c.body)} disabled={busy !== undefined || !editingThis.draft.trim() || editingThis.draft === c.body}>
                    自分のコメントで上書きする
                  </Button>
                </div>
              </Alert>
            )}
            <div className="flex gap-2">
              <Button
                variant="primary"
                onClick={() => void save(editingThis.draft, editingThis.from)}
                isLoading={busy === `comment-edit:${edit?.id}`}
                loadingText="保存しています…"
                disabled={busy !== undefined || changed || !editingThis.draft.trim() || editingThis.draft === current}
              >
                保存する
              </Button>
              <Button onClick={() => change(undefined)} disabled={busy !== undefined}>
                やめる
              </Button>
            </div>
          </div>
        ) : (
          <>
            {deletingThis && (
              <Alert
                tone="warning"
                className="mb-2.5"
                action={
                  <div className="flex gap-1.5">
                    <Button variant="destructive" size="xs" onClick={() => void remove()} isLoading={busy === `comment-delete:${m?.id}`} loadingText="削除しています…" disabled={busy !== undefined}>
                      削除する
                    </Button>
                    <Button size="xs" onClick={() => setDeleting(undefined)} disabled={busy !== undefined}>
                      やめる
                    </Button>
                  </div>
                }
              >
                このコメントを削除します。GitHub でも元に戻せません。
              </Alert>
            )}
            {text}
            {m && !c.minimized && <Reactions subject={m.id} reactions={m.reactions} of={`コメント（${c.author ?? "不明"}）`} />}
          </>
        ),
    });
  });
  endHidden();
  if (item.commentsLeftOut) {
    entries.push({ key: "left-out", at: comments[0]?.createdAt ?? item.createdAt, pin: "bottom", icon: History, title: `古いコメント ${item.commentsLeftOut} 件は省いています。GitHub で読めます。` });
  }
  return entries;
}

/** Under the body when the comments' ids and reactions could not be read: the comments themselves are still there. */
function MetaError() {
  const meta = useConversationMeta();
  if (!meta.error) return null;
  return <Alert tone="warning">リアクションと、コメントの編集・削除・bot を隠すのに使う情報を読めませんでした：{meta.error}</Alert>;
}

export default { order: 20, useEntries: useComments, UnderBody: MetaError } satisfies ConversationPart;
