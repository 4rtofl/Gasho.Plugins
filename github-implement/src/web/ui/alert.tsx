// SPDX-FileCopyrightText: 2026 4rtofl
// SPDX-FileCopyrightText: 2026 Suraj Maurya
//
// SPDX-License-Identifier: MIT
// SPDX-License-Identifier: MPL-2.0

// EasyUI's Alert (easyui.site/components/alert): a message with a tone-aware icon and a slot for an action. Changed for
// Gasho: the tones github-implement uses, and no dismissal (an error stays until the read that fails is done again).
import { CircleAlert, Info, TriangleAlert, type LucideIcon } from "lucide-react";
import type { ComponentProps, ReactNode } from "react";
import { cn } from "@gasho/plugin-sdk";

export type AlertTone = "neutral" | "warning" | "danger";

const TONES: Record<AlertTone, { box: string; icon: string; Icon: LucideIcon }> = {
  neutral: { box: "border-neutral-200 bg-neutral-50/70 dark:border-neutral-800 dark:bg-neutral-900/60", icon: "text-neutral-500 dark:text-neutral-400", Icon: Info },
  warning: { box: "border-amber-200 bg-amber-50/70 dark:border-amber-500/30 dark:bg-amber-500/[0.08]", icon: "text-amber-600 dark:text-amber-400", Icon: TriangleAlert },
  danger: { box: "border-red-200 bg-red-50/70 dark:border-red-500/30 dark:bg-red-500/[0.08]", icon: "text-red-600 dark:text-red-400", Icon: CircleAlert },
};

export function Alert({ tone = "neutral", action, className, children, ...props }: ComponentProps<"div"> & { tone?: AlertTone; action?: ReactNode }) {
  const t = TONES[tone];
  return (
    <div role={tone === "neutral" ? "status" : "alert"} className={cn("flex items-start gap-3 rounded-xl border p-3.5 text-sm", t.box, className)} {...props}>
      <t.Icon className={cn("mt-0.5 size-4 shrink-0", t.icon)} />
      <div className="min-w-0 flex-1 text-neutral-700 dark:text-neutral-300">{children}</div>
      {action && <div className="-my-1 shrink-0">{action}</div>}
    </div>
  );
}
