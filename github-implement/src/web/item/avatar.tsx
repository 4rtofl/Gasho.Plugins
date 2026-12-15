// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// A person's picture on GitHub, left of their name: the item's assignees and reviewers, and who wrote the body, a
// comment or a review. The conversation's read has the pictures (conversation-meta.ts); without one, or when it does
// not load, only the name shows, as before.
import { useState } from "react";
import { cn } from "@gasho/plugin-sdk";
import { useConversationMeta } from "./conversation-meta.ts";

/** The picture of each login (a team's org/slug) the conversation's read has; undefined for the others. */
export function useAvatars(): (login: string | undefined) => string | undefined {
  const avatars = useConversationMeta().data?.avatars;
  // Own keys only: a login such as "constructor" is not one of the object's.
  return (login) => (login && avatars && Object.hasOwn(avatars, login) ? avatars[login] : undefined);
}

export function Avatar({ src, className }: { src: string | undefined; className?: string }) {
  const [failed, setFailed] = useState<string>();
  if (!src || failed === src) return null;
  // The name beside it says who it is.
  return <img src={src} alt="" aria-hidden loading="lazy" referrerPolicy="no-referrer" onError={() => setFailed(src)} className={cn("size-4 shrink-0 rounded-full bg-surface-hover", className)} />;
}
