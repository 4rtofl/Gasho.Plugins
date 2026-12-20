// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import { cn } from "@gasho/plugin-sdk";
import { ChevronDown } from "lucide-react";
import type { ComponentProps } from "react";

/**
 * A select in Gasho's look whose arrow is as far from the right edge as its text is from the left (the border and
 * pl-2): the browser's own arrow sits almost on the edge. ChevronDown leaves 3px blank right of its stroke, hence
 * right-1.5 rather than right-2. `boxClassName` places it in the layout.
 */
export function Select({ className, boxClassName, ...props }: ComponentProps<"select"> & { boxClassName?: string }) {
  return (
    <span className={cn("relative flex min-w-0", boxClassName)}>
      <select
        {...props}
        className={cn(
          "peer h-8 w-full min-w-0 cursor-pointer appearance-none rounded-md border border-border bg-background pr-6 pl-2 text-sm text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring/50 disabled:cursor-default disabled:opacity-50",
          className,
        )}
      />
      <ChevronDown aria-hidden className="pointer-events-none absolute top-1/2 right-1.5 size-3.5 -translate-y-1/2 text-muted-foreground peer-disabled:opacity-50" />
    </span>
  );
}
