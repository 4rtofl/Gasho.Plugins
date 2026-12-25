// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import { test } from "node:test";
import { attachmentUrls } from "../src/attachments.ts";

const PRIVATE = "https://github.com/user-attachments/assets/6ccdf6c6-91fd-4d53-86ba-ef9e6236b80e";
const PUBLIC = "https://github.com/user-attachments/assets/1b2c3d4e-0000-4000-8000-00000000abcd";
const VIDEO = "https://github.com/user-attachments/assets/9f8e7d6c-0000-4000-8000-00000000abcd";

test("the images pasted on GitHub are found as Markdown draws them, each once, and not the links to videos", () => {
  const body = [`<img width="600" alt="ホーム" src="${PRIVATE}" />`, `![一覧](${PUBLIC})`, VIDEO, `[開く](${VIDEO})`, `![もう一度](${PRIVATE})`].join("\n\n");
  assert.deepEqual(attachmentUrls(body), [PRIVATE, PUBLIC]);
});
