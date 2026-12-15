// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Another repository's issues and pull requests in the worktree's screen of one (src/web/item/open.ts): the screen
// opened by its ref reads and changes that repository's, its links open theirs there, and the worktree's tabs stay.
import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Params, WorktreeInfo } from "@gasho/plugin-sdk";
import { machine, respond, sdk } from "../../test/sdk.tsx";
import type { IssueRef } from "../src/daemon/ops/sub-issues.ts";
import type { GitHubItemDetail, ItemSummary, WorktreeItems } from "../src/types.ts";
import { itemParams, refParam } from "../src/web/item/open.ts";
import Hovercard from "../src/web/item/sections/hovercard.tsx";
import Links from "../src/web/item/sections/links.tsx";
import { ItemView } from "../src/web/item/view.tsx";
import { useItemTabs } from "../src/web/tabs.ts";
import { detail, fill, github, REPO, renderItem, writes } from "./render.tsx";

const OTHER = "4rtofl/other";
const worktree: WorktreeInfo = { path: "/work/app", branch: "feat/12-x", github, sessions: [] };

const otherIssue = (over: Partial<GitHubItemDetail> = {}) => detail({ number: 7, url: `https://github.com/${OTHER}/issues/7`, ...over });

const summary = (kind: ItemSummary["kind"], number: number): ItemSummary => ({ kind, number, title: "t", state: "open", url: `https://github.com/${REPO}/issues/${number}` });

/** The reads of the daemon part by operation; `item` answers every number with `item`. */
const answer = (byOp: { item?: GitHubItemDetail; items?: WorktreeItems; news?: unknown; "sub-issues"?: unknown }) =>
  respond({ read: (p: { op: string }) => (p.op in byOp ? { data: byOp[p.op as keyof typeof byOp] } : undefined) });

/** The params of the reads of `op` the screen was drawn with. */
const readsOf = (op: string) => sdk.request.mock.calls.map(([t]) => t.params as { op: string }).filter((p) => p.op === op);

const showItem = (params: Params) => render(<ItemView machine={machine()} worktree={worktree} params={params} />);

describe("the params of an issue's or pull request's screen", () => {
  it("are the worktree tab's for the worktree's repository, and a ref for another one", () => {
    expect(itemParams({ repo: "4rtofl/App", kind: "pulls", number: 8 }, REPO)).toEqual({ kind: "pulls", number: "8" });
    expect(itemParams({ repo: OTHER, kind: "issues", number: 8 }, REPO)).toEqual({ kind: "issues", ref: `${OTHER}#8` });
    // A #number of a text, whose kind is not known.
    expect(itemParams({ repo: OTHER, number: 8 }, REPO)).toEqual({ ref: `${OTHER}#8` });
    expect(itemParams({ repo: REPO, number: 8 }, undefined)).toEqual({ ref: `${REPO}#8` });
  });

  it("take only owner/name#number as the ref", () => {
    expect(refParam(`${OTHER}#7`)).toEqual({ repo: OTHER, number: 7 });
    for (const bad of ["other#7", `${OTHER}#0`, `${OTHER}#x`, `${OTHER}/x#7`, `-o/r#7`, `${OTHER}#1234567890`]) expect(refParam(bad)).toBeUndefined();
  });
});

