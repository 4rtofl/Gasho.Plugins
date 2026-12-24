// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The operations that change something: gh's arguments, the text it is given in a file, and what is refused before gh
// runs. In daemon.rs: how `rerun` waits, as the time stands still here, and the longest texts.
import assert from "node:assert/strict";
import crypto from "node:crypto";
import fsSync from "node:fs";
import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { execError } from "../../../test/daemon.ts";
import type { Scene, SceneAnswer, SceneCall, SceneRun } from "../../../test/samples.ts";
import { textHash } from "../../src/edit-was.ts";
import { FAILURES, github, HOUR, issueNode, MINUTE, NOW, read, SECOND, sha, text, write, type Raw } from "./github.ts";

// ---- the files of texts ----

// The daemon part puts a text into a folder of its own under the system's temporary one. In Rust it is a file of the
// data-dir, named by the row of UUIDs: the folder is given the same name here, and `replace` makes the paths alike.
const PREFIX = path.join(os.tmpdir(), "gasho-github-implement-");
const mkdtemp = fs.mkdtemp;
fs.mkdtemp = (async (prefix: string, ...rest: []) => {
  if (prefix !== PREFIX) return await mkdtemp(prefix, ...rest);
  const dir = `${prefix}${crypto.randomUUID()}`;
  await fs.mkdir(dir);
  return dir;
}) as typeof mkdtemp;
const replace = { [PREFIX]: "<data-dir>/text-", "/text.md": ".md" };

/** Answers a write that has a text in a file, once the file is seen to hold `body`. */
const holds =
  (body: string, answer: SceneAnswer = ""): SceneRun =>
  ({ args }) => {
    const marked = args.map((a) => /^(?:--body-file=|body=@)(.*)$/.exec(a)?.[1]).find((f) => f !== undefined) ?? "";
    const file = marked.replace("<data-dir>/text-", PREFIX).replace(/\.md$/, "/text.md");
    assert.equal(fsSync.readFileSync(file, "utf8"), body);
    return answer;
  };

// ---- helpers ----

const start: { start: true } = { start: true };
const gives = (op: string, params: Raw, answer: SceneAnswer | SceneRun = ""): SceneCall =>
  write(op, { repo: "o/r", ...params }, { run: typeof answer === "function" ? answer : () => answer });
const without = (o: Raw, key: string) => Object.fromEntries(Object.entries(o).filter(([k]) => k !== key));
/** `valid` with each of the values in turn that are wrong, or nearly; undefined takes the key away. */
const refused = (op: string, valid: Raw, wrong: Record<string, unknown[]>): SceneCall[] =>
  Object.entries(wrong).flatMap(([key, values]) => values.map((v) => write(op, v === undefined ? without(valid, key) : { ...valid, [key]: v }, { run: () => "{}" })));
const valueOf = (args: string[], name: string) => args.find((a) => a.startsWith(`${name}=`))?.slice(name.length + 1);

const ITEM = { repo: "o/r", kind: "issues", number: 7 };
const PULL = { repo: "o/r", number: 7 };
const WRONG = {
  repo: [undefined, null, "r", "--repo", "a/b/c"],
  number: [undefined, null, 0, 1.5, "7x", " 7 ", 1e9 + 1],
};
const WRONG_ITEM = { ...WRONG, kind: [undefined, null, "issue"] };
const FLAGS = [undefined, null, 0, "true"];

// ---- the title, the body, the assignees and the labels ----

const node = (over: Raw = {}): Raw => ({ number: 7, title: "題", url: "https://github.com/o/r/issues/7", state: "OPEN", body: "- [ ] 前\r\n- [x] 後 👍🏽", ...over });
const BODY = "- [ ] 前\r\n- [x] 後 👍🏽";
/** Answers the read before an edit, and the edit. */
const edits = (item: Raw, body?: string): SceneRun => (ran) => (ran.via === "github.write" ? (body === undefined ? "https://github.com/o/r/issues/7\n" : holds(body)(ran)) : github({ issue: { 7: item }, pull: { 7: item } })(ran));

