// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The people's pictures left of their names: the assignees, the reviewers, and who wrote the body, a comment or a
// review. Without a picture, or when it does not load, the name shows alone as before.
import { fireEvent, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { ConversationMeta } from "../src/daemon/ops/comments.ts";
import type { RepoMeta } from "../src/types.ts";
import Assignees from "../src/web/item/sections/assignees.tsx";
import Reviewers from "../src/web/item/sections/reviewers.tsx";
import Conversation from "../src/web/item/tabs/conversation.tsx";
import { detail, reads, renderItem } from "./render.tsx";

const pic = (who: string) => `https://avatars.githubusercontent.com/u/${who}?s=40&v=4`;

const read = (avatars: Record<string, string>) => {
  const conversation: ConversationMeta = { id: "PR_1", reactions: [], comments: [], reviews: [], avatars };
  const repo: RepoMeta = { labels: [], assignable: [] };
  reads({ comments: { data: conversation }, meta: { data: repo } });
};

const pictures = () => [...document.querySelectorAll("img")];

/** The text `name` itself: in a reviewer's badge, the name is a text of the badge beside the picture. */
const textNode = (name: string): Node => {
  const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let n = walk.nextNode(); n; n = walk.nextNode()) if (n.textContent === name) return n;
  throw new Error(`${name} is not shown`);
};

/** The picture of `src`, which comes before the name `name`. */
const pictureBefore = (src: string, name: string) => {
  const img = pictures().find((i) => i.getAttribute("src") === src);
  expect(img).toBeTruthy();
  expect(img!.compareDocumentPosition(textNode(name)) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  return img!;
};

describe("the people's pictures", () => {
  it("show left of each assignee's name, and an assignee without one shows the name alone", () => {
    read({ "4rna-y": pic("4rna-y") });
    renderItem(detail({ assignees: ["4rna-y", "totosuki"] }), <Assignees.View />);
    pictureBefore(pic("4rna-y"), "4rna-y");
    expect(screen.getByText("totosuki")).toBeTruthy();
    expect(pictures()).toHaveLength(1);
  });

  it("show left of each reviewer's name, a team's too; one that does not load leaves the name alone", () => {
    read({ "4rna-y": pic("4rna-y"), "4rtofl/core": pic("core"), "uiux-auto-reviewer": pic("bot") });
    const reviewers = [
      { name: "4rna-y", state: "requested" as const },
      { name: "4rtofl/core", team: true as const, state: "requested" as const },
      { name: "uiux-auto-reviewer", state: "commented" as const },
    ];
    renderItem(detail({ kind: "pulls", reviewers }), <Reviewers.View />);
    pictureBefore(pic("4rna-y"), "4rna-y");
    pictureBefore(pic("core"), "4rtofl/core");
    const bot = pictureBefore(pic("bot"), "uiux-auto-reviewer");

    fireEvent.error(bot);
    expect(pictures().map((i) => i.getAttribute("src"))).toEqual([pic("4rna-y"), pic("core")]);
    expect(screen.getByText("uiux-auto-reviewer")).toBeTruthy();
  });

  it("show left of who wrote the body, a comment and a review", () => {
    read({ totosuki: pic("totosuki"), c1: pic("c1"), reviewer: pic("reviewer") });
    const item = detail({
      kind: "pulls",
      author: "totosuki",
      body: "本文",
      comments: [{ author: "c1", createdAt: "2026-11-18T11:00:00Z", body: "コメント", url: "https://github.com/4rtofl/app/pull/12#issuecomment-1" }],
      reviews: [{ id: "PRR_1", author: "reviewer", submittedAt: "2026-11-18T11:30:00Z", state: "approved", body: "よさそうです" }],
    });
    renderItem(item, <Conversation.View />);
    pictureBefore(pic("totosuki"), "totosuki");
    pictureBefore(pic("c1"), "c1");
    pictureBefore(pic("reviewer"), "reviewer");
  });

  it("are not shown before the conversation's read has them", () => {
    reads({ meta: { data: { labels: [], assignable: [] } } });
    renderItem(detail({ assignees: ["4rna-y"] }), <Assignees.View />);
    expect(pictures()).toHaveLength(0);
    expect(screen.getByText("4rna-y")).toBeTruthy();
  });

  it("are not taken from what every object has, for a login such as constructor", () => {
    read({});
    renderItem(detail({ assignees: ["constructor"] }), <Assignees.View />);
    expect(pictures()).toHaveLength(0);
    expect(screen.getByText("constructor")).toBeTruthy();
  });
});
