// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { answerCalls, callsOf, machine, respond, sdk } from "../../test/sdk.tsx";
import { ReposDialog } from "../src/web/repos-dialog.tsx";
import type { PluginSet } from "../src/board-code.ts";
import { MAX_REPOS, type RepoOption } from "../src/types.ts";

const options: RepoOption[] = [
  { path: "/work/app", github: "4rtofl/app" },
  { path: "/work/lib", github: "4rtofl/lib" },
];
type Watch = { paths: string[]; plugins: Record<string, string> } | undefined;
const plugins: PluginSet = { dir: "/data/kanban/plugins", version: "1", names: ["example"], plugins: [], problems: [] };

function draw({
  watched = () => ({ paths: ["/work/app"], plugins: {} }),
  machines = [machine()],
  pluginSet = () => plugins,
}: { watched?: (id: string) => Watch; machines?: ReturnType<typeof machine>[]; pluginSet?: (id: string) => PluginSet | undefined } = {}) {
  const onClose = vi.fn();
  const reload = vi.fn();
  const view = render(<ReposDialog open onClose={onClose} machines={machines} watched={watched} pluginSet={pluginSet} reload={reload} />);
  return { onClose, reload, rerender: (w: (id: string) => Watch) => view.rerender(<ReposDialog open onClose={onClose} machines={machines} watched={w} pluginSet={pluginSet} reload={reload} />) };
}

const addButton = (repo: string) => screen.getByRole("button", { name: `${repo} を追加` });
const dropButton = (repo: string) => screen.getByRole("button", { name: `${repo} を外す` });
const save = () => userEvent.click(screen.getByRole("button", { name: "保存" }));