const edit: Scene = {
  name: "edit",
  about: "the title, the body in a file, the assignees and the labels; an edit that started from another text is refused",
  now: NOW,
  replace,
  calls: [
    start,
    gives("edit", { ...ITEM, title: "--新しい題 = \"a\"" }),
    gives("edit", { ...ITEM, kind: "pulls", title: "題", body: "" }, holds("")),
    gives("edit", { ...ITEM, body: "@/etc/passwd\n本文 👍🏽\r\n" }, holds("@/etc/passwd\n本文 👍🏽\r\n")),
    gives("edit", { ...ITEM, addAssignees: ["@me", "4rna-y"], removeAssignees: ["taro_acme"], addLabels: ['bug "a"', "-x", " good first issue "], removeLabels: ["日本語", '"'] }),
    gives("edit", { ...ITEM }),
    gives("edit", { ...ITEM, addAssignees: [], removeAssignees: [], addLabels: [], removeLabels: [], was: {} }),
    gives("edit", { ...ITEM, was: [], title: "t" }),
    // The longest of each.
    gives("edit", { ...ITEM, title: `${"題".repeat(254)}👍` }),
    gives("edit", { ...ITEM, addAssignees: Array.from({ length: 20 }, (_, i) => `a${i}`), addLabels: Array.from({ length: 50 }, (_, i) => `${i}`.padEnd(100, "x")) }),
    // The edit started from what GitHub has.
    gives("edit", { ...ITEM, title: "次の題", was: { title: "題" } }, edits(node())),
    gives("edit", { ...ITEM, body: "次", was: { bodyHash: textHash(BODY) } }, edits(node(), "次")),
    gives("edit", { ...ITEM, kind: "pulls", title: "次の題", body: "次", was: { title: "題", bodyHash: textHash("") } }, edits(node({ url: "https://github.com/o/r/pull/7", body: "" }), "次")),
    gives("edit", { ...ITEM, title: "次の題", was: { title: "題\u{1F44D}".repeat(300) } }, edits(node({ title: "題\u{1F44D}".repeat(300) }))),
    // It did not.
    gives("edit", { ...ITEM, title: "次の題", was: { title: "前の題" } }, edits(node())),
    gives("edit", { ...ITEM, body: "次", was: { bodyHash: textHash("- [ ] 前\n- [x] 後 👍🏽") } }, edits(node())),
    gives("edit", { ...ITEM, title: "次", body: "次", was: { title: "前の題", bodyHash: textHash("x") } }, edits(node())),
    // What GitHub has cannot be read.
    gives("edit", { ...ITEM, title: "次", was: { title: "題" } }, execError({ stderr: "HTTP 502: Bad Gateway (https://api.github.com/graphql)\n" })),
    gives("edit", { ...ITEM, number: 8, title: "次", was: { title: "題" } }, edits(node())),
    ...refused("edit", { ...ITEM, title: "t" }, {
      ...WRONG_ITEM,
      title: [null, 3, "", " \n\u3000", "題".repeat(257), `${"題".repeat(255)}👍`],
      body: [null, 3, ["a"]],
      addAssignees: [null, "a", ["a b"], ["-a"], ["@you"], [3], ["a".repeat(40)], Array.from({ length: 21 }, () => "a")],
      removeAssignees: [null, ["a,b"]],
      addLabels: [null, "a", ["a,b"], ["a\nb"], ["a\rb"], [""], [" "], [3], ["x".repeat(101)], Array.from({ length: 51 }, () => "a")],
      removeLabels: [null, ["a,b"]],
      was: [null, "t", 3, { title: 3 }, { title: null }, { bodyHash: null }, { bodyHash: "x" }, { bodyHash: "12345678:0123456789abcdef" }, { bodyHash: "1:0123456789ABCDEF" }, { bodyHash: "1:0123456789abcdef0" }],
    }),
    ...FAILURES.map((e) => gives("edit", { ...ITEM, body: "b", title: "t" }, e)),
  ],
};

// ---- comments and reactions ----

