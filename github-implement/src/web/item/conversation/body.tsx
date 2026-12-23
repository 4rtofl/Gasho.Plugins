// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The body, at the top of the conversation, with a button that edits it (an Undo Toast can put the old text back), its
// task lists' checkboxes, which save it with the item pressed changed, and its reactions.
import { FileText, Pencil } from "lucide-react";
import { useEffect, useState } from "react";
import { cn, RelativeTime, type TaskToggle } from "@gasho/plugin-sdk";
import { bodyEditParams } from "../../../edit-was.ts";
import { Alert } from "../../ui/alert.tsx";
import { Button } from "../../ui/button.tsx";
import { afterFailed, editOf, INPUT, textNow, type TextEdit } from "../../ui/input.ts";
import { Avatar, useAvatars } from "../avatar.tsx";
import { BodyMarkdown } from "../body-markdown.tsx";
import { useDraft, useItem } from "../context.tsx";
import { useConversationMeta } from "../conversation-meta.ts";
import type { ConversationEntry, ConversationPart } from "../parts.ts";
import { Reactions } from "../reactions.tsx";

function useBody(): ConversationEntry[] {
  const { item, where, now, busy, run } = useItem();
  const meta = useConversationMeta().data;
  const avatarOf = useAvatars();
  const [edit, setEdit] = useDraft<TextEdit>("body");
  const current = edit ? textNow(edit, item.body) : item.body;
  const changed = edit !== undefined && edit.from !== current;
  // `base`: GitHub's body the draft is saved over.
  const save = async (base: string) => {
    if (!edit) return;
    const sent = edit.draft;
    const ok = await run({
      id: "body",
      op: "edit",
      params: bodyEditParams(sent, base),
      summary: `#${where.number} の本文を変える`,
      done: "本文を変えました",
      undo: { op: "edit", params: bodyEditParams(base, sent), summary: `#${where.number} の本文を戻す` },
    });
    // A body changed while it was being saved stays in the box, to be saved again over the one just saved.
    if (ok) setEdit((e) => (!e || e.draft === sent ? undefined : { ...e, from: sent, over: base }));
    else setEdit((e) => e && afterFailed(e));
  };
  // The body a press of a checkbox saved, shown over the one it replaced until the item read after the save shows
  // another. No checkbox can be pressed meanwhile, nor while a change runs: each press is saved over the body shown.
  const [pressed, setPressed] = useState<{ text: string; over: string }>();
  useEffect(() => {
    if (pressed && pressed.over !== item.body) setPressed(undefined);
  }, [item.body]);
  const shown = pressed?.over === item.body ? pressed.text : item.body;
  const toggle = async ({ index, checked, text }: TaskToggle) => {
    const base = item.body;
    setPressed({ text, over: base });
    const what = `#${where.number} の本文の ${index + 1} 番目の項目`;
    const ok = await run({
      id: "body-task",
      op: "edit",
      // GitHub's body is the one shown: when it changed since it was read, the daemon part saves nothing and says so.
      params: bodyEditParams(text, base),
      summary: checked ? `${what}にチェックを入れる` : `${what}のチェックを外す`,
      done: checked ? "チェックを入れました" : "チェックを外しました",
      undo: { op: "edit", params: bodyEditParams(base, text), summary: `${what}のチェックを戻す` },
    });
    if (ok) return;
    setPressed(undefined);
    // An edit started meanwhile from the body that was not saved: the item pressed is now a change of its own.
    setEdit((e) => (e?.from === text && e.over === base ? { draft: e.draft, from: base } : e));
  };
  return [
    {
      key: "body",
      at: item.createdAt,
      pin: "top",
      icon: FileText,
      title: (
        <span className="inline-flex items-center gap-1.5">
          <Avatar src={avatarOf(item.author)} />
          <span>
            <span className="font-medium text-foreground/90">{item.author ?? "不明"}</span> が作成
          </span>
        </span>
      ),
      time: <RelativeTime at={item.createdAt} now={now} />,
      ...(edit === undefined && {
        actions: (
          <Button variant="ghost" size="xs" leftIcon={<Pencil />} onClick={() => setEdit(editOf(shown, item.body))}>
            編集
          </Button>
        ),
      }),
      body:
        edit !== undefined ? (
          <div className="space-y-2">
            <textarea value={edit.draft} onChange={(e) => setEdit({ ...edit, draft: e.target.value })} aria-label="本文" rows={Math.min(30, Math.max(8, edit.draft.split("\n").length + 2))} className={cn(INPUT, "font-mono text-xs")} />
            {changed && (
              <Alert tone="warning">
                <p>編集を始めたあとに、GitHub で本文が変わりました。このまま保存すると、その変更は消えます。</p>
                <details className="mt-1.5">
                  <summary className="cursor-pointer text-xs">GitHub の今の本文</summary>
                  <pre className="mt-1.5 max-h-60 overflow-auto rounded-md border border-border bg-surface-raised p-2 font-mono text-xs whitespace-pre-wrap break-words">{item.body}</pre>
                </details>
                <div className="mt-2 flex flex-wrap gap-2">
                  <Button size="xs" onClick={() => setEdit(editOf(item.body, item.body))} disabled={busy !== undefined}>
                    今の本文から書き直す
                  </Button>
                  <Button size="xs" onClick={() => void save(item.body)} disabled={busy !== undefined || edit.draft === item.body}>
                    自分の本文で上書きする
                  </Button>
                </div>
              </Alert>
            )}
            <div className="flex gap-2">
              <Button variant="primary" onClick={() => void save(edit.from)} isLoading={busy === "body"} loadingText="保存しています…" disabled={busy !== undefined || changed || edit.draft === current}>
                保存する
              </Button>
              <Button onClick={() => setEdit(undefined)} disabled={busy === "body"}>
                やめる
              </Button>
            </div>
          </div>
        ) : (
          <>
            {shown.trim() ? (
              <BodyMarkdown text={shown} {...(busy === undefined && !pressed && { onTaskToggle: (t: TaskToggle) => void toggle(t) })} />
            ) : (
              <p className="text-sm text-muted-foreground">説明はありません。</p>
            )}
            {meta && <Reactions subject={meta.id} reactions={meta.reactions} of="本文" />}
          </>
        ),
    },
  ];
}

export default { order: 0, useEntries: useBody } satisfies ConversationPart;
