// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { exitTerminal, machine, sdk, session } from "../../test/sdk.tsx";
import plugin from "../src/web/index.tsx";
import { ShellPanel } from "../src/web/panel.tsx";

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

  it("ends the shell as soon as 終了 is pressed, without asking", async () => {
    draw();
    await user.click(screen.getByRole("button", { name: "終了" }));
    expect(sdk.endTerminal).toHaveBeenCalledTimes(1);
    expect(sdk.endTerminal).toHaveBeenCalledWith({ machine: "m1", sessionId: "s1" });
  });

  it("says why the shell could not be ended, and keeps the panel open", async () => {
    sdk.endTerminal.mockReturnValue({ ok: false, error: "このページで開いているターミナルがありません。" });
    draw();
    await user.click(screen.getByRole("button", { name: "終了" }));
    expect((await screen.findByRole("alert")).textContent).toBe("このページで開いているターミナルがありません。");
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
