// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import { cleanup, fireEvent, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { respond, sdk } from "../../test/sdk.tsx";
import type { MergeBlocker, PullMerge } from "../src/daemon/ops/mergeable.ts";
import type { GitHubItemDetail } from "../src/types.ts";
import Merge from "../src/web/item/sections/merge.tsx";
import Merged from "../src/web/item/sections/merged.tsx";
import { detail, github, itemScreen, reads, renderItem, REPO, writes } from "./render.tsx";

const pull = (over: Partial<GitHubItemDetail> = {}) => detail({ kind: "pulls", title: "マージを足す", head: "feat/12-merge", base: "main", ...over });

const show = (item = pull()) => renderItem(item, <Merge.View />);

const merge = (over: Partial<PullMerge> = {}): PullMerge => ({
  methods: ["merge", "squash", "rebase"],
  preferred: "squash",
  rebaseable: true,
  deletesBranch: false,
  head: "feat/12-merge",
  headOid: "abc1234",
  base: "main",
  queue: false,
  queued: false,
  blockers: [],
  unstable: [],
  auto: { allowed: true, canEnable: true, canDisable: false },
  ...over,
});

const mergeable = (m: PullMerge) => reads({ mergeable: { data: m } });

describe("the merge of an open pull request", () => {
  /** The line under the state: why it cannot be merged, or what a merge will do. */
  const why = (title: string) => screen.getByText(title).nextElementSibling?.textContent;
  /** Whether the mark left of the state `title` takes the accent color, or the gray one. */
  const tone = (title: string) => {
    const mark = screen.getByText(title).parentElement?.previousElementSibling;
    const accent = mark?.classList.contains("text-emerald-600") ?? false;
    expect(mark?.classList.contains("text-muted-foreground")).toBe(!accent);
    return accent ? "accent" : "gray";
  };

  it("merges only once it is asked again, with the method GitHub offers first and the head as read", async () => {
    mergeable(merge());
    show();
    expect(screen.getByText("マージできます")).toBeTruthy();
    expect(why("マージできます")).toBe("Squash・ブランチは残す");
    await userEvent.click(screen.getByRole("button", { name: "マージする…" }));
    expect(writes()).toEqual([]);
    expect(why("Squash でマージしますか？")).toBe("ここでは元に戻せません");

    await userEvent.click(screen.getByRole("button", { name: "マージする" }));
    expect(writes()).toMatchObject([{ op: "merge", repo: REPO, number: 12, action: "merge", method: "squash", deleteBranch: false, head: "abc1234" }]);
  });

  it("goes back without merging when the second question is declined", async () => {
    mergeable(merge());
    show();
    await userEvent.click(screen.getByRole("button", { name: "マージする…" }));
    await userEvent.click(screen.getByRole("button", { name: "やめる" }));
    expect(writes()).toEqual([]);
    expect(screen.getByRole("button", { name: "マージする…" })).toBeTruthy();
  });

  it("takes the method and deleting the head branch from the menu, and says them in the line", async () => {
    mergeable(merge());
    show();
    expect(screen.queryByRole("radio")).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "マージの方法を選ぶ" }));
    await userEvent.click(screen.getByRole("checkbox", { name: /マージしたらブランチを消す feat\/12-merge/ }));
    await userEvent.click(screen.getByRole("radio", { name: /^Merge commit/ }));
    expect(why("マージできます")).toBe("Merge commit・マージしたらブランチを消す");
    await userEvent.click(screen.getByRole("button", { name: "マージする…" }));
    expect(why("Merge commit でマージしますか？")).toBe("feat/12-merge も消します・ここでは元に戻せません");
    await userEvent.click(screen.getByRole("button", { name: "マージする" }));
    expect(writes()).toMatchObject([{ action: "merge", method: "merge", deleteBranch: true }]);
  });

  it("asks nothing about the branch when the repository deletes it itself", async () => {
    mergeable(merge({ deletesBranch: true }));
    show();
    expect(why("マージできます")).toBe("Squash・マージしたら GitHub がブランチを消す（repo の設定）");
    await userEvent.click(screen.getByRole("button", { name: "マージの方法を選ぶ" }));
    expect(screen.getByRole("checkbox")).toHaveProperty("disabled", true);
    await userEvent.click(screen.getByRole("button", { name: "マージする…" }));
    await userEvent.click(screen.getByRole("button", { name: "マージする" }));
    expect(writes()).toMatchObject([{ deleteBranch: false }]);
  });

  it("offers the next method when GitHub's first is a rebase that would conflict, and says why in the menu", async () => {
    mergeable(merge({ preferred: "rebase", rebaseable: false }));
    show();
    expect(why("マージできます")).toBe("Merge commit・ブランチは残す");
    await userEvent.click(screen.getByRole("button", { name: "マージの方法を選ぶ" }));
    expect(screen.getByRole("radio", { name: "Rebase 衝突するので、並べ直せません" })).toHaveProperty("disabled", true);
    expect(screen.getByRole("radio", { name: /^Merge commit/ })).toHaveProperty("checked", true);
  });

  it("merges with a plain button when there is nothing to choose", async () => {
    mergeable(merge({ methods: ["squash"], head: undefined }));
    show();
    expect(screen.queryByRole("button", { name: "マージの方法を選ぶ" })).toBeNull();
    expect(why("マージできます")).toBe("Squash");
    await userEvent.click(screen.getByRole("button", { name: "マージする…" }));
    await userEvent.click(screen.getByRole("button", { name: "マージする" }));
    expect(writes()).toMatchObject([{ action: "merge", method: "squash" }]);
  });

  it("asks again when the head moved after the question, and merges the head it asked with", async () => {
    mergeable(merge());
    const { rerender } = show();
    await userEvent.click(screen.getByRole("button", { name: "マージする…" }));
    mergeable(merge({ headOid: "def5678" }));
    rerender(itemScreen(pull(), <Merge.View />));
    expect(why("確認のあとに、head のブランチに push がありました")).toBe("abc1234 → def5678・中身を確かめてから、もう一度確認してください");
    expect(screen.queryByRole("button", { name: "マージする" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "もう一度確認する" }));
    await userEvent.click(screen.getByRole("button", { name: "マージする" }));
    expect(writes()).toMatchObject([{ action: "merge", head: "def5678" }]);
  });

  it("shows only why, in one line, and a link to GitHub when it cannot be merged", () => {
    mergeable(merge({ blockers: [{ kind: "draft" }, { kind: "conflict" }, { kind: "checks", failing: ["test"], pending: ["build", "lint"] }] }));
    show();
    expect(why("マージできません")).toBe("Draft です・main と衝突しています・test が通っていません・build、lint が終わっていません");
    expect(screen.getByRole("link", { name: "GitHub で開く" }).getAttribute("href")).toBe(`https://github.com/${REPO}/pull/12`);
    expect(screen.queryAllByRole("button")).toEqual([]);
    expect(screen.queryByRole("radio")).toBeNull();
    expect(screen.queryByRole("checkbox")).toBeNull();
  });

  it("says each reason it keeps", () => {
    mergeable(merge({ blockers: [{ kind: "review", decision: "changes_requested" }, { kind: "behind" }], auto: { allowed: false, canEnable: false, canDisable: false } }));
    show();
    expect(why("マージできません")).toBe("修正の依頼が出ています・main より古くなっています");
    cleanup();
    mergeable(merge({ blockers: [{ kind: "rule" }], auto: { allowed: false, canEnable: false, canDisable: false } }));
    show();
    expect(why("マージできません")).toBe("main のルールセットを満たしていません");
  });

  it("offers auto-merge while it only waits for checks", async () => {
    mergeable(merge({ blockers: [{ kind: "checks", failing: [], pending: ["test", "typecheck"] }] }));
    show();
    expect(why("チェックを待っています")).toBe("test、typecheck が終わると、マージできます");
    expect(screen.queryByRole("button", { name: "マージする…" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "自動マージを入れる" }));
    expect(writes()).toMatchObject([{ op: "merge", action: "auto", method: "squash", head: "abc1234" }]);
  });

  it("offers auto-merge while it waits for checks and reviews", async () => {
    mergeable(merge({ blockers: [{ kind: "checks", failing: [], pending: ["build"] }, { kind: "review", decision: "review_required" }] }));
    show();
    expect(why("マージできません")).toBe("build が終わっていません・承認がそろっていません");
    await userEvent.click(screen.getByRole("button", { name: "自動マージを入れる" }));
    expect(writes()).toMatchObject([{ op: "merge", action: "auto", method: "squash" }]);
  });

  it("offers GitHub, and says nothing more, when the repository does not allow auto-merge for one that waits", () => {
    mergeable(merge({ blockers: [{ kind: "checks", failing: [], pending: ["build"] }], auto: { allowed: false, canEnable: false, canDisable: false } }));
    show();
    expect(screen.queryByRole("button", { name: "自動マージを入れる" })).toBeNull();
    expect(screen.getByRole("link", { name: "GitHub で開く" })).toBeTruthy();
    expect(screen.queryByText(/自動マージが許されていません/)).toBeNull();
  });

  it("puts one that still waits in the merge queue, which takes no method and deletes no branch", async () => {
    mergeable(merge({ queue: true, blockers: [{ kind: "checks", failing: [], pending: ["build"] }] }));
    show();
    expect(why("チェックを待っています")).toBe("build が終わると、マージできます");
    expect(screen.queryByRole("button", { name: "マージの方法を選ぶ" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "マージキューに入れる…" }));
    expect(why("マージキューに入れますか？")).toBe("ここでは元に戻せません");
    await userEvent.click(screen.getByRole("button", { name: "マージキューに入れる" }));
    expect(writes()).toMatchObject([{ action: "merge", method: "squash", deleteBranch: false }]);
  });

  it("says it is in the merge queue", () => {
    mergeable(merge({ queue: true, queued: true }));
    show();
    expect(why("マージキューに入っています")).toBe("順番が来ると、GitHub がマージします");
    expect(screen.queryAllByRole("button")).toEqual([]);
  });

  it("shows the auto-merge that is on, and turns it off", async () => {
    mergeable(merge({ blockers: [{ kind: "checks", failing: [], pending: ["build"] }], auto: { allowed: true, canEnable: false, canDisable: true, on: { method: "rebase" } } }));
    show();
    expect(why("自動マージが入っています")).toBe("Rebase・条件がそろうと、GitHub がマージします");
    expect(screen.queryByRole("button", { name: "マージする…" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "自動マージをやめる" }));
    expect(writes()).toMatchObject([{ op: "merge", action: "cancel-auto" }]);
  });

  it("says that checks that are not required failed, and still merges", () => {
    mergeable(merge({ unstable: ["lint"] }));
    show();
    expect(why("マージできます")).toBe("必須でないチェック lint が通っていません・Squash・ブランチは残す");
    expect(screen.getByRole("button", { name: "マージする…" })).toHaveProperty("disabled", false);
  });

  it("says it cannot be merged when the repository allows no method", () => {
    mergeable(merge({ methods: [], preferred: undefined }));
    show();
    expect(why("マージできません")).toBe("この repo では、どのマージの方法も許されていません");
    expect(screen.getByRole("link", { name: "GitHub で開く" })).toBeTruthy();
  });

  it("offers to read again while GitHub has not worked out whether it merges", async () => {
    mergeable(merge({ blockers: [{ kind: "unknown" }] }));
    show();
    expect(screen.getByText("マージできるかを確かめています")).toBeTruthy();
    await userEvent.click(screen.getByRole("button", { name: "読み直す" }));
    expect(sdk.reload).toHaveBeenCalledWith("read");
  });

  it("says GitHub is still working it out as one reason among the others, and offers GitHub rather than reading again", () => {
    // Reading again is offered only while that is all it waits for: the other reasons need GitHub or a person anyway.
    mergeable(merge({ blockers: [{ kind: "unknown" }, { kind: "checks", failing: [], pending: ["build"] }] }));
    show();
    expect(why("マージできません")).toBe("GitHub がマージできるかを確かめています・build が終わっていません");
    expect(screen.queryByText("マージできるかを確かめています")).toBeNull();
    expect(screen.queryByRole("button", { name: "読み直す" })).toBeNull();
    // Auto-merge waits only for what GitHub merges once done, and a merge GitHub has not worked out is not one.
    expect(screen.queryByRole("button", { name: "自動マージを入れる" })).toBeNull();
    expect(screen.getByRole("link", { name: "GitHub で開く" })).toBeTruthy();
    cleanup();
    mergeable(merge({ queue: true, blockers: [{ kind: "conflict" }, { kind: "unknown" }] }));
    show();
    expect(why("マージできません")).toBe("main と衝突しています・GitHub がマージできるかを確かめています");
    expect(screen.queryByRole("button", { name: "読み直す" })).toBeNull();
    expect(screen.queryByRole("button", { name: "マージキューに入れる…" })).toBeNull();
    expect(screen.getByRole("link", { name: "GitHub で開く" })).toBeTruthy();
  });

  it("colors the mark of the state with the accent only when it can be merged or auto-merge is on, and grays it otherwise", async () => {
    const toneOf = (m: PullMerge, title: string) => {
      cleanup();
      mergeable(m);
      show();
      return tone(title);
    };
    const pending: MergeBlocker = { kind: "checks", failing: [], pending: ["build"] };

    expect(toneOf(merge(), "マージできます")).toBe("accent");
    // The question that comes before the merge is still of one that can be merged.
    await userEvent.click(screen.getByRole("button", { name: "マージする…" }));
    expect(tone("Squash でマージしますか？")).toBe("accent");
    expect(toneOf(merge({ queue: true }), "マージできます")).toBe("accent");
    expect(toneOf(merge({ blockers: [pending], auto: { allowed: true, canEnable: false, canDisable: true, on: { method: "squash" } } }), "自動マージが入っています")).toBe("accent");

    expect(toneOf(merge({ blockers: [{ kind: "draft" }] }), "マージできません")).toBe("gray");
    expect(toneOf(merge({ blockers: [pending] }), "チェックを待っています")).toBe("gray");
    expect(toneOf(merge({ queue: true, blockers: [pending] }), "チェックを待っています")).toBe("gray");
    expect(toneOf(merge({ queue: true, blockers: [{ kind: "review", decision: "review_required" }] }), "マージできません")).toBe("gray");
    expect(toneOf(merge({ queue: true, queued: true }), "マージキューに入っています")).toBe("gray");
    expect(toneOf(merge({ blockers: [{ kind: "unknown" }] }), "マージできるかを確かめています")).toBe("gray");
    expect(toneOf(merge({ methods: [], preferred: undefined }), "マージできません")).toBe("gray");
  });

  it("grays the mark when the head moved after the question", async () => {
    mergeable(merge());
    const { rerender } = show();
    await userEvent.click(screen.getByRole("button", { name: "マージする…" }));
    mergeable(merge({ headOid: "def5678" }));
    rerender(itemScreen(pull(), <Merge.View />));
    expect(tone("確認のあとに、head のブランチに push がありました")).toBe("gray");
  });

  it("shows an error of the read with a button that reads again", async () => {
    respond({ read: { error: "gh: HTTP 502" } });
    show();
    expect(screen.getByRole("alert").textContent).toContain("gh: HTTP 502");
    await userEvent.click(screen.getByRole("button", { name: "読み直す" }));
    expect(sdk.reload).toHaveBeenCalledWith("read");
  });
});