const comments: Scene = {
  name: "comment-writes",
  about: "a new comment and a comment's new text, in a file; a change that started from another text is refused; reactions",
  now: NOW,
  replace,
  calls: [
    start,
    gives("comment", { ...ITEM, body: "@/etc/passwd\nコメント 👍🏽\r\n" }, holds("@/etc/passwd\nコメント 👍🏽\r\n", "https://github.com/o/r/issues/7#issuecomment-1\n")),
    gives("comment", { ...ITEM, kind: "pulls", body: " -- " }, holds(" -- ")),
    ...refused("comment", { ...ITEM, body: "b" }, { ...WRONG_ITEM, body: [undefined, null, 3, "", "\u3000\r\n "] }),
    ...FAILURES.slice(0, 6).map((e) => gives("comment", { ...ITEM, body: "b" }, e)),

    gives("comment-edit", { id: "IC_kwDO=+/_-", body: "次 👍🏽" }, holds("次 👍🏽", text({ data: { updateIssueComment: { issueComment: { id: "IC_1" } } } }))),
    ...([
      ["the same", { data: { node: { body: BODY } } }],
      ["changed", { data: { node: { body: `${BODY}\r\n- [ ] 足した` } } }],
      ["gone", { data: { node: null } }],
      ["not a comment", { data: { node: {} } }],
    ] as const).map(([, was]) => gives("comment-edit", { ...ITEM, id: "IC_1", body: "次", was: { bodyHash: textHash(BODY) } }, (ran) => (ran.via === "github.read" && ran.args[0] === "api" ? text(was) : edits(node(), "次")(ran)))),
    // The item cannot be read again: the comment's own refusal is told.
    gives("comment-edit", { ...ITEM, kind: "pulls", id: "IC_1", body: "次", was: { bodyHash: textHash("x") } }, ({ args }) => (args[0] === "api" ? text({ data: { node: { body: BODY } } }) : execError({ stderr: "HTTP 502: Bad Gateway\n" }))),
    gives("comment-edit", { ...ITEM, id: "IC_1", body: "次", was: { bodyHash: textHash("x") } }, execError({ stderr: "HTTP 502: Bad Gateway\n" })),
    gives("comment-edit", { ...ITEM, id: "IC_1", body: "次", was: { bodyHash: textHash("x") } }, "not JSON"),
    ...refused("comment-edit", { repo: "o/r", id: "IC_1", body: "b" }, { repo: WRONG.repo, id: [undefined, null, "IC", "IC 1"], body: [undefined, null, 3, " "], was: [null, {}, "x", { bodyHash: "x" }, { bodyHash: textHash("x") }] }),
    ...refused("comment-edit", { ...ITEM, id: "IC_1", body: "b", was: { bodyHash: textHash("x") } }, { kind: WRONG_ITEM.kind, number: WRONG.number }),
    ...FAILURES.slice(0, 6).map((e) => gives("comment-edit", { id: "IC_1", body: "b" }, e)),

    gives("comment-delete", { id: "IC_1" }, text({ data: { deleteIssueComment: { clientMutationId: null } } })),
    ...refused("comment-delete", { repo: "o/r", id: "IC_1" }, { repo: WRONG.repo, id: [undefined, "x", "I".repeat(201)] }),
    gives("comment-delete", { id: "IC_1" }, execError({ stderr: "gh: Could not resolve to a node with the global id of 'IC_1'\n" })),

    ...["THUMBS_UP", "EYES"].flatMap((content) => [true, false].map((add) => gives("reaction", { subject: "I_kwDO", content, add }, text({ data: {} })))),
    ...refused("reaction", { repo: "o/r", subject: "I_kw", content: "HEART", add: true }, { repo: WRONG.repo, subject: [undefined, 3, "x"], content: [undefined, null, 3, "heart", "ODD"], add: FLAGS }),
    gives("reaction", { subject: "I_kw", content: "HEART", add: true }, FAILURES[14] as Error),
  ],
};

// ---- one command each ----

