// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Images pasted on GitHub: https://github.com/user-attachments/assets/<uuid>. GitHub shows those of a private
// repository only to people signed in, and the screen loads images without GitHub's cookies, so the daemon part reads
// them with gh's token (daemon/attachments.ts) and the screen gives Markdown the copies (its `images`).

const UUID = "[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}";

/** The address of an image or a video pasted on GitHub. */
export const ATTACHMENT = new RegExp(`^https://github\\.com/user-attachments/assets/${UUID}$`, "i");

// The src of an <img>, or the address of a Markdown image: as Markdown gets it, so that it finds the copy by it.
const IN_BODY = new RegExp(`(?:<img\\b[^>]*?\\bsrc\\s*=\\s*["']?|!\\[[^\\]\\n]*\\]\\(\\s*<?)(https://github\\.com/user-attachments/assets/${UUID})(?![\\w-])`, "gi");

/** The addresses of the images pasted on GitHub in a body, each once. */
export function attachmentUrls(text: string): string[] {
  return [...new Set([...text.matchAll(IN_BODY)].map((m) => m[1] ?? ""))];
}
