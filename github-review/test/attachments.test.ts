// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import { test } from "node:test";
import { attachmentUrls } from "../src/attachments.ts";
import { forgetCopies, imageCopies, type CopyContext } from "../src/daemon/attachments.ts";

const PRIVATE = "https://github.com/user-attachments/assets/6ccdf6c6-91fd-4d53-86ba-ef9e6236b80e";
const PUBLIC = "https://github.com/user-attachments/assets/1b2c3d4e-0000-4000-8000-00000000abcd";
const VIDEO = "https://github.com/user-attachments/assets/9f8e7d6c-0000-4000-8000-00000000abcd";
const SIGNED = "https://github-production-user-asset-6210df.s3.amazonaws.com/1/a.png?X-Amz-Signature=x";

test("the images pasted on GitHub are found as Markdown draws them, each once, and not the links to videos", () => {
  const body = [`<img width="600" alt="ホーム" src="${PRIVATE}" />`, `![一覧](${PUBLIC})`, VIDEO, `[開く](${VIDEO})`, `![もう一度](${PRIVATE})`].join("\n\n");
  assert.deepEqual(attachmentUrls(body), [PRIVATE, PUBLIC]);
});

/** GitHub as seen from the working server: PRIVATE and VIDEO need gh's token, PUBLIC does not; what was asked, and with what token. */
function github() {
  const asked: { url: string; token: string | null }[] = [];
  const ctx: CopyContext = {
    github: {
      read: async (args) => {
        assert.deepEqual(args, ["auth", "token", "--hostname", "github.com"]);
        return { stdout: "gho_token\n", stderr: "" };
      },
      write: async () => assert.fail("nothing is written"),
    },
    log() {},
    signal: new AbortController().signal,
    fetch: async (input, init) => {
      const url = String(input);
      const token = new Headers(init?.headers).get("authorization");
      asked.push({ url, token });
      if (url === PUBLIC) return new Response(null, { status: 302, headers: { location: SIGNED } });
      if (url === PRIVATE || url === VIDEO) return token ? new Response(null, { status: 302, headers: { location: url === VIDEO ? `${SIGNED}&v` : SIGNED } }) : new Response("Not Found", { status: 404 });
      if (url === SIGNED) return new Response(new Uint8Array([1, 2, 3]), { headers: { "content-type": "image/png", "content-length": "3" } });
      if (url === `${SIGNED}&v`) return new Response(new Uint8Array([0]), { headers: { "content-type": "video/mp4" } });
      return assert.fail(`${url} is not asked`);
    },
  };
  return { ctx, asked };
}

test("only the images anyone cannot read are copied, with gh's token sent to github.com alone; copies are kept", async () => {
  forgetCopies();
  const { ctx, asked } = github();
  const answer = await imageCopies([PRIVATE, PUBLIC, VIDEO, "https://example.com/a.png", PRIVATE], ctx);
  assert.deepEqual(answer, { [PRIVATE]: "data:image/png;base64,AQID" });
  assert.ok(!asked.some((a) => a.url.startsWith("https://example.com")));
  assert.deepEqual(new Set(asked.filter((a) => a.token).map((a) => [a.url, a.token].join(" "))), new Set([`${PRIVATE} token gho_token`, `${VIDEO} token gho_token`]));
  asked.length = 0;
  assert.deepEqual(await imageCopies([PRIVATE, PUBLIC], ctx), answer);
  assert.deepEqual(asked, []);
});
