// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { exitTerminal, machine, sdk, session } from "../../test/sdk.tsx";
import plugin from "../src/web/index.tsx";
import { END_QUESTION, ShellPanel } from "../src/web/panel.tsx";

const user = userEvent.setup({ delay: null });

const draw = () => render(<ShellPanel machine={machine()} session={session()} params={{}} docked />);

describe("ShellPanel", () => {
  it("shows the terminal of the session's folder, under the working server and the folder", () => {
    draw();
    expect(screen.getByRole("heading", { name: "シェル" })).toBeTruthy();
    expect(screen.getByText("mac · /work/app")).toBeTruthy();
    expect(screen.getByRole("group", { name: "ターミナル m1/s1" })).toBeTruthy();
    expect(sdk.terminal).toHaveBeenLastCalledWith(expect.objectContaining({ machine: "m1", sessionId: "s1" }));
  });

  it("ends the shell with 終了 only once it is confirmed, telling what else ends", async () => {
    draw();
    await user.click(screen.getByRole("button", { name: "終了" }));
    const question = screen.getByRole("group", { name: "シェルの終了" });
    expect(question.textContent).toContain("シェルを終了しますか？動いているコマンドと、ほかのブラウザーのターミナルも終わります。");
    expect(screen.getByRole("button", { name: "終了" }).getAttribute("aria-expanded")).toBe("true");
    expect(sdk.endTerminal).not.toHaveBeenCalled();

    await user.click(screen.getByRole("button", { name: "終了する" }));
    expect(sdk.endTerminal).toHaveBeenCalledWith({ machine: "m1", sessionId: "s1" });
    await waitFor(() => expect(screen.queryByText(END_QUESTION)).toBeNull());
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "終了" }));
  });

  it("moves the focus to やめる when it asks, and back to 終了 when やめる is pressed", async () => {
    draw();
    await user.click(screen.getByRole("button", { name: "終了" }));
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "やめる" }));

    await user.keyboard("{Enter}");
    expect(sdk.endTerminal).not.toHaveBeenCalled();
    expect(screen.queryByText(END_QUESTION)).toBeNull();
    const endButton = screen.getByRole("button", { name: "終了" });
    expect(endButton.getAttribute("aria-expanded")).toBe("false");
    expect(document.activeElement).toBe(endButton);
  });

  it("says why the shell could not be ended, and keeps the focus on 終了", async () => {
    sdk.endTerminal.mockReturnValue({ ok: false, error: "このページで開いているターミナルがありません。" });
    draw();
    await user.click(screen.getByRole("button", { name: "終了" }));
    await user.click(screen.getByRole("button", { name: "終了する" }));
    expect((await screen.findByRole("alert")).textContent).toBe("このページで開いているターミナルがありません。");
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "終了" }));
    expect(document.activeElement).not.toBe(document.body);
    expect(sdk.nav.closePanel).not.toHaveBeenCalled();
  });

  it("closes the panel once the shell ended, by 終了 (no code) or by exit (a code)", () => {
    draw();
    expect(sdk.nav.closePanel).not.toHaveBeenCalled();
    act(() => exitTerminal({}));
    expect(sdk.nav.closePanel).toHaveBeenCalledTimes(1);
    act(() => exitTerminal({ code: 0 }));
    expect(sdk.nav.closePanel).toHaveBeenCalledTimes(2);
  });

  it("keeps the panel open when the terminal ended with an error, for the terminal to say why", () => {
    draw();
    act(() => exitTerminal({ error: "working server との接続が切れました。" }));
    expect(sdk.nav.closePanel).not.toHaveBeenCalled();
  });
});

describe("the header's item", () => {
  it("opens the shell panel in every session, without a daemon part of the plugin", () => {
    const [item] = plugin.sessionHeader ?? [];
    expect(item).toMatchObject({ id: "shell", label: "シェル", order: 450, panel: { id: "shell" } });
    expect(item?.when).toBeUndefined();
    expect(item?.useBadge).toBeUndefined();
    expect(plugin.sessionPanels?.shell).toBe(ShellPanel);
  });
});
