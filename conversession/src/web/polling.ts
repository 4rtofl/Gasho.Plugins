// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Reading again while the page is seen: the daemon part (daemon.wasm) sends no events.
import { useEffect, useRef } from "react";

/** How often the lists are read again, and a meeting that is finished. */
export const LIST_MS = 8_000;
/** How often the open meeting is read again. */
export const MEETING_MS = 1_500;

/** Calls `read` every `ms` while the tab is seen, and when it is seen again; not at all without `ms`. */
export function useReadAgain(read: () => void, ms: number | undefined): void {
  const latest = useRef(read);
  latest.current = read;
  useEffect(() => {
    if (ms === undefined) return;
    let timer: ReturnType<typeof setInterval> | undefined;
    const start = () => {
      clearInterval(timer);
      timer = document.visibilityState === "hidden" ? undefined : setInterval(() => latest.current(), ms);
    };
    const onChange = () => {
      start();
      if (timer !== undefined) latest.current();
    };
    start();
    document.addEventListener("visibilitychange", onChange);
    return () => {
      clearInterval(timer);
      document.removeEventListener("visibilitychange", onChange);
    };
  }, [ms]);
}
