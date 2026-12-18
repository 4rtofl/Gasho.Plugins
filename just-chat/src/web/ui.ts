// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The classes of the page's buttons and inputs, in Gasho's look.
export const BUTTON =
  "inline-flex h-7 shrink-0 cursor-pointer items-center gap-1.5 rounded-md border border-border bg-background px-2 text-xs text-foreground hover:bg-surface-hover disabled:cursor-default disabled:opacity-50";
export const PRIMARY =
  "inline-flex h-8 shrink-0 cursor-pointer items-center gap-1.5 rounded-md bg-primary px-3 text-sm text-primary-foreground hover:opacity-90 disabled:cursor-default disabled:opacity-50";
export const DANGER =
  "inline-flex h-7 shrink-0 cursor-pointer items-center gap-1.5 rounded-md border border-red-500/40 bg-background px-2 text-xs text-red-400 hover:bg-red-500/10 disabled:cursor-default disabled:opacity-50";
/** A select without the browser's arrow, which sits almost on the edge: draw ChevronDown at right-1.5 over its pr-6. */
export const SELECT =
  "peer h-8 w-full cursor-pointer appearance-none rounded-md border border-border bg-background pr-6 pl-2 text-sm text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring/50 disabled:cursor-default disabled:opacity-50";
export const INPUT =
  "h-7 min-w-0 flex-1 rounded-md border border-border bg-background px-2 text-sm text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring/50";
/** A button that shows only its icon: its name is its aria-label (and its title, on hover). */
export const ICON_BUTTON =
  "inline-flex size-7 shrink-0 cursor-pointer items-center justify-center rounded-md text-muted-foreground hover:bg-surface-hover hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/50 disabled:cursor-default disabled:opacity-50";
/** A button that starts a chat with an agent, on the first screen. */
export const START =
  "inline-flex h-10 shrink-0 cursor-pointer items-center gap-2 rounded-lg border border-border bg-surface px-4 text-sm text-foreground hover:bg-surface-hover focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/50 disabled:cursor-default disabled:opacity-50";