const OID = sha("a");
const changes: Scene = {
  name: "changes",
  about: "the changes that are one command of gh each",
  now: NOW,
  calls: [
    start,
    ...["issues", "pulls"].flatMap((kind) => [
      gives("state", { ...ITEM, kind, action: "close" }),
      gives("state", { ...ITEM, kind, action: "close", reason: "completed" }),
      gives("state", { ...ITEM, kind, action: "close", reason: "not_planned" }),
      gives("state", { ...ITEM, kind, action: "reopen", reason: "completed" }),
      gives("lock", { ...ITEM, kind, lock: true }),
      ...["off_topic", "too_heated", "resolved", "spam"].map((reason) => gives("lock", { ...ITEM, kind, lock: true, reason })),
      gives("lock", { ...ITEM, kind, lock: false, reason: "spam" }),
    ]),
    ...refused("state", { ...ITEM, action: "close" }, { ...WRONG_ITEM, action: [undefined, null, "delete"], reason: [null, "", "duplicate"] }),
    ...refused("lock", { ...ITEM, lock: true }, { ...WRONG_ITEM, lock: FLAGS, reason: [null, "off-topic"] }),
    gives("pin", { number: 7, pin: true }),
    gives("pin", { number: 7, pin: false }),
    ...refused("pin", { ...PULL, pin: true }, { ...WRONG, pin: FLAGS }),
    gives("pin", { number: 7, pin: true }, execError({ stderr: "GraphQL: Maximum 3 pinned issues per repository (pinIssue)\n" })),

    ...["https://github.com/o/r.b/issues/12\n", "Moving…\n  https://github.com/O/R.B/issues/12  \r\n", "https://github.com/o/rxb/issues/12\n", "https://github.com/o/r.b/issues/1234567890\n", "https://github.com/o/r.b/issues/12#x\n", "https://github.com/o/r.b/pull/12\nhttps://github.com/o/r.b/issues/3\nhttps://github.com/o/r.b/issues/4", "é".repeat(20), ""].map((stdout) => gives("transfer", { number: 7, to: "o/r.b" }, stdout)),
    gives("transfer", { number: 7, to: "O/x" }),
    ...refused("transfer", { ...PULL, to: "o/x" }, { ...WRONG, to: [undefined, null, "x", "O/R", "p/x"] }),

    gives("base", { number: 7, base: "release/1.0" }),
    ...refused("base", { ...PULL, base: "main" }, { ...WRONG, base: [undefined, null, "", "-x", "a b", "a..b", 3, "b".repeat(251)] }),
    gives("ready", { number: 7, ready: true }),
    gives("ready", { number: 7, ready: false }),
    ...refused("ready", { ...PULL, ready: true }, { ...WRONG, ready: FLAGS }),
    gives("reviewers", { number: 7, add: ["yu1sh", "4rtofl/ui", "taro_acme"], remove: ["4rna-y"] }),
    gives("reviewers", { number: 7, remove: ["a/b.c_d-e"] }),
    ...refused("reviewers", { ...PULL, add: ["a"] }, { ...WRONG, add: [undefined, null, [], "a", ["--repo=x/y"], ["a/b/c"], ["a_b/c"], ["@me"], ["a/-b"], ["a".repeat(40)], [`a/${"b".repeat(101)}`], Array.from({ length: 21 }, () => "a")], remove: [null, ["-a"]] }),
    gives("reviewers", { number: 7, add: ["a"] }, FAILURES[11] as Error),
    gives("update-branch", { number: 7 }),
    ...refused("update-branch", PULL, WRONG),
    gives("update-branch", { number: 7 }, execError({ stderr: "X Cannot update PR branch due to conflicts\n" })),
    gives("milestone", { number: 7, milestone: 3 }),
    gives("milestone", { number: 7, milestone: null }),
    ...refused("milestone", { ...PULL, milestone: 3 }, { ...WRONG, milestone: [undefined, 0, "3"] }),

    gives("create-label", { name: " --repo x/y ", color: "1D76DB", description: "" }, text({ id: 1 })),
    gives("create-label", { name: "日本語", color: "d73a4a", description: " 1 行目\r\n\n2 行目 \n" }, text({ id: 1 })),
    gives("create-label", { name: "👍".repeat(25), color: "d73a4a", description: "あ".repeat(100) }, text({ id: 1 })),
    ...refused("create-label", { repo: "o/r", name: "bug", color: "d73a4a" }, { repo: WRONG.repo, name: [undefined, null, "", " \u3000", "a,b", "a\nb", "a\rb", "x".repeat(51)], color: [undefined, null, "#d73a4a", "d73a4", "d73a4g", 123456], description: [null, 3, "x".repeat(101)] }),
    gives("create-label", { name: " Bug ", color: "d73a4a" }, execError({ stdout: text({ message: "Validation Failed", errors: [{ code: "already_exists", field: "name" }] }), stderr: "gh: Validation Failed (HTTP 422)\n" })),
    gives("create-label", { name: "bug", color: "d73a4a" }, execError({ stderr: "gh: Validation Failed (HTTP 422)\nLabel.name already_exists\n" })),
    gives("create-label", { name: "bug", color: "d73a4a" }, execError({ stdout: text({ message: "Not Found" }), stderr: "gh: Not Found (HTTP 404)\n" })),

    // GitHub refuses: nothing is waited for.
    gives("rerun", { run: 19_000_000_001 }, execError({ stderr: "run 19000000001 cannot be rerun; This workflow is Already Running\n" })),
    gives("rerun", { run: 5 }, execError({ stderr: "HTTP 502: Bad Gateway\n" })),
    gives("rerun", { run: 5 }, execError({ stdout: "already running", stderr: "" })),
    ...refused("rerun", { repo: "o/r", run: 5 }, { repo: WRONG.repo, run: [undefined, null, 0, 1.5, "5", 2 ** 53] }),

    ...["edit", "state", "comment", "auto-remove", "rerun"].map((op) => read(op, { ...ITEM })),
    write("items", { repo: "o/r", worktree: "/w" }),
    write("nothing"),
    write(undefined as unknown as string),
  ],
};

