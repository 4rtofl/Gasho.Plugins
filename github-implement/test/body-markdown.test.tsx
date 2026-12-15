// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The Markdown of a body, a comment or a review gets the daemon part's copies of the images pasted on GitHub in it.
import { render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import { lastRequest, sdk } from "../../test/sdk.tsx";
import { BodyMarkdown } from "../src/web/item/body-markdown.tsx";
import { detail, itemScreen, reads } from "./render.tsx";

const PRIVATE = "https://github.com/user-attachments/assets/6ccdf6c6-91fd-4d53-86ba-ef9e6236b80e";
const COPY = "data:image/png;base64,AQID";

it("asks the working server for copies of the images pasted on GitHub, and gives Markdown what it answers", () => {
  reads({ images: { data: { [PRIVATE]: COPY } } });
  render(itemScreen(detail(), <BodyMarkdown text={`見て\n\n<img alt="画面" src="${PRIVATE}">`} />));
  expect(lastRequest("read")).toMatchObject({ machine: "m1", params: { op: "images", urls: [PRIVATE] } });
  expect(screen.getByAltText(PRIVATE).getAttribute("src")).toBe(COPY);
});

it("asks nothing for a text without images pasted on GitHub", () => {
  render(itemScreen(detail(), <BodyMarkdown text="![外の画像](https://example.com/a.png)" />));
  expect(sdk.request).not.toHaveBeenCalled();
});
