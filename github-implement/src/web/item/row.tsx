// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// A row of the list under the line of the state (a section with place "row"): a label and what it shows. Every row
// takes the list's two columns (subgrid), so the values start at the same place whatever the labels are. In the right
// column of a wide screen (SideRows), each row puts its label above its values instead, as GitHub's sidebar does.
import { createContext, useContext, type ReactNode } from "react";
import { cn } from "@gasho/plugin-sdk";

const InSide = createContext(false);

/** Whether the part is drawn in the right column of a wide screen (view.tsx). */
export const useInSide = (): boolean => useContext(InSide);

export function Rows({ children }: { children: ReactNode }) {
  return <div className="grid grid-cols-[max-content_minmax(0,1fr)] gap-x-3 gap-y-1 text-xs">{children}</div>;
}

/** The right column's parts, one under another with a line between them. */
export function SideRows({ children }: { children: ReactNode }) {
  return (
    <InSide.Provider value={true}>
      <div className="flex flex-col divide-y divide-border text-xs">{children}</div>
    </InSide.Provider>
  );
}

/** The classes of a part of SideRows that is not a Row (sections/reviewers.tsx). */
export const SIDE_PART = "space-y-1 py-3 first:pt-0 last:pb-0";

export function Row({ label, className, children }: { label: ReactNode; className?: string; children: ReactNode }) {
  const side = useInSide();
  const values = <div className={cn("flex min-h-7 min-w-0 flex-wrap items-center gap-1.5", className)}>{children}</div>;
  if (side) {
    return (
      <div className={SIDE_PART}>
        <span className="block font-medium text-muted-foreground">{label}</span>
        {values}
      </div>
    );
  }
  return (
    <div className="col-span-2 grid grid-cols-subgrid items-start">
      {/* As tall as the buttons and badges of the values' first line, so it stays level with them. */}
      <span className="leading-7 whitespace-nowrap text-muted-foreground">{label}</span>
      {values}
    </div>
  );
}
