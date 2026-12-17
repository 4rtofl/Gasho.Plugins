// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The columns of an item's screen: a wide screen puts the reviewers, assignees, labels, projects, milestone and links in
// a right column, as GitHub does, which stays in view as the left one scrolls, and a narrow one keeps them in its one
// column, as they were before.
import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { machine, respond } from "../../test/sdk.tsx";
import type { GitHubItemDetail } from "../src/types.ts";
import { ItemView } from "../src/web/item/view.tsx";
import { detail, github, writes } from "./render.tsx";

const LABELS = /^(レビュアー|担当|ラベル|親と子|Project|マイルストーン|ブランチ|閉じる Issue|閉じる Pull request|親|sub-issue)$/;

/** The width the screen may take, in px: what its outer element measures. */
let width = 0;
/** What scrolls the screen, as Gasho's box under the worktree's tabs (none: the window), and its height in px. */
let scroller: HTMLElement | undefined;
let height = 0;
/** What a change of size calls: every ResizeObserver's callback. */
let resized = () => {};

beforeEach(() => {
  width = 0;
  scroller = undefined;
  height = 0;
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(() => ({ x: 0, y: 0, top: 0, left: 0, right: width, bottom: 0, width, height: 0, toJSON: () => ({}) }));
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockImplementation(function (this: HTMLElement) {
    return this === scroller ? height : 0;
  });
  const observers = new Set<() => void>();
  resized = () => observers.forEach((changed) => changed());
  vi.stubGlobal(
    "ResizeObserver",
    class {
      changed: () => void;
      constructor(changed: () => void) {
        this.changed = changed;
        observers.add(changed);
      }
      observe() {}
      disconnect() {
        observers.delete(this.changed);
      }
    },
  );
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

/** Draws the screen of `item` (in `scroller` when there is one), the daemon part reading `more` by op as well. */
const show = (item: GitHubItemDetail, more: Record<string, unknown> = {}) => {
  respond({ read: (p: { op: string }) => (p.op === "item" ? { data: item } : p.op in more ? { data: more[p.op] } : undefined) });
  const ui = <ItemView machine={machine()} worktree={{ path: "/work/app", github, sessions: [] }} params={{ kind: item.kind, number: String(item.number) }} />;
  render(ui, scroller ? { container: scroller } : {});
};

/** The labels of the rows and blocks in `el`, top to bottom. */
const labelsIn = (el: HTMLElement) => within(el).getAllByText(LABELS).map((e) => e.textContent);

const side = () => screen.queryByRole("complementary", { name: "担当・ラベルなど" });

const pull = detail({ kind: "pulls", assignees: ["amane"], reviewers: [{ name: "4rna-y", state: "requested" }], head: "feat/12-test", base: "main" });

describe("a wide screen", () => {
  beforeEach(() => {
    width = 1280;
  });

  it("puts a pull request's reviewers, assignees, labels, projects, milestone and closed issues in the right column", () => {
    show(pull);
    const right = side()!;
    expect(labelsIn(right)).toEqual(["レビュアー", "担当", "ラベル", "Project", "マイルストーン", "閉じる Issue"]);
    // The title, the state, the branches, the merge and the tabs stay in the left column.
    expect(labelsIn(document.body).filter((l) => !labelsIn(right).includes(l))).toEqual(["ブランチ"]);
    expect(within(right).queryByRole("region", { name: "マージ" })).toBeNull();
    expect(within(right).queryByRole("tablist")).toBeNull();
    expect(within(right).queryByRole("heading", { name: pull.title })).toBeNull();
    expect(screen.getByRole("region", { name: "マージ" })).toBeTruthy();
  });

  it("puts an issue's in the same order, without what only a pull request has", () => {
    show(detail({ assignees: ["amane"] }));
    const right = side()!;
    expect(labelsIn(right)).toEqual(["担当", "ラベル", "Project", "マイルストーン", "閉じる Pull request"]);
    expect(labelsIn(document.body).filter((l) => !labelsIn(right).includes(l))).toEqual(["親", "sub-issue"]);
  });

  it("adds, removes and changes them there as in one column", async () => {
    show(pull, { meta: { labels: [], assignable: ["amane", "totosuki"] }, milestones: [{ number: 3, title: "v2" }] });
    const right = within(side()!);
    const choose = async (picker: string, choice: string) => {
      await userEvent.click(right.getByRole("button", { name: picker }));
      await userEvent.click(within(screen.getByRole("dialog", { name: picker })).getByRole("button", { name: choice }));
    };
    await userEvent.click(right.getByRole("button", { name: "amane を担当から外す" }));
    await choose("担当を足す", "totosuki");
    await choose("マイルストーンを選ぶ", "v2");
    await userEvent.click(right.getByRole("button", { name: "4rna-y へのレビューの依頼を取り消す" }));
    await choose("レビューを頼む", "amane");
    expect(writes()).toEqual([
      expect.objectContaining({ op: "edit", removeAssignees: ["amane"] }),
      expect.objectContaining({ op: "edit", addAssignees: ["totosuki"] }),
      expect.objectContaining({ op: "milestone", milestone: 3 }),
      expect.objectContaining({ op: "reviewers", remove: ["4rna-y"] }),
      expect.objectContaining({ op: "reviewers", add: ["amane"] }),
    ]);
  });

  it("offers in the reviewers only the × of a request and the + that asks one more, and no review to send", () => {
    show(pull, { meta: { labels: [], assignable: ["amane"] } });
    const reviewers = within(within(side()!).getByRole("region", { name: "レビュアー" }));
    expect(reviewers.getAllByRole("button")).toEqual([
      reviewers.getByRole("button", { name: "4rna-y へのレビューの依頼を取り消す" }),
      reviewers.getByRole("button", { name: "レビューを頼む" }),
    ]);
  });

  it("makes the right column no taller than what scrolls the screen, leaving 1rem above and below it, as that changes", () => {
    scroller = document.body.appendChild(document.createElement("div"));
    scroller.style.overflowY = "auto";
    height = 800;
    show(pull);
    expect(side()!.style.maxHeight).toBe("calc(800px - 2rem)");
    height = 600;
    act(() => resized());
    expect(side()!.style.maxHeight).toBe("calc(600px - 2rem)");
  });
});

describe("a narrow screen", () => {
  it("keeps every row in one column, the reviewers under them", () => {
    width = 900;
    show(pull);
    expect(side()).toBeNull();
    expect(labelsIn(document.body)).toEqual(["担当", "ラベル", "マイルストーン", "Project", "ブランチ", "閉じる Issue", "レビュアー"]);
  });

  it("takes two columns once it is made wide enough, and one again once narrow", () => {
    width = 900;
    show(pull);
    width = 1280;
    act(() => resized());
    expect(labelsIn(side()!)).toEqual(["レビュアー", "担当", "ラベル", "Project", "マイルストーン", "閉じる Issue"]);
    width = 1000;
    act(() => resized());
    expect(side()).toBeNull();
  });
});
