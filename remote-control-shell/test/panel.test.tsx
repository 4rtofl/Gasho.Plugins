import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { machine, sdk, session } from "../../test/sdk.tsx";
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

  it("ends the shell with 終了 only once it is confirmed", async () => {
    draw();
    await user.click(screen.getByRole("button", { name: "終了" }));
    expect(screen.getByText("シェルを終了しますか？")).toBeTruthy();
    expect(sdk.endTerminal).not.toHaveBeenCalled();

    await user.click(screen.getByRole("button", { name: "終了する" }));
    expect(sdk.endTerminal).toHaveBeenCalledWith({ machine: "m1", sessionId: "s1" });
    expect(screen.queryByText("シェルを終了しますか？")).toBeNull();
    expect(screen.getByRole("button", { name: "終了" })).toBeTruthy();
  });

  it("leaves the shell running when the question is answered with やめる", async () => {
    draw();
    await user.click(screen.getByRole("button", { name: "終了" }));
    await user.click(screen.getByRole("button", { name: "やめる" }));
    expect(sdk.endTerminal).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "終了" })).toBeTruthy();
  });

  it("says why the shell could not be ended", async () => {
    sdk.endTerminal.mockReturnValue({ ok: false, error: "このページで開いているターミナルがありません。" });
    draw();
    await user.click(screen.getByRole("button", { name: "終了" }));
    await user.click(screen.getByRole("button", { name: "終了する" }));
    expect((await screen.findByRole("alert")).textContent).toBe("このページで開いているターミナルがありません。");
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