// ---- merging ----

const NEW_PULL = { data: { revertPullRequest: { revertPullRequest: { number: 9, url: "https://github.com/o/r/pull/9" } } } };
const reverts = (id: unknown, made: unknown = NEW_PULL): SceneRun => ({ via }) => (via === "github.read" ? (typeof id === "string" ? id : text(id)) : typeof made === "string" ? made : text(made));
const merge: Scene = {
  name: "merge",
  about: "a merge now or once GitHub may, with the head the screen showed; and a pull request that reverts a merged one",
  now: NOW,
  calls: [
    start,
    gives("merge", { number: 7, action: "merge", method: "squash", deleteBranch: true, head: OID }),
    gives("merge", { number: 7, action: "merge", method: "rebase" }),
    gives("merge", { number: 7, action: "merge", method: "merge", deleteBranch: false }),
    gives("merge", { number: 7, action: "auto", method: "merge", head: OID, deleteBranch: true }),
    gives("merge", { number: 7, action: "auto", method: "squash", deleteBranch: "x" }),
    gives("merge", { number: 7, action: "cancel-auto", method: "x", head: OID }),
    ...refused("merge", { ...PULL, action: "merge", method: "merge" }, { ...WRONG, action: [undefined, null, "close"], method: [undefined, null, "ff"], deleteBranch: [null, "true"], head: [null, "", "A".repeat(40), "a".repeat(39), `${OID}\n`] }),
    ...refused("merge", { ...PULL, action: "auto", method: "merge" }, { method: [undefined, "ff"] }),
    ...refused("merge", { ...PULL, action: "cancel-auto" }, { head: ["x"] }),
    gives("merge", { number: 7, action: "merge", method: "merge", head: OID }, execError({ stderr: "GraphQL: Head branch was modified. Review and try the merge again. (mergePullRequest)\n" })),
    gives("merge", { number: 7, action: "auto", method: "merge" }, execError({ stderr: "head BRANCH was Modified\n" })),
    gives("merge", { number: 7, action: "merge", method: "merge" }, execError({ stdout: "Head branch was modified", stderr: "X Pull request #7 is not mergeable: the base branch policy prohibits the merge.\n" })),

    gives("revert", { number: 7 }, reverts({ id: "PR_1" })),
    gives("revert", { number: 7, draft: true }, reverts({ id: "PR_1" })),
    gives("revert", { number: 7, draft: false }, reverts({ id: "PR_1" })),
    ...[{}, { id: "" }, { id: 3 }, "not JSON"].map((id) => gives("revert", { number: 7 }, reverts(id))),
    ...[{}, { data: null }, { data: { revertPullRequest: { revertPullRequest: null } } }, { data: { revertPullRequest: { revertPullRequest: { number: "9", url: "https://github.com/o/r/pull/9" } } } }, { data: { revertPullRequest: { revertPullRequest: { number: 9, url: "http://example.com" } } } }, "not JSON"].map((made) => gives("revert", { number: 7 }, reverts({ id: "PR_1" }, made))),
    gives("revert", { number: 7 }, execError({ stderr: "GraphQL: Could not resolve to a PullRequest with the number of 7. (repository.pullRequest)\n" })),
    gives("revert", { number: 7 }, ({ via }) => (via === "github.read" ? text({ id: "PR_1" }) : (FAILURES[14] as Error))),
    ...refused("revert", PULL, { ...WRONG, draft: [null, "true"] }),
  ],
};

