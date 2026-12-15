// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// A worktree's issues and pull requests: { repo, branch?, worktree, repoDir?, fresh? } → WorktreeItems, with why it was
// not removed without asking once merged. `repoDir` is the folder of the worktree's main worktree, where its HEAD is
// found (head.ts). It also writes down that Gasho showed the worktree, so that the background reads it again.
import { current, gh, maxAge, readItems } from "../core.ts";
import { branchArg, repoArg, worktreeArg } from "../gh.ts";
import { listedWorktree } from "../head.ts";
import type { Op } from "../op.ts";

export default {
  kind: "read",
  async run(p, ctx) {
    const repo = repoArg(p.repo);
    const branch = branchArg(p.branch);
    const worktree = worktreeArg(p.worktree);
    const repoDir = typeof p.repoDir === "string" ? p.repoDir : undefined;
    const kept = await current().seen(worktree, repo, branch, Date.now(), repoDir);
    const head = branch ? (await listedWorktree(ctx, worktree, repoDir))?.head : undefined;
    const items = await gh("read the items of a worktree", () => readItems(ctx, repo, branch, maxAge(p), head), ctx);
    return kept.notRemoved ? { ...items, notRemoved: kept.notRemoved } : items;
  },
} satisfies Op;
