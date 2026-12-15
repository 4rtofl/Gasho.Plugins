// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Copies of the images in a body, a comment or a review that GitHub shows only to people signed in (a private
// repository's): { urls } → { url: data: URL } (attachments.ts).
import { imageCopies } from "../attachments.ts";
import type { Op } from "../op.ts";

export default {
  kind: "read",
  run: (p, ctx) => imageCopies(p.urls, ctx),
} satisfies Op;
