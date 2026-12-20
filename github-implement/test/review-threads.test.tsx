// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The threads of comments on lines of the code under the reviews of the conversation: the file and its lines, the diff,
// the first comment and its replies; resolved and outdated ones folded and marked; a review of replies only, one line.
import { act, fireEvent, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { ConversationMeta, ReviewMeta } from "../src/daemon/ops/comments.ts";
import type { ReviewThread } from "../src/daemon/threads.ts";
import type { GitHubReview } from "../src/types.ts";
import Conversation from "../src/web/item/tabs/conversation.tsx";
import { detail, reads, renderItem } from "./render.tsx";

const comment = (n: number, author: string, body: string) => ({ url: `https://github.com/4rtofl/app/pull/12#discussion_r${n}`, author, createdAt: `2026-11-18T1${n}:00:00Z`, body });

const thread = (over: Partial<ReviewThread> = {}): ReviewThread => ({
  path: "src/a.ts",
  line: 12,
  resolved: false,
  outdated: false,
  diff: [
    { kind: "del", old: 11, text: "const a = 1;" },
    { kind: "add", new: 11, text: "const a = 2;" },
    { kind: "same", old: 12, new: 12, text: "export { a };" },
  ],
  comments: [comment(1, "4rna-y", "ここは 2 にしますか？"), comment(3, "totosuki", "はい、2 にしました。")],
  more: 0,
  ...over,
});

const review = (id: string, over: Partial<GitHubReview> = {}): GitHubReview => ({ id, author: "4rna-y", submittedAt: "2026-11-18T11:30:00Z", state: "commented", body: "", ...over });

const read = (reviews: GitHubReview[], metas: Partial<ReviewMeta>[]) => {
  const conversation: ConversationMeta = {
    id: "PR_1",
    reactions: [],
    comments: [],
    reviews: metas.map((m, i) => ({ id: reviews[i]?.id ?? "", reactions: [], lineComments: 0, threads: [], replies: [], ...m })),
    avatars: {},
  };
  reads({ comments: { data: conversation } });
  return conversation;
};

const show = (reviews: GitHubReview[], metas: Partial<ReviewMeta>[]) => {
  read(reviews, metas);
  renderItem(detail({ kind: "pulls", reviews }), <Conversation.View />);
};

const card = (who: string) => screen.getAllByRole("article").find((a) => a.textContent?.includes(`${who} がレビュー`))!;

describe("the comments on lines of the code under a review", () => {
  it("show each thread's file, lines and diff, and its first comment with the replies under it, oldest first", () => {
    show([review("PRR_1")], [{ lineComments: 2, threads: [thread(), thread({ path: "src/b.ts", startLine: 3, line: 5, comments: [comment(2, "4rna-y", "名前を変えますか？")], more: 2 }), thread({ path: "src/c.ts", line: 7, old: true, comments: [comment(4, "4rna-y", "消してよいですか？")] })], url: "https://github.com/4rtofl/app/pull/12#pullrequestreview-1" }]);
    const first = screen.getByRole("region", { name: "src/a.ts の12 行目" });
    expect(within(first).getByRole("table", { name: "差分" }).textContent).toContain("const a = 2;");
    const texts = within(first)
      .getAllByRole("listitem")
      .map((li) => li.textContent);
    expect(texts).toHaveLength(2);
    expect(texts[0]).toContain("ここは 2 にしますか？");
    expect(texts[1]).toContain("はい、2 にしました。");
    const range = screen.getByRole("region", { name: "src/b.ts の3〜5 行目" });
    // One on lines the diff takes away has the old file's numbers.
    expect(screen.getByRole("region", { name: "src/c.ts の7 行目（変更前）" })).toBeTruthy();
    // The replies past those read are on GitHub, from the thread's first comment.
    expect(range.textContent).toContain("ほかの返信 2 件は");
    expect(within(range).getByRole("link", { name: "GitHub" }).getAttribute("href")).toBe(comment(2, "4rna-y", "").url);
    // The count and the link to GitHub stay.
    expect(card("4rna-y").textContent).toContain("コードの行に 2 件");
    expect(within(card("4rna-y")).getByRole("link", { name: /GitHub で読む/ }).getAttribute("href")).toBe("https://github.com/4rtofl/app/pull/12#pullrequestreview-1");
  });

  it("say so of a comment without text and of one hidden on GitHub", () => {
    show([review("PRR_1")], [{ lineComments: 3, threads: [thread({ comments: [comment(1, "4rna-y", "ここは 2 にしますか？"), comment(3, "totosuki", "  "), { ...comment(5, "bot", ""), minimized: true }] })] }]);
    const texts = within(screen.getByRole("region", { name: "src/a.ts の12 行目" }))
      .getAllByRole("listitem")
      .map((li) => li.textContent);
    expect(texts[1]).toContain("（本文なし）");
    expect(texts[2]).toContain("GitHub で非表示にされたコメントです。");
  });

  it("fold a resolved or outdated thread at first, marked so, and open it on a press of its header", () => {
    show([review("PRR_1")], [{ lineComments: 2, threads: [thread({ resolved: true }), thread({ path: "src/b.ts", outdated: true })] }]);
    const resolved = screen.getByRole("region", { name: "src/a.ts の12 行目" });
    const outdated = screen.getByRole("region", { name: "src/b.ts の12 行目" });
    expect(resolved.textContent).toContain("解決済み");
    expect(outdated.textContent).toContain("古いコード");
    for (const t of [resolved, outdated]) {
      expect(within(t).queryByRole("table")).toBeNull();
      expect(t.textContent).not.toContain("ここは 2 にしますか？");
    }
    // Named after its thread whether open or not, which aria-expanded says.
    const fold = within(resolved).getByRole("button", { name: "src/a.ts の12 行目" });
    expect(fold.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(fold);
    expect(fold.getAttribute("aria-expanded")).toBe("true");
    expect(resolved.textContent).toContain("ここは 2 にしますか？");
    expect(outdated.textContent).not.toContain("ここは 2 にしますか？");
  });

  it("fold an open thread that a read again finds resolved", () => {
    show([review("PRR_1")], [{ lineComments: 2, threads: [thread()] }]);
    const t = screen.getByRole("region", { name: "src/a.ts の12 行目" });
    expect(within(t).getByRole("button").getAttribute("aria-expanded")).toBe("true");
    act(() => void read([review("PRR_1")], [{ lineComments: 2, threads: [thread({ resolved: true })] }]));
    expect(t.textContent).toContain("解決済み");
    expect(within(t).getByRole("button").getAttribute("aria-expanded")).toBe("false");
  });

  it("show a review of replies only in threads that other reviews show as one line that names their files, with a link to each on GitHub", () => {
    show(
      [review("PRR_1"), review("PRR_2", { author: "totosuki", submittedAt: "2026-11-18T13:00:00Z" })],
      [{ lineComments: 1, threads: [thread()] }, { lineComments: 1, replies: [{ path: "src/a.ts", url: comment(3, "totosuki", "").url, review: "PRR_1" }] }],
    );
    const line = screen.getByText(/が行へのコメントに返信/).closest("li")!;
    expect(line.textContent).toContain("src/a.ts");
    expect(within(line).getByRole("link", { name: /GitHub で読む/ }).getAttribute("href")).toBe(comment(3, "totosuki", "").url);
    expect(screen.getAllByRole("article").map((a) => a.textContent)).not.toContainEqual(expect.stringContaining("totosuki がレビュー"));
    // Shown once, in its thread.
    expect(screen.getAllByText("はい、2 にしました。")).toHaveLength(1);
  });

  it("keep the card of a review of replies only when some of its comments are in no thread read", () => {
    // Its 2 comments, of which the one in a thread past the latest 100 (or left out for their size) is not read.
    show(
      [review("PRR_1"), review("PRR_2", { author: "totosuki", submittedAt: "2026-11-18T13:00:00Z" })],
      [{ lineComments: 1, threads: [thread()] }, { lineComments: 2, replies: [{ path: "src/a.ts", url: comment(3, "totosuki", "").url, review: "PRR_1" }] }],
    );
    expect(screen.queryByText(/が行へのコメントに返信/)).toBeNull();
    expect(card("totosuki").textContent).toContain("コードの行に 2 件");
  });

  it("keep the card of a review of replies only when the review its thread is under is left out of the item", () => {
    const url = "https://github.com/4rtofl/app/pull/12#pullrequestreview-2";
    show(
      [review("PRR_2", { author: "totosuki" })],
      [
        { lineComments: 1, replies: [{ path: "src/a.ts", url: comment(3, "totosuki", "").url, review: "PRR_1" }], url },
        { id: "PRR_1", lineComments: 1, threads: [thread()] },
      ],
    );
    expect(screen.queryByText(/が行へのコメントに返信/)).toBeNull();
    expect(card("totosuki").textContent).toContain("コードの行に 1 件");
    expect(within(card("totosuki")).getByRole("link", { name: /GitHub で読む/ }).getAttribute("href")).toBe(url);
  });

  it("leave a review without them as it was", () => {
    show([review("PRR_1", { state: "approved", body: "よさそうです" }), review("PRR_2", { author: "totosuki", state: "changes_requested" })], [{}, {}]);
    expect(card("4rna-y").textContent).toContain("よさそうです");
    expect(card("totosuki").textContent).toContain("（本文なし）");
    expect(screen.queryByText(/コードの行に/)).toBeNull();
    expect(screen.queryByRole("region", { name: /行目/ })).toBeNull();
  });
});
