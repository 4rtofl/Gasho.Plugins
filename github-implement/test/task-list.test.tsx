// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Pressing the checkboxes of task lists in the conversation, and editing a comment: the body and gh's own comments are
// saved with the item pressed changed or with the text typed, over the text it started from only, and an Undo Toast puts
// the text before back.
import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { answerCalls } from "../../test/sdk.tsx";
import type { ConversationMeta } from "../src/daemon/ops/comments.ts";
import { CUT_NOTE, textHash } from "../src/edit-was.ts";
import type { GitHubComment } from "../src/types.ts";
import Conversation from "../src/web/item/tabs/conversation.tsx";
import { detail, fill, itemScreen, reads, renderItem, writes } from "./render.tsx";

const BODY = "やること\r\n\r\n- [ ] テストを足す\r\n- [x] 直す";

const comment = (n: number, author: string, body: string): GitHubComment => ({ author, createdAt: `2026-11-18T1${n}:00:00Z`, body, url: `https://github.com/4rtofl/app/issues/12#issuecomment-${n}` });

const meta = (editable: number[], bots: number[] = []): { comments: { data: ConversationMeta } } => ({
  comments: {
    data: {
      id: "I_1",
      reactions: [],
      reviews: [],
      avatars: {},
      comments: [1, 2, 3].map((n) => ({ url: comment(n, "", "").url!, id: `IC_${n}`, bot: bots.includes(n), editable: editable.includes(n), deletable: editable.includes(n), reactions: [] })),
    },
  },
});

const box = (name: string) => screen.getByRole<HTMLInputElement>("checkbox", { name });

describe("the body's task list", () => {
  it("saves the body with the item pressed changed, over the body shown, and the toast's Undo puts it back", async () => {
    reads(meta([]));
    renderItem(detail({ body: BODY }), <Conversation.View />);
    await userEvent.click(box("テストを足す"));
    const pressed = BODY.replace("- [ ] テストを足す", "- [x] テストを足す");
    expect(writes()).toEqual([expect.objectContaining({ op: "edit", body: pressed, was: { bodyHash: textHash(BODY) } })]);
    // Shown as saved until the item is read again; no other press meanwhile, which would be saved over the old body.
    expect(box("テストを足す").checked).toBe(true);
    expect(box("直す").disabled).toBe(true);

    await userEvent.click(screen.getByRole("button", { name: "元に戻す" }));
    expect(writes()[1]).toEqual(expect.objectContaining({ op: "edit", body: BODY, was: { bodyHash: textHash(pressed) } }));
  });

  it("says so when GitHub's body changed since it was read, and shows the body as it was", async () => {
    reads(meta([]));
    answerCalls({ write: { ok: false, error: "画面に読み込んだあとに、GitHub で本文が変わりました。保存していません。読み直した本文を確かめてください。" } });
    renderItem(detail({ body: BODY }), <Conversation.View />);
    await userEvent.click(box("直す"));
    expect(writes()).toEqual([expect.objectContaining({ op: "edit", body: BODY.replace("- [x] 直す", "- [ ] 直す") })]);
    expect(await screen.findByText(/GitHub で本文が変わりました/)).toBeTruthy();
    expect(box("直す").checked).toBe(true);
    expect(box("直す").disabled).toBe(false);
  });
});

describe("a comment's task list", () => {
  it("can be pressed in gh's own comments that it may edit, saved over the comment shown; not in others' or bots'", async () => {
    reads(meta([1], [3]));
    const item = detail({ comments: [comment(1, "me", "- [ ] 自分の"), comment(2, "octocat", "- [ ] ほかの人の"), comment(3, "github-actions", "- [ ] bot の")] });
    renderItem(item, <Conversation.View />);
    expect(box("ほかの人の").disabled).toBe(true);
    expect(box("bot の").disabled).toBe(true);

    await userEvent.click(box("自分の"));
    expect(writes()).toEqual([expect.objectContaining({ op: "comment-edit", id: "IC_1", body: "- [x] 自分の", was: { bodyHash: textHash("- [ ] 自分の") } })]);
    expect(box("自分の").checked).toBe(true);
    await userEvent.click(screen.getByRole("button", { name: "元に戻す" }));
    expect(writes()[1]).toEqual(expect.objectContaining({ op: "comment-edit", id: "IC_1", body: "- [ ] 自分の", was: { bodyHash: textHash("- [x] 自分の") } }));
  });
});

describe("a comment being edited", () => {
  const item = (body: string) => detail({ comments: [comment(1, "me", body)] });
  const box = () => screen.getByLabelText<HTMLTextAreaElement>("コメント");
  const press = (name: string) => userEvent.click(screen.getByRole("button", { name }));
  const saved = (body: string, over: string) => expect.objectContaining({ op: "comment-edit", id: "IC_1", body, was: { bodyHash: textHash(over) } });
  const edit = async (text: string) => {
    reads(meta([1]));
    const shown = renderItem(item("前の文"), <Conversation.View />);
    // The body's button comes first.
    await userEvent.click(screen.getAllByRole("button", { name: "編集" }).at(-1)!);
    await fill(box(), text);
    return (now: string) => shown.rerender(itemScreen(item(now), <Conversation.View />));
  };

  it("is saved over the comment the edit started from, and the toast's Undo puts that back", async () => {
    await edit("自分の文");
    await press("保存する");
    expect(writes()).toEqual([saved("自分の文", "前の文")]);
    await press("元に戻す");
    expect(writes()[1]).toEqual(saved("前の文", "自分の文"));
  });

  it("is not offered for a comment the daemon part cut as too long, as saving it would lose the rest", () => {
    reads(meta([1, 2]));
    renderItem(detail({ comments: [comment(1, "me", `長い文${CUT_NOTE}`), comment(2, "me", "短い文")] }), <Conversation.View />);
    // The body's, and the short comment's.
    expect(screen.getAllByRole("button", { name: "編集" })).toHaveLength(2);
  });

  it("stays in the box when GitHub's comment changed, and is saved over that one only when asked to", async () => {
    answerCalls({ write: { ok: false, error: "画面に読み込んだあとに、GitHub でコメントが変わりました。保存していません。読み直したコメントを確かめてください。" } });
    const read = await edit("自分の文");
    await press("保存する");
    expect(await screen.findByText(/GitHub でコメントが変わりました。保存していません/)).toBeTruthy();
    expect(box().value).toBe("自分の文");

    // The comment read again after the refusal.
    read("ほかで変えた文");
    expect(box().value).toBe("自分の文");
    expect(screen.getByText("編集を始めたあとに、GitHub でコメントが変わりました。このまま保存すると、その変更は消えます。")).toBeTruthy();
    expect(screen.getByText("ほかで変えた文")).toBeTruthy();
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "保存する" }).disabled).toBe(true);
    await press("自分のコメントで上書きする");
    expect(writes()[1]).toEqual(saved("自分の文", "ほかで変えた文"));

    await press("今のコメントから書き直す");
    expect(box().value).toBe("ほかで変えた文");
    expect(screen.queryByText(/編集を始めたあとに/)).toBeNull();
  });
});