// ---- links between items ----

const ids = (answer: unknown): SceneRun => ({ via }) => (via === "github.read" ? (typeof answer === "string" ? answer : text(answer)) : text({ data: {} }));
const both = (pullRequest: unknown, issue: unknown) => ({ data: { repository: { pullRequest, issue } } });
const family = (parent: unknown, child: unknown) => ({ data: { parent: parent && { issueOrPullRequest: parent }, child: child && { issueOrPullRequest: child } } });
const ISSUE = (id: string) => ({ __typename: "Issue", id });
const linking: Scene = {
  name: "link-writes",
  about: "an issue that a pull request closes, and sub-issues: by the node IDs that one query reads first",
  now: NOW,
  calls: [
    start,
    gives("link-issue", { number: 7, issue: 3, linked: true }, ids(both({ id: "PR_7" }, { id: "I_3" }))),
    gives("link-issue", { number: 7, issue: 3, linked: false }, ids(both({ id: "PR_7" }, { id: "I_3" }))),
    ...[both(null, { id: "I_3" }), both({ id: "PR_7" }, null), both({ id: "" }, { id: "I_3" }), { data: { repository: null } }, {}].map((a) => gives("link-issue", { number: 7, issue: 3, linked: true }, ids(a))),
    gives("link-issue", { number: 7, issue: 3, linked: true }, FAILURES[14] as Error),
    gives("link-issue", { number: 7, issue: 3, linked: true }, ({ via }) => (via === "github.read" ? text(both({ id: "PR_7" }, { id: "I_3" })) : (FAILURES[14] as Error))),
    ...refused("link-issue", { ...PULL, issue: 3, linked: true }, { ...WRONG, issue: WRONG.number, linked: FLAGS }),

    gives("sub-issue", { action: "add", parent: 1, child: 2 }, ids(family(ISSUE("I_1"), ISSUE("I_2")))),
    gives("sub-issue", { action: "remove", parent: 1, child: 1, parentRepo: "o/epic", childRepo: "p/x" }, ids(family(ISSUE("I_1"), ISSUE("I_2")))),
    gives("sub-issue", { action: "add", parent: 1, child: 1, childRepo: "p/x" }, ids(family(ISSUE("I_1"), ISSUE("I_2")))),
    ...[
      family(ISSUE("I_1"), { __typename: "PullRequest" }),
      family({ __typename: "PullRequest", id: "PR_1" }, null),
      family(null, ISSUE("I_2")),
      family(ISSUE("I_1"), null),
      family(ISSUE("I_1"), ISSUE("")),
      {},
      "not JSON",
    ].map((a) => gives("sub-issue", { action: "add", parent: 1, child: 2 }, ids(a))),
    gives("sub-issue", { action: "add", parent: 1, child: 2 }, FAILURES[14] as Error),
    gives("sub-issue", { action: "add", parent: 1, child: 2 }, ({ via }) => (via === "github.read" ? text(family(ISSUE("I_1"), ISSUE("I_2"))) : execError({ stderr: "gh: Issue may not contain duplicate sub-issues\n" }))),
    ...refused("sub-issue", { repo: "o/r", action: "add", parent: 1, child: 2 }, { repo: WRONG.repo, action: [undefined, null, "move"], parent: [undefined, null, 0, 2], child: [undefined, null, "2"], parentRepo: [null, "x"], childRepo: [null, "x"] }),
    write("sub-issue", { repo: "o/r", action: "add", parent: 1, child: 1, parentRepo: "O/R" }),
  ],
};

// ---- projects ----

