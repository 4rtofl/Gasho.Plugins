// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Calls of the daemon part's operations (src/daemon/ops): a read through the method "read", a change through "write",
// and what the screen says of a change that did not go through.
import { useCall, type CallResult, type RequestTarget } from "@gasho/plugin-sdk";
import { WRITE_UNKNOWN } from "../unknown.ts";
import type { ToastInput } from "./ui/toast.tsx";

/** A read of the operation `op` on the working server `machine`, for useRequest. */
export const readOp = (machine: string, op: string, params: Record<string, unknown> = {}): RequestTarget => ({ machine, method: "read", params: { op, ...params } });

/**
 * The reload button: tells the daemon part to read `repo` again from GitHub (the operation "fresh"), then `reload`s, so
 * that the reads it makes use nothing gasho-daemon kept from before the press.
 */
export function useFreshReload(machine: string, repo: string | undefined, reload: () => void): () => void {
  const call = useCall();
  return () => {
    if (!repo) return reload();
    void call(readOp(machine, "fresh", { repo })).finally(reload);
  };
}

/** Runs the operation `op` that changes something; `summary` goes into Gasho's operation log. */
export function useWriteOp() {
  const call = useCall();
  return (machine: string, op: string, params: Record<string, unknown>, summary: string): Promise<CallResult<unknown>> => call({ machine, method: "write", params: { op, ...params }, summary });
}

/** The answer of a change that did not go through. */
export type NotDone = Extract<CallResult<unknown>, { ok: false }>;

/** Whether GitHub may have made the change all the same: the connection to the Gasho server was lost before the answer, or gh was stopped. */
const mayBeDone = (r: NotDone): boolean => r.unknown === true || r.error === WRITE_UNKNOWN;

/** Why the change did not go through; when it may have been made, also to look at GitHub first, as a comment sent again would be there twice. */
export const whyNotDone = (r: NotDone): string => (mayBeDone(r) ? `${r.error}もう一度行う前に、GitHub の今の内容を確かめてください。` : r.error);

/** The toast for the change `summary` that did not go through. */
export const notDone = (summary: string, r: NotDone): ToastInput => ({
  title: `「${summary}」が${mayBeDone(r) ? "できたか分かりません" : "できませんでした"}`,
  description: whyNotDone(r),
  tone: "error",
});

/** The toast for an Undo that did not go through. */
export const notUndone = (r: NotDone): ToastInput => ({ title: mayBeDone(r) ? "元に戻せたか分かりません" : "元に戻せませんでした", description: whyNotDone(r), tone: "error" });
