// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The reviewers of a pull request: one who reviewed (approved, asked for changes, commented, or had the review
// dismissed) can be asked again from their badge, as GitHub's sidebar offers, while the pull request is open.
import { act, cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import type { CallResult } from "@gasho/plugin-sdk";
import { answerCalls, machine, respond } from "../../test/sdk.tsx";
import type { GitHubReviewer } from "../src/daemon/detail/reviewers.ts";
import type { GitHubItemDetail, RepoMeta } from "../src/types.ts";
import Reviewers from "../src/web/item/sections/reviewers.tsx";
import { ItemView } from "../src/web/item/view.tsx";
import { detail, github, reads, renderItem, writes } from "./render.tsx";

const meta: RepoMeta = { labels: [], assignable: ["4rna-y", "yu1sh"] };

const reviewers: GitHubReviewer[] = [
  { name: "4rna-y", state: "requested" },
  { name: "yu1sh", state: "approved" },
  { name: "octocat", state: "changes_requested" },
  { name: "hubot", state: "commented" },
  { name: "monalisa", state: "dismissed" },
];
const reviewed = ["yu1sh", "octocat", "hubot", "monalisa"];

const pull = (over: Partial<GitHubItemDetail> = {}) => detail({ kind: "pulls", author: "totosuki", reviewers, ...over });

const show = (item = pull()) => {
  reads({ meta: { data: meta } });
  renderItem(item, <Reviewers.View />);
};

const region = () => within(screen.getByRole("region", { name: "レビュアー" }));
const askAgain = (name: string) => region().queryByRole("button", { name: `${name} にレビューを頼み直す` });

/** What the badge of `name` reads: the name, then where they stand. */
const badgeText = (name: string) => {
  const walk = document.createTreeWalker(screen.getByRole("region", { name: "レビュアー" }), NodeFilter.SHOW_TEXT);
  for (let n = walk.nextNode(); n; n = walk.nextNode()) if (n.textContent === name) return n.parentElement?.textContent;
  throw new Error(`${name} is not shown`);
};

describe("asking one who reviewed again", () => {
  it("is offered on the badge of each one who approved, asked for changes, commented or had the review dismissed, and not of one waiting", () => {
    show();
    for (const name of reviewed) expect(askAgain(name)).toBeTruthy();
    expect(askAgain("4rna-y")).toBeNull();
    // The × that takes a request back stays where it was.
    expect(region().getByRole("button", { name: "4rna-y へのレビューの依頼を取り消す" })).toBeTruthy();
  });

  it("is not offered on a closed or a merged pull request", () => {
    for (const state of ["closed", "merged"] as const) {
      show(pull({ state }));
      for (const name of reviewed) expect(askAgain(name)).toBeNull();
      cleanup();
    }
  });

  it("asks for the review, the badge reads 待ち once the pull request is read again, and the toast's Undo takes the request back", async () => {
    let item = pull({ reviewers: [{ name: "yu1sh", state: "approved" }] });
    respond({ read: (p: { op: string }) => (p.op === "item" ? { data: item } : p.op === "meta" ? { data: meta } : undefined) });
    // GitHub has the request after the write: it shows the reviewer as waiting, before their review.
    answerCalls({
      write: (p: { op: string; add?: string[] }) => {
        if (p.op === "reviewers" && p.add) item = pull({ reviewers: [{ name: "yu1sh", state: "requested" }] });
        return { ok: true, data: undefined };
      },
    });
    render(<ItemView machine={machine()} worktree={{ path: "/work/app", github, sessions: [] }} params={{ kind: "pulls", number: "12" }} />);
    expect(badgeText("yu1sh")).toBe("yu1sh承認");

    await userEvent.click(askAgain("yu1sh")!);
    expect(writes()).toEqual([expect.objectContaining({ op: "reviewers", number: 12, add: ["yu1sh"] })]);
    expect(await screen.findByText("yu1sh にレビューを頼みました")).toBeTruthy();
    expect(badgeText("yu1sh")).toBe("yu1sh待ち");
    expect(askAgain("yu1sh")).toBeNull();

    await userEvent.click(screen.getByRole("button", { name: "元に戻す" }));
    expect(writes()[1]).toEqual(expect.objectContaining({ op: "reviewers", number: 12, remove: ["yu1sh"] }));
  });

  it("cannot be pressed on any badge while a change is being sent, as the × and the + cannot", async () => {
    let sent: (r: CallResult<unknown>) => void = () => {};
    answerCalls({ write: new Promise<CallResult<unknown>>((r) => (sent = r)) });
    show();
    await userEvent.click(askAgain("yu1sh")!);
    for (const name of reviewed) expect(askAgain(name)).toHaveProperty("disabled", true);
    expect(region().getByRole("button", { name: "4rna-y へのレビューの依頼を取り消す" })).toHaveProperty("disabled", true);
    expect(region().getByRole("button", { name: "レビューを頼む" })).toHaveProperty("disabled", true);

    await act(async () => sent({ ok: true, data: undefined }));
    for (const name of reviewed) expect(askAgain(name)).toHaveProperty("disabled", false);
  });
});
