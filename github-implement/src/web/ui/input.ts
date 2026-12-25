// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The text boxes of github-implement (a title, a body, a comment), on Gasho's tokens, the keys typed into them, and
// what stays typed in them.
import { useEffect, type KeyboardEvent as ReactKeyboardEvent } from "react";

export const INPUT = "w-full rounded-lg border border-border bg-transparent px-3 py-2 text-sm outline-none focus:border-foreground/40";

/**
 * A key that belongs to the composition of Japanese text (an input method): Chrome sends it with isComposing, and
 * Safari sends the Enter that ends a composition after it ended, with keyCode 229 only.
 */
export function isComposing(e: ReactKeyboardEvent | KeyboardEvent): boolean {
  const key = "nativeEvent" in e ? e.nativeEvent : e;
  return key.isComposing || key.keyCode === 229;
}

/** Gasho draws the plugin's parts and its popups inside an element with the plugin's id (gasho-plugin.json). */
const PLUGIN = '[data-gasho-plugin="github-implement"]';

/** Whether an Esc that cancelled a composition is going round now: the palette's dialog does not close on it. */
let composingEscape = false;
export const isComposingEscape = (): boolean => composingEscape;

/**
 * Keeps an Esc that cancels a composition in a box of the plugin from closing what the box is in. Gasho's Popover
 * (Radix) closes on every Esc that reaches the document, so the key stops on the window, which it reaches first.
 */
export function useComposingEscape(): void {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || !isComposing(e) || !(e.target instanceof Element) || !e.target.closest(PLUGIN)) return;
      e.stopPropagation();
      composingEscape = true;
      // A dialog's cancel comes after the key, in the same task.
      setTimeout(() => (composingEscape = false));
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);
}

/** What is left in a box once `sent` went to GitHub: what was typed after it while it was being sent. */
export function leftAfter(now: string, sent: string): string {
  if (now === sent) return "";
  return now.startsWith(sent) ? now.slice(sent.length).trimStart() : now;
}

/**
 * The edit of a text of GitHub's: what is typed, and GitHub's text when the edit started, as the daemon part refuses to
 * save over another one. `over`: the text a change just replaced, which the item read before it still shows until it is
 * read again.
 */
export interface TextEdit {
  draft: string;
  from: string;
  over?: string;
}

/** An edit that starts from the text shown; `read` is the item's, still the one before right after a checkbox is pressed. */
export const editOf = (shown: string, read: string): TextEdit => ({ draft: shown, from: shown, ...(shown !== read && { over: read }) });

/** GitHub's text now, as far as the screen knows: `read` is the item's. Another than `from`: it changed since the edit started. */
export const textNow = (e: TextEdit, read: string): string => (e.over === read ? e.from : read);

/** The edit once a save failed: GitHub's text may be what `over` was taken for, so the item's is shown as it is read. */
export const afterFailed = ({ draft, from }: TextEdit): TextEdit => ({ draft, from });

/** What is typed on the screen of a worktree, by the issue or pull request it is typed for ("4rtofl/app/issues#17"), then by name. */
export type Drafts = Record<string, Record<string, unknown>>;

/**
 * The drafts once the screen of `at` sets the draft `name` to `next`. Those of the other numbers stay: a link of the
 * screen opens another number in it, and going back shows what was typed; and a change sent from one number can end
 * after the screen moved to another.
 */
export function withDraft<T>(d: Drafts | undefined, at: string, name: string, next: T | undefined | ((prev: T | undefined) => T | undefined)): Drafts | undefined {
  const { [name]: prev, ...rest } = d?.[at] ?? {};
  const v = typeof next === "function" ? (next as (prev: T | undefined) => T | undefined)(prev as T | undefined) : next;
  if (v === undefined && prev === undefined) return d;
  const values = v === undefined ? rest : { ...rest, [name]: v };
  const others = { ...d };
  delete others[at];
  return Object.keys(values).length > 0 ? { ...others, [at]: values } : others;
}