describe("the dialog that removes the worktree of a merged pull request", () => {
  it("closes on a press that begins and ends on the backdrop, and not on one that begins inside (selecting the folder)", async () => {
    const worktree = { path: "/work/app-12", repo: "/work/app", branch: "feat/12-merge", github, sessions: [] };
    reads({ items: { data: { pulls: [{ kind: "pulls", number: 12, title: "マージを足す", state: "merged", url: "" }], at: 0 } } });
    renderItem(pull({ state: "merged" }), <Merged.View />, worktree);
    await userEvent.click(screen.getByRole("button", { name: "worktree とセッションを削除…" }));
    // A press on the backdrop is a press on the dialog itself.
    const dialog = screen.getByRole("dialog", { name: "worktree とセッションを削除" });
    fireEvent.pointerDown(screen.getByText("/work/app-12"));
    fireEvent.click(dialog);
    expect(screen.queryByRole("dialog")).toBeTruthy();
    fireEvent.pointerDown(dialog);
    fireEvent.click(dialog);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("says why removing it without asking did not, as the worktree's items have it", () => {
    const worktree = { path: "/work/app-12", repo: "/work/app", branch: "feat/12-merge", github, sessions: [] };
    const notRemoved = { problem: "未コミットの変更が 2 件あります。", at: 0 };
    reads({ items: { data: { pulls: [{ kind: "pulls", number: 12, title: "マージを足す", state: "merged", url: "" }], at: 0, notRemoved } } });
    renderItem(pull({ state: "merged" }), <Merged.View />, worktree);
    expect(screen.getByRole("alert").textContent).toBe("自動では削除しませんでした：未コミットの変更が 2 件あります。");
  });
});