describe("ReposDialog", () => {
  it("closes without asking anything when nothing changed", async () => {
    respond({ options: { data: options } });
    const { onClose } = draw();
    await save();
    expect(sdk.call).not.toHaveBeenCalled();
    expect(onClose).toHaveBeenCalled();
  });

  it("saves the repositories added, reads the board again and closes", async () => {
    respond({ options: { data: options } });
    const { onClose, reload } = draw();
    await userEvent.click(addButton("4rtofl/lib"));
    await save();
    expect(sdk.call).toHaveBeenCalledWith({ machine: "m1", method: "watch", params: { paths: ["/work/app", "/work/lib"], plugins: {} }, summary: "表示するリポジトリを 2 個にする" });
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(reload).toHaveBeenCalledWith("m1");
  });

  it("keeps the dialog open with the working server's error when saving fails", async () => {
    respond({ options: { data: options } });
    answerCalls({ watch: { ok: false, error: "書き込めません" } });
    const { onClose, reload } = draw();
    await userEvent.click(addButton("4rtofl/lib"));
    await save();
    expect(await screen.findByText("mac：書き込めません")).toBeTruthy();
    expect(onClose).not.toHaveBeenCalled();
    expect(reload).toHaveBeenCalledWith("m1");
  });

  it("asks only the working servers whose choice changed", async () => {
    respond({ options: { data: options } });
    const machines = [machine({ id: "m1", name: "mac" }), machine({ id: "m2", name: "linux" })];
    draw({ machines, watched: () => ({ paths: ["/work/app"], plugins: {} }) });
    const [, onLinux] = screen.getAllByRole("button", { name: "4rtofl/lib を追加" });
    await userEvent.click(onLinux!);
    await save();
    expect(sdk.call).toHaveBeenCalledTimes(1);
    expect(sdk.call).toHaveBeenCalledWith(expect.objectContaining({ machine: "m2" }));
  });

  it("gives a repository taken off back to the left column, with its board plugin dropped", async () => {
    respond({ options: { data: options } });
    draw({ watched: () => ({ paths: ["/work/app"], plugins: { "/work/app": "example" } }) });
    expect(screen.getByRole("button", { name: "4rtofl/app（選択中）" })).toHaveProperty("disabled", true);
    await userEvent.click(dropButton("4rtofl/app"));
    expect(screen.getByText("リポジトリが選ばれていません")).toBeTruthy();
    await userEvent.click(addButton("4rtofl/app"));
    await save();
    expect(callsOf("watch")).toEqual([{ paths: ["/work/app"], plugins: {} }]);
  });

  it("lists in the right column the repositories chosen before that are gone or not on GitHub, so that they can be taken off", async () => {
    respond({ options: { data: [...options, { path: "/work/local" }] } });
    draw({ watched: () => ({ paths: ["/work/app", "/work/gone", "/work/local"], plugins: {} }) });
    expect(screen.getByText("見つかりません")).toBeTruthy();
    expect(screen.getByText("GitHub にありません")).toBeTruthy();
    await userEvent.click(dropButton("/work/gone"));
    await userEvent.click(dropButton("/work/local"));
    await save();
    expect(callsOf("watch")).toEqual([{ paths: ["/work/app"], plugins: {} }]);
  });

  it("says how many repositories not on GitHub cannot be chosen", () => {
    respond({ options: { data: [...options, { path: "/work/local" }] } });
    draw();
    expect(screen.getByText("GitHub 以外のリポジトリ（1）は選べません")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /\/work\/local/ })).toBeNull();
  });

  it("lets no more repositories be added once a working server watches as many as it can", () => {
    const many = Array.from({ length: MAX_REPOS + 1 }, (_, i) => ({ path: `/work/r${i}`, github: `4rtofl/r${i}` }));
    respond({ options: { data: many } });
    draw({ watched: () => ({ paths: many.slice(0, MAX_REPOS).map((o) => o.path), plugins: {} }) });
    expect(addButton(`4rtofl/r${MAX_REPOS}`)).toHaveProperty("disabled", true);
    expect(screen.getByText(`${MAX_REPOS} / ${MAX_REPOS}`)).toBeTruthy();
  });

  it("narrows the left column to the repositories whose name or folder has what is typed", async () => {
    respond({ options: { data: options } });
    draw();
    await userEvent.type(screen.getByPlaceholderText("リポジトリを探す"), "LIB");
    expect(addButton("4rtofl/lib")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "4rtofl/app（選択中）" })).toBeNull();
    await userEvent.clear(screen.getByPlaceholderText("リポジトリを探す"));
    await userEvent.type(screen.getByPlaceholderText("リポジトリを探す"), "nothing");
    expect(screen.getByText("一致するリポジトリがありません")).toBeTruthy();
  });

  it("starts a working server whose board arrives while the dialog is open from what it watches", async () => {
    respond({ options: { data: options } });
    const { rerender } = draw({ watched: () => undefined });
    rerender(() => ({ paths: ["/work/app"], plugins: {} }));
    await userEvent.click(addButton("4rtofl/lib"));
    await save();
    expect(callsOf("watch")).toEqual([{ paths: ["/work/app", "/work/lib"], plugins: {} }]);
  });

  it("saves the board plugin chosen for a chosen repository", async () => {
    respond({ options: { data: options } });
    draw();
    await userEvent.selectOptions(screen.getByRole("combobox", { name: "4rtofl/app のカンバン用のプラグイン" }), "example");
    await save();
    expect(sdk.call).toHaveBeenCalledWith(expect.objectContaining({ params: { paths: ["/work/app"], plugins: { "/work/app": "example" } }, summary: "repo ごとのカンバン用のプラグインを変える" }));
  });

  it("offers the board plugins of the working server's folder, marking those it cannot load and the one chosen before that is gone", () => {
    respond({ options: { data: options } });
    draw({
      watched: () => ({ paths: ["/work/app"], plugins: { "/work/app": "old" } }),
      pluginSet: () => ({ ...plugins, names: ["example", "draft"], problems: [{ plugin: "draft", file: "draft/index.ts", line: 3, error: "SyntaxError" }] }),
    });
    const select = screen.getByRole("combobox", { name: "4rtofl/app のカンバン用のプラグイン" });
    expect(within(select).getAllByRole("option").map((o) => o.textContent)).toEqual(["プラグインなし", "example", "draft（読み込めません）", "old（ありません）"]);
  });
});