describe("the screen of one issue or pull request", () => {
  it("opens the worktree's repository's number when no ref is given", () => {
    answer({ item: detail() });
    showItem({ kind: "issues", number: "12" });
    expect(readsOf("item").at(-1)).toMatchObject({ repo: REPO, kind: "issues", number: 12 });
    expect(screen.getByText(`Issue #12 · ${REPO}`)).toBeTruthy();
    expect(screen.getByRole("link", { name: "GitHub" }).getAttribute("href")).toBe(`https://github.com/${REPO}/issues/12`);
  });

  it("reads another repository's by its ref, links its page on GitHub, and sends a comment to it", async () => {
    answer({ item: otherIssue() });
    showItem({ kind: "issues", ref: `${OTHER}#7` });
    expect(readsOf("item").at(-1)).toMatchObject({ repo: OTHER, kind: "issues", number: 7 });
    expect(screen.getByText(`Issue #7 · ${OTHER}`)).toBeTruthy();
    expect(screen.getByRole("link", { name: "GitHub" }).getAttribute("href")).toBe(`https://github.com/${OTHER}/issues/7`);

    const box = screen.getByRole("textbox", { name: "新しいコメント" });
    await fill(box, "見ました");
    fireEvent.keyDown(box, { key: "Enter", metaKey: true });
    expect(writes()).toEqual([expect.objectContaining({ op: "comment", repo: OTHER, kind: "issues", number: 7, body: "見ました" })]);
  });

  it("keeps what was typed for a number while a link opened another, and shows it again on going back", async () => {
    respond({ read: (p: { op: string; number?: number }) => (p.op === "item" ? { data: p.number === 7 ? otherIssue() : detail() } : undefined) });
    const { rerender } = showItem({ kind: "issues", number: "12" });
    const box = () => screen.getByRole("textbox", { name: "新しいコメント" }) as HTMLTextAreaElement;
    await fill(box(), "書きかけ");
    const show = (params: Params) => rerender(<ItemView machine={machine()} worktree={worktree} params={params} />);
    show({ ref: `${OTHER}#7` });
    expect(screen.getByText(`Issue #7 · ${OTHER}`)).toBeTruthy();
    expect(box().value).toBe("");
    show({ kind: "issues", number: "12" });
    expect(box().value).toBe("書きかけ");
  });

  it("says that a ref other than owner/name#number is wrong, and reads nothing", () => {
    answer({ item: otherIssue() });
    showItem({ kind: "issues", ref: "other#7" });
    expect(screen.getByText("番号が正しくありません。")).toBeTruthy();
    expect(readsOf("item")).toEqual([]);
  });

  it("shows a number of a text as the kind it is, without saying it was asked as another", () => {
    answer({ item: otherIssue({ kind: "pulls", number: 8, url: `https://github.com/${OTHER}/pull/8` }) });
    showItem({ ref: `${OTHER}#8` });
    expect(screen.getByText(`Pull request #8 · ${OTHER}`)).toBeTruthy();
    expect(screen.queryByText(/として出しています/)).toBeNull();
  });

  it("opens the parent in the worktree's repository by its number, and a sub-issue of the screen's repository by its ref", async () => {
    const ref = (repo: string, number: number, title: string): IssueRef => ({ repo, number, title, state: "open", url: `https://github.com/${repo}/issues/${number}` });
    answer({ item: otherIssue(), "sub-issues": { parent: ref(REPO, 166, "親の作業"), children: [ref(OTHER, 9, "子の作業")] } });
    showItem({ kind: "issues", ref: `${OTHER}#7` });
    await userEvent.click(screen.getByRole("link", { name: /親の作業/ }));
    expect(sdk.nav.openWorktreeView).toHaveBeenLastCalledWith("item", { kind: "issues", number: "166" }, undefined);
    // The screen's repository's shows by its number alone.
    await userEvent.click(screen.getByRole("link", { name: /#9\s*子の作業/ }));
    expect(sdk.nav.openWorktreeView).toHaveBeenLastCalledWith("item", { kind: "issues", ref: `${OTHER}#9` }, undefined);
  });

  it("leaves the news of the worktree's tab of the same number, and tells what it showed of the other repository's", () => {
    answer({ item: otherIssue(), items: { named: summary("issues", 7), pulls: [], added: [], missing: [], at: 0 }, news: { "7": { comments: 2, reviews: 0, checks: 0 } } });
    function Tabs() {
      const tabs = useItemTabs({ machine: machine(), worktree, daemon: { ready: true } });
      return (
        <ul>
          {tabs.map((t) => (
            <li key={t.label}>{`${t.label}:${t.badge ?? ""}`}</li>
          ))}
        </ul>
      );
    }
    render(<Tabs />);
    showItem({ kind: "issues", ref: `${OTHER}#7` });
    expect(screen.getByText("#7:2")).toBeTruthy();
    expect(readsOf("seen").at(-1)).toMatchObject({ repo: OTHER, number: 7 });
  });
});

describe("the closing links", () => {
  it("open the pull requests that close an issue, and the issues a pull request closes, in the worktree's screen", async () => {
    respond({
      read: (p: { op: string; kind: string }) =>
        p.op !== "links"
          ? undefined
          : {
              data:
                p.kind === "issues"
                  ? { closedBy: [{ number: 3, title: "直す", state: "open", url: `https://github.com/${OTHER}/pull/3`, repo: OTHER }] }
                  : { closes: [{ number: 5, title: "不具合", state: "open", url: `https://github.com/${REPO}/issues/5`, manual: false, keyword: true }], open: [] },
            },
    });
    const { unmount } = renderItem(detail(), <Links.View />);
    await userEvent.click(screen.getByRole("link", { name: /4rtofl\/other#3/ }));
    expect(sdk.nav.openWorktreeView).toHaveBeenLastCalledWith("item", { kind: "pulls", ref: `${OTHER}#3` }, undefined);
    unmount();

    renderItem(detail({ kind: "pulls" }), <Links.View />);
    await userEvent.click(screen.getByRole("link", { name: /#5/ }));
    expect(sdk.nav.openWorktreeView).toHaveBeenLastCalledWith("item", { kind: "issues", number: "5" }, undefined);
  });
});

describe("a #number in the conversation", () => {
  const TEXT = "#5 と 4rtofl/other#9 と 4rtofl/App#6 と 64dda90 を見る";
  let at = 0;

  afterEach(() => {
    vi.restoreAllMocks();
    delete (document as { caretPositionFromPoint?: unknown }).caretPositionFromPoint;
  });

  /** The conversation with TEXT, and a click on the character `offset` of it (happy-dom has no layout: the place under the pointer is given). */
  const show = () => {
    respond({ read: (p: { op: string }) => (p.op === "items" ? { data: { pulls: [summary("pulls", 5)], added: [], missing: [], at: 0 } satisfies WorktreeItems } : undefined) });
    renderItem(
      detail(),
      <div>
        <article>
          <p>{TEXT}</p>
        </article>
        <Hovercard.View />
      </div>,
    );
    const text = screen.getByText(TEXT).firstChild as Text;
    Object.assign(document, { caretPositionFromPoint: () => ({ offsetNode: text, offset: at }) });
    vi.spyOn(Range.prototype, "getClientRects").mockReturnValue([new DOMRect(0, 0, 100, 20)] as unknown as DOMRectList);
    return (ref: string, init: MouseEventInit = {}) => {
      at = TEXT.indexOf(ref) + 1;
      fireEvent.click(text.parentElement as HTMLElement, { clientX: 10, clientY: 10, ...init });
    };
  };

  it("opens its issue or pull request in the worktree's screen, a commit's hash on GitHub", () => {
    const opened = vi.spyOn(window, "open").mockReturnValue(null);
    const click = show();
    // The worktree's pull request: as its tab, with its kind.
    click("#5");
    expect(sdk.nav.openWorktreeView).toHaveBeenLastCalledWith("item", { kind: "pulls", number: "5" }, undefined);
    click("4rtofl/other#9");
    expect(sdk.nav.openWorktreeView).toHaveBeenLastCalledWith("item", { ref: `${OTHER}#9` }, undefined);
    click("4rtofl/App#6");
    expect(sdk.nav.openWorktreeView).toHaveBeenLastCalledWith("item", { number: "6" }, undefined);
    click("64dda90");
    expect(opened).toHaveBeenLastCalledWith(`https://github.com/${REPO}/commit/64dda90`, "_blank", "noopener,noreferrer");
    // With ⌘, in a new tab of the browser.
    click("4rtofl/other#9", { metaKey: true });
    expect(opened).toHaveBeenLastCalledWith("/worktree/item?ref=4rtofl%2Fother%239", "_blank", "noopener");
    expect(sdk.nav.openWorktreeView).toHaveBeenCalledTimes(3);
  });
});
