// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Which peeks wait for their turn, asked while some have no answer: the daemon part (daemon.wasm) sends no events.
import { useEffect, useRef, useState } from "react";

/** How long after an answer the daemon part is asked again. */
export const WAITING_MS = 1_000;

/**
 * The waiters that `read` gives (undefined when it failed), read again while the tab is seen and `unanswered` peeks have
 * no answer, and at once when their number changes. What it gives may be of a second ago: a peek that answered since too.
 */
export function useWaiting(read: () => Promise<string[] | undefined>, unanswered: number): string[] {
  const [waiters, setWaiters] = useState<string[]>([]);
  const latest = useRef(read);
  latest.current = read;
  useEffect(() => {
    if (unanswered === 0) return;
    let over = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const ask = async () => {
      const now = document.visibilityState === "hidden" ? undefined : await latest.current();
      if (over) return;
      if (now) setWaiters(now);
      timer = setTimeout(() => void ask(), WAITING_MS);
    };
    void ask();
    return () => {
      over = true;
      clearTimeout(timer);
    };
  }, [unanswered]);
  return waiters;
}
