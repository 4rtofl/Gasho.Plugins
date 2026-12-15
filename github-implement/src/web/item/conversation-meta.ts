// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the conversation reads of the body, the comments and the reviews besides the item (the operation "comments"): the
// node ids that the changes name them by, which comments bots wrote and which ones gh's login may change, the
// reactions, and the people's pictures (avatar.tsx, which the assignees and reviewers show too). They share one read;
// comments.tsx reads it again after a change.
import { useRequest } from "@gasho/plugin-sdk";
import type { ConversationMeta } from "../../daemon/ops/comments.ts";
import { readOp } from "../daemon.ts";
import { useRefreshOptions } from "../tabs.ts";
import { useItem } from "./context.tsx";

export function useConversationMeta() {
  const { machine, where } = useItem();
  return useRequest<ConversationMeta>(readOp(machine, "comments", { repo: where.repo, number: where.number, kind: where.kind }), useRefreshOptions());
}