const NO_SCOPE = "gh: Your token has not been granted the required scopes to execute this query. The 'addProjectV2ItemById' field requires one of the following scopes: ['project'], but your token has only been granted the: ['repo'] scopes.\n";
const P = { projectId: "PVT_1" };
const itemsOf = (...of: unknown[]) => text({ data: { node: { projectItems: { nodes: of } } } });
const added = (id: unknown = "PVTI_9") => text({ data: { addProjectV2ItemById: { item: { id } } } });
const adds = (answer: SceneAnswer): SceneRun => ({ args }) => (valueOf(args, "query")?.includes("addProjectV2ItemById") ? answer : text({ data: {} }));
const removes = (answer: SceneAnswer): SceneRun => ({ via }) => (via === "github.read" ? answer : text({ data: {} }));
const VALUES = [{ text: "-- $x\n👍" }, { number: 3.5 }, { number: 12 }, { number: -0.25 }, { number: 1e21 }, { number: 1e-7 }, { number: 0.000001 }, { number: 1.5e300 }, { number: 123456789012345680000 }, { number: 0 }, { date: "2026-11-20" }, { singleSelectOptionId: "f75ad846" }, { iterationId: "a=+/_-1" }];
const project: Scene = {
  name: "project-writes",
  about: "an item put into a project with the values it held, taken out, and the values of its fields",
  now: NOW,
  calls: [
    start,
    gives("project", { ...P, action: "add", contentId: "I_7" }, adds(added())),
    gives("project", { ...P, action: "add", contentId: "I_7", values: [] }, adds(added(null))),
    gives("project", { ...P, action: "add", contentId: "I_7", values: VALUES.map((value, i) => ({ fieldId: `F_${i}`, value })) }, adds(added())),
    gives("project", { ...P, action: "add", contentId: "I_7", values: [{ fieldId: "F_1", value: { number: 1 } }] }, adds(added(null))),
    gives("project", { ...P, action: "add", contentId: "I_7", values: [{ fieldId: "F_1", value: { number: 1 } }] }, adds("{}")),
    gives("project", { ...P, action: "add", contentId: "I_7" }, adds("not JSON")),
    gives("project", { ...P, action: "add", contentId: "I_7" }, execError({ stderr: NO_SCOPE })),
    gives("project", { ...P, action: "add", contentId: "I_7" }, FAILURES[14] as Error),
    ...[itemsOf(null, { id: "PVTI_0" }, { id: "PVTI_1", project: { id: "PVT_0" } }, { id: "PVTI_2", project: { id: "PVT_1" } }), itemsOf({ id: "PVTI_1", project: { id: "PVT_0" } }), itemsOf({ id: "", project: { id: "PVT_1" } }), text({ data: { node: null } }), execError({ stderr: NO_SCOPE }), FAILURES[14] as Error, "not JSON"].map((a) => gives("project", { ...P, action: "remove", contentId: "I_7" }, removes(a))),
    ...VALUES.map((value) => gives("project", { ...P, action: "set", itemId: "PVTI_1", fieldId: "F_1", value }, text({ data: {} }))),
    gives("project", { ...P, action: "set", itemId: "PVTI_1", fieldId: "F_1", value: { text: "x".repeat(1024) } }, text({ data: {} })),
    gives("project", { ...P, action: "clear", itemId: "PVTI_1", fieldId: "F_1", value: "x" }, text({ data: {} })),
    gives("project", { ...P, action: "clear", itemId: "PVTI_1", fieldId: "F_1" }, execError({ stderr: NO_SCOPE })),
    ...refused("project", { repo: "o/r", ...P, action: "add", contentId: "I_7" }, { repo: WRONG.repo, action: [undefined, null, "move"], projectId: [undefined, "a b", ""], contentId: [undefined, "x".repeat(201)], values: [null, "x", {}, [null], [{ fieldId: "F_1" }], [{ value: { text: "a" } }], Array.from({ length: 51 }, () => ({ fieldId: "F", value: { number: 1 } }))] }),
    ...refused("project", { repo: "o/r", ...P, action: "remove", contentId: "I_7" }, { contentId: [undefined, null] }),
    ...refused("project", { repo: "o/r", ...P, action: "clear", itemId: "PVTI_1", fieldId: "F_1" }, { itemId: [undefined, "-- "], fieldId: [undefined, 3] }),
    ...refused("project", { repo: "o/r", ...P, action: "set", itemId: "PVTI_1", fieldId: "F_1" }, {
      value: [undefined, null, "a", [], {}, { text: "" }, { text: "\u3000" }, { text: 3 }, { text: "x".repeat(1025) }, { text: "a", number: 1 }, { number: "1" }, { number: null }, { date: "2026-1-2" }, { date: "2026-01-02T00:00" }, { date: "２０２６-01-02" }, { singleSelectOptionId: null }, { singleSelectOptionId: "a b" }, { iterationId: 3 }, { other: "a" }],
    }),
  ],
};

