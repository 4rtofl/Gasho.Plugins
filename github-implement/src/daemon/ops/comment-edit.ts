// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// A comment's new text: { repo, id, body, was?, kind?, number? }, with the comment's node id (ops/comments.ts).
// `was` ({ bodyHash }) is the hash of the comment the screen's change started from (edit-was.ts): the comment is read
// again first, and the change refused when it is no longer that, as saving would undo what changed since (a press of a
// task list's checkbox on a comment edited elsewhere). `kind` and `number`, of the item, are needed with it.
import { PluginError } from "@gasho/plugin-sdk/daemon";
import { TEXT_HASH, textHash } from "../../edit-was.ts";
import { gh, readDetail, withTextFile, type Ctx } from "../core.ts";
import { kindArg, numberArg, repoArg, str, textArg } from "../gh.ts";
import type { Op } from "../op.ts";
import { nodeIdArg } from "./comments.ts";

const MUTATION = "mutation($id: ID!, $body: String!) { updateIssueComment(input: { id: $id, body: $body }) { issueComment { id } } }";
const BODY = "query($id: ID!) { node(id: $id) { ... on IssueComment { body } } }";

/** `bodyFile`: a file with the comment (withTextFile), which gh api reads for a field given as -F <field>=@<file>. */
export const commentEditArgs = (id: string, bodyFile: string): string[] => ["api", "graphql", "-f", `query=${MUTATION}`, "-f", `id=${id}`, "-F", `body=@${bodyFile}`];

/** GitHub's text of the comment now (1 point). */
export const commentBodyArgs = (id: string): string[] => ["api", "graphql", "-f", `query=${BODY}`, "-f", `id=${id}`];

function wasArg(v: unknown): string | undefined {
  if (v === undefined) return undefined;
  const hash = (v as { bodyHash?: unknown } | null)?.bodyHash;
  if (typeof hash !== "string" || !TEXT_HASH.test(hash)) throw new PluginError("変える前のコメントの指定が正しくありません。");
  return hash;
}

async function checkUnchanged(ctx: Ctx, repo: string, id: string, bodyHash: string, p: Record<string, unknown>): Promise<void> {
  const kind = kindArg(p.kind);
  const number = numberArg(p.number);
  const out = await gh("read a comment", () => ctx.github.read(commentBodyArgs(id), { repo, maxAgeSeconds: 0 }), ctx);
  const now = str((JSON.parse(out.stdout) as { data?: { node?: { body?: unknown } | null } }).data?.node?.body);
  if (now !== undefined && textHash(now) === bodyHash) return;
  // The screen reads the item again after a refusal: made fresh here, that read shows the comment as it is now.
  await gh(`read ${kind} #${number}`, () => readDetail(ctx, repo, kind, number, { fresh: true }), ctx).catch(() => undefined);
  throw new PluginError(
    now === undefined
      ? "GitHub でコメントが見つかりませんでした。消されたかもしれません。保存していません。"
      : "画面に読み込んだあとに、GitHub でコメントが変わりました。保存していません。読み直したコメントを確かめてください。",
  );
}

export default {
  kind: "write",
  async run(p, ctx) {
    const repo = repoArg(p.repo);
    const id = nodeIdArg(p.id);
    const body = textArg(p.body, "コメント", 65_536);
    if (!body.trim()) throw new PluginError("コメントを空にはできません。消すときは削除してください。");
    const was = wasArg(p.was);
    if (was !== undefined) await checkUnchanged(ctx, repo, id, was, p);
    await gh("edit a comment", () => withTextFile(body, (file) => ctx.github.write(commentEditArgs(id, file), { repo })), ctx);
    return { ok: true };
  },
} satisfies Op;
