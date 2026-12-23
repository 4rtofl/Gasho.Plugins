// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The list of templates below their setting (src/web/settings.tsx), while a save is on its way to the Gasho server.
import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";
import { scene, sdk, set } from "../../test/sdk.tsx";
import { TemplateSettings } from "../src/web/settings.tsx";

const template = (body: string, name = "レビューする") => [{ name, body }];
const body = () => screen.getByRole<HTMLTextAreaElement>("textbox", { name: "テンプレート 1 の本文" });
const button = () => screen.getByRole<HTMLButtonElement>("button", { name: "保存" });
const kept = () => JSON.parse(scene.settings.templates as string) as unknown;

describe("TemplateSettings, while it saves", () => {
  /** Ends the save under way. */
  let saved = () => {};
  beforeEach(() => {
    set({ settings: { templates: JSON.stringify(template("前の文")) } });
    sdk.setSetting.mockImplementation(() => new Promise<void>((r) => (saved = r)));
    render(<TemplateSettings />);
  });

  it("keeps what is written meanwhile, to be saved next", async () => {
    await userEvent.type(body(), "と次の文");
    await userEvent.click(button());
    await userEvent.type(body(), "と書き足した文");
    await act(async () => saved());
    expect(kept()).toEqual(template("前の文と次の文"));
    expect(body().value).toBe("前の文と次の文と書き足した文");
    expect(button().disabled).toBe(false);
    await userEvent.click(button());
    await act(async () => saved());
    expect(kept()).toEqual(template("前の文と次の文と書き足した文"));
    expect(button().disabled).toBe(true);
  });

  it("keeps the text of before the save, when it is put back meanwhile", async () => {
    await userEvent.type(body(), "と次の文");
    await userEvent.click(button());
    await userEvent.clear(body());
    await userEvent.type(body(), "前の文");
    await act(async () => saved());
    expect(kept()).toEqual(template("前の文と次の文"));
    expect(body().value).toBe("前の文");
    expect(button().disabled).toBe(false);
  });

  it("shows the list as it was saved, when nothing is changed meanwhile", async () => {
    const name = screen.getByRole<HTMLInputElement>("textbox", { name: "テンプレート 1 の名前" });
    await userEvent.type(name, "だけ ");
    await userEvent.click(button());
    await act(async () => saved());
    expect(kept()).toEqual(template("前の文", "レビューするだけ"));
    expect(name.value).toBe("レビューするだけ");
    expect(button().disabled).toBe(true);
  });
});
