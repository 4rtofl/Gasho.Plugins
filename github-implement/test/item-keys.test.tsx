// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The keys of the boxes of an item's screen: ⌘ + Enter that sends a new comment, and Esc that closes the title's edit;
// what the screen says when a comment was not sent, or may have been; and what the title's edit saves and its Undo Toast
// puts back.
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import type { CallResult } from "@gasho/plugin-sdk";
import type { DaemonContext } from "@gasho/plugin-sdk/daemon";
import { answerCalls, machine, respond } from "../../test/sdk.tsx";
import { dispatch } from "../src/daemon/op.ts";
import comment from "../src/daemon/ops/comment.ts";
import NewComment from "../src/web/item/conversation/new-comment.tsx";
import { ItemView } from "../src/web/item/view.tsx";
import { detail, fill, github, renderItem, writes } from "./render.tsx";

// Chrome sends the keys of a composition with isComposing, Safari the Enter that ends one with keyCode 229.
const composingEnters = (box: HTMLElement) => {
  fireEvent.keyDown(box, { key: "Enter", metaKey: true, isComposing: true });
  fireEvent.keyDown(box, { key: "Enter", ctrlKey: true, keyCode: 229 });
};

describe("⌘ + Enter while Japanese text is being composed", () => {
  it("sends no comment, and sends it after", async () => {
    renderItem(detail(), <NewComment.UnderBody />);
    const box = screen.getByRole("textbox", { name: "新しいコメント" });
    await fill(box, "LGTM");
    composingEnters(box);
    expect(writes()).toEqual([]);

    fireEvent.keyDown(box, { key: "Enter", metaKey: true });
    expect(writes()).toEqual([expect.objectContaining({ op: "comment", body: "LGTM" })]);
  });
});

/** What the daemon part answers when gasho-daemon stopped the gh that sends the comment. */
const stoppedComment = async (): Promise<string> => {
  const write = () => Promise.reject(Object.assign(new Error("Command failed: gh … (stopped (took too long or was aborted))\n"), { killed: true, stdout: "", stderr: "" }));
  const ctx = { github: { write }, log: () => {} } as unknown as DaemonContext;
  return dispatch(new Map([["comment", comment]]), "write", { op: "comment", repo: "4rtofl/app", kind: "issues", number: 12, body: "LGTM" }, ctx).then(
    () => "",
    (e: Error) => e.message,
  );
};

describe("a comment that did not go through", () => {
  const send = async (answer: CallResult<unknown>) => {
    answerCalls({ write: answer });
    renderItem(detail(), <NewComment.UnderBody />);
    await fill(screen.getByRole("textbox", { name: "新しいコメント" }), "LGTM");
    await userEvent.click(screen.getByRole("button", { name: "コメントする" }));
    expect(screen.getByRole("textbox", { name: "新しいコメント" })).toHaveProperty("value", "LGTM");
    return screen.getByRole("alert").textContent;
  };

  it("may be on GitHub when the connection was lost or gh was stopped: the toast says to look there first, and the text stays", async () => {
    const lost = await send({ ok: false, error: "Gasho サーバーとの接続が切れたので、結果が分かりません。", unknown: true });
    cleanup();
    const stopped = await send({ ok: false, error: await stoppedComment() });
    for (const said of [lost, stopped]) {
      expect(said).toContain("「#12 にコメントする」ができたか分かりません");
      expect(said).toContain("もう一度行う前に、GitHub の今の内容を確かめてください。");
      expect(said).not.toContain("できませんでした");
    }
  });

  it("is told as failed, with why, when GitHub refused it, and the text stays", async () => {
    const said = await send({ ok: false, error: "gh: HTTP 403" });
    expect(said).toContain("「#12 にコメントする」ができませんでしたgh: HTTP 403");
    expect(said).not.toContain("確かめてください");
  });
});

const showTitle = () => {
  respond({ read: (p: { op: string }) => (p.op === "item" ? { data: detail({ title: "古い題" }) } : undefined) });
  render(<ItemView machine={machine()} worktree={{ path: "/work/app", github, sessions: [] }} params={{ kind: "issues", number: "12" }} />);
};
const box = () => screen.queryByRole("textbox", { name: "題" });

describe("the title's edit", () => {
  // GitHub may drop the spaces around a title: with them in `was`, the Undo would then always be refused.
  it("is saved without the spaces around it, and the toast's Undo puts the old one back only over the title saved", async () => {
    showTitle();
    await userEvent.click(screen.getByRole("button", { name: "題を変える" }));
    await fill(box()!, " 新しい題 ");
    await userEvent.click(screen.getByRole("button", { name: "保存する" }));
    expect(writes()).toEqual([expect.objectContaining({ op: "edit", title: "新しい題", was: { title: "古い題" } })]);
    expect(box()).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "元に戻す" }));
    expect(writes()[1]).toEqual(expect.objectContaining({ op: "edit", title: "古い題", was: { title: "新しい題" } }));
  });
});

describe("Esc in the title's box", () => {
  it("closes the edit, but not while the title is being saved: the title typed stays when the save fails", async () => {
    showTitle();
    await userEvent.click(screen.getByRole("button", { name: "題を変える" }));
    await userEvent.keyboard("{Escape}");
    expect(box()).toBeNull();

    let saved: (r: CallResult<unknown>) => void = () => {};
    answerCalls({ write: new Promise<CallResult<unknown>>((r) => (saved = r)) });
    await userEvent.click(screen.getByRole("button", { name: "題を変える" }));
    await fill(box()!, "新しい題");
    await userEvent.click(screen.getByRole("button", { name: "保存する" }));
    fireEvent.keyDown(box()!, { key: "Escape" });
    await act(async () => saved({ ok: false, error: "GitHub に届きませんでした" }));
    expect(box()).toHaveProperty("value", "新しい題");
  });
});