// ---- the worktrees removed without asking ----

const SEEN = NOW - MINUTE;
const auto = (action: unknown, over: Raw = {}, more: Partial<SceneCall> = {}) => write("auto-remove", { action, worktree: "/r-feat", ...over }, more);
const autoRemove: Scene = {
  name: "auto-remove",
  about: "one page at a time removes a worktree, not one shown since the page read the list; why one was not removed is kept, and nothing of one that is gone",
  now: NOW,
  folders: ["/r"],
  files: {
    "worktrees.json": {
      worktrees: {
        "/r-feat": { repo: "o/r", branch: "feat/7-x", seenAt: SEEN, repoDir: "/r" },
        "/r-next": { repo: "o/r", branch: "feat/8-y", seenAt: SEEN - HOUR, repoDir: "/r", notRemoved: { problem: "前の理由", at: SEEN - 2 * HOUR } },
      },
    },
  },
  calls: [
    start,
    auto("claim", { seenAt: SEEN }),
    auto("claim", { seenAt: SEEN }),
    auto("claim", { seenAt: NOW }, { now: NOW + 2 * MINUTE - 1 }),
    // The page that claimed it went away.
    auto("claim", { seenAt: SEEN }, { now: NOW + 2 * MINUTE }),
    auto("failed", { problem: "" }),
    // Why goes with a wrong one: it stays claimed.
    ...[undefined, null, 3, "あ".repeat(1001)].map((problem) => auto("failed", { ...(problem === undefined ? {} : { problem }) })),
    auto("claim"),
    auto("failed", { problem: "未コミットの変更が 1 件あります。" }),
    read("items", { repo: "o/r", branch: "feat/7-x", worktree: "/r-feat", repoDir: "/r" }, { run: github({ named: { 7: issueNode(7) } }) }),
    // Shown just now: not of the page that read the list before.
    auto("claim", { seenAt: SEEN }),
    auto("claim", { seenAt: NOW + 2 * MINUTE - 1 }),
    auto("claim", { seenAt: NOW + 2 * MINUTE }),
    auto("removed"),
    auto("removed"),
    auto("failed", { problem: "もう無い" }),
    // Not kept: nothing shows that it was used since.
    auto("claim", { seenAt: 1 }),
    // A page of a version before says no time; one that says it otherwise is taken for that.
    auto("claim", { worktree: "/r-next" }),
    auto("failed", { worktree: "/r-next", problem: "push していない commit が 2 件あります。" }, { now: NOW + 3 * MINUTE }),
    auto("claim", { worktree: "/r-next", seenAt: "1" }),
    auto("removed", { worktree: "/r-next" }),
    read("status"),
    ...[undefined, null, "other", ""].map((action) => auto(action)),
    ...[undefined, null, "r-feat", "", `/${"x".repeat(1000)}`].map((worktree) => write("auto-remove", { action: "claim", ...(worktree === undefined ? {} : { worktree }) })),
  ],
};

// ---- after a write ----

const later = (over: Raw) => github({ issue: { 7: node({ updatedAt: "2026-12-24T03:00:05Z", ...over }) } });
const after: Scene = {
  name: "write-then-read",
  about: "what the item is read as after it was changed: gasho-daemon keeps no answer of a repository that was written to",
  now: NOW,
  replace,
  calls: [
    start,
    read("item", ITEM, { run: github({ issue: { 7: node() } }) }),
    gives("edit", { ...ITEM, title: "次の題", body: "次" }, holds("次")),
    read("item", ITEM, { now: NOW + 5 * SECOND, run: later({ title: "次の題", body: "次" }) }),
    gives("state", { ...ITEM, action: "close", reason: "completed" }),
    read("item", ITEM, { now: NOW + 10 * SECOND, run: later({ title: "次の題", body: "次", state: "CLOSED", stateReason: "COMPLETED" }) }),
  ],
};

export default [edit, comments, changes, merge, linking, project, autoRemove, after] satisfies Scene[];
