// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// GitHub's Markdown of the item's body, a comment or a review, with the daemon part's copies of the images GitHub shows
// only to people signed in (the operation "images"): Markdown draws them from the copies, and the others from GitHub.
// Its task lists' checkboxes can be pressed when it is given onTaskToggle.
import { Markdown, useRequest, type TaskToggle } from "@gasho/plugin-sdk";
import { attachmentUrls } from "../../attachments.ts";
import { readOp } from "../daemon.ts";
import { useItem } from "./context.tsx";

export function BodyMarkdown({ text, onTaskToggle }: { text: string; onTaskToggle?: (toggle: TaskToggle) => void }) {
  const { machine } = useItem();
  const urls = attachmentUrls(text);
  const copies = useRequest<Record<string, string>>(urls.length ? readOp(machine, "images", { urls }) : undefined).data;
  return <Markdown text={text} images={copies} onTaskToggle={onTaskToggle} />;
}
