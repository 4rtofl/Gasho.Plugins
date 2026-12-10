// The columns of an item's screen: a wide screen puts the reviewers, assignees, labels, projects, milestone and links in
// a right column, as GitHub does, and a narrow one keeps them in its one column, as they were before.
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
let resized = () => {};

beforeEach(() => {
  width = 0;
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(() => ({ x: 0, y: 0, top: 0, left: 0, right: width, bottom: 0, width, height: 0, toJSON: () => ({}) }));
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(changed: () => void) {
        resized = changed;
      }
      observe() {}
      disconnect() {}
    },
  );
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const show = (item: GitHubItemDetail) => {
  respond({ read: (p: { op: string }) => (p.op === "item" ? { data: item } : undefined) });
  render(<ItemView machine={machine()} worktree={{ path: "/work/app", github, sessions: [] }} params={{ kind: item.kind, number: String(item.number) }} />);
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

  it("changes them there as in one column", async () => {
    show(pull);
    await userEvent.click(within(side()!).getByRole("button", { name: "amane を担当から外す" }));
    expect(writes()).toEqual([expect.objectContaining({ op: "edit", removeAssignees: ["amane"] })]);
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
