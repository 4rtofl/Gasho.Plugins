// SPDX-FileCopyrightText: 2026 4rtofl
// SPDX-FileCopyrightText: 2026 Suraj Maurya
//
// SPDX-License-Identifier: MIT
// SPDX-License-Identifier: MPL-2.0

// EasyUI's Split Button (easyui.site/components/split-button): a main action fused with a chevron that opens related
// choices. Changed for Gasho: Button's look and size for both halves, and the SDK's Popover for the choices (it closes
// on Esc and on a press outside), which holds whatever the caller puts in it rather than a list of options.
import { ChevronDown } from "lucide-react";
import type { ReactNode } from "react";
import { cn, Popover } from "@gasho/plugin-sdk";
import { Button, type ButtonProps } from "./button.tsx";

export interface SplitButtonProps extends Omit<ButtonProps, "variant" | "size"> {
  /** What the chevron opens; also the chevron's name for a screen reader. */
  menuLabel: string;
  menu: ReactNode;
  open: boolean;
  onOpenChange: (open: boolean) => void;
}

export function SplitButton({ menuLabel, menu, open, onOpenChange, disabled, isLoading, className, ...main }: SplitButtonProps) {
  return (
    <div className={cn("inline-flex shrink-0", className)}>
      <Button variant="primary" className="rounded-r-none" disabled={disabled} isLoading={isLoading} {...main} />
      <Popover
        label={menuLabel}
        open={open}
        onOpenChange={onOpenChange}
        align="end"
        className="w-80 max-w-[calc(100vw-2rem)] p-1"
        trigger={
          <Button variant="primary" size="icon" aria-label={menuLabel} disabled={disabled || isLoading} className="h-8 w-7 rounded-l-none border-l-primary-foreground/20">
            <ChevronDown />
          </Button>
        }
      >
        {menu}
      </Popover>
    </div>
  );
}
