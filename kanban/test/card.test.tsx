// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import type { CallResult, LaunchResult, SendInputResult } from "@gasho/plugin-sdk";
import { callsOf, machine, NOW, sdk, session } from "../../test/sdk.tsx";
import { BlockDialog, Card, CardActionsContext, type CardActions } from "../src/web/card.tsx";
import type { KanbanCard, PlacedCard } from "../src/cards.ts";

const card = (over: Partial<KanbanCard> = {}): KanbanCard => ({
  id: "c1",
  repo: "4rtofl/app",
  repoPath: "/work/app",
  label: "issue-1-x",
  path: "/work/issue-1-x",
  branch: "feat/1-x",
  title: "feat/1-x",
  column: "mine",
  actions: [{ label: "実装する", text: "/issue-implement 1" }],
  sessions: [],
  ...over,
});

/** The card, with the dialog it asks the page for. */
function Page({ row, actions }: { row: PlacedCard; actions: Omit<CardActions, "askBlock"> }) {
  const [blocking, setBlocking] = useState<PlacedCard>();
  return (
    <CardActionsContext.Provider value={{ ...actions, askBlock: setBlocking }}>
      <Card row={row} now={NOW} where={{ machines: false, repos: false }} />
      <BlockDialog key={blocking?.card.id} row={blocking} onClose={() => setBlocking(undefined)} />
    </CardActionsContext.Provider>
  );
}

function draw(row: PlacedCard, actions: Partial<Omit<CardActions, "askBlock">> = {}) {
  // Counts the sessions being started, as the board does.
  let starting = 0;
  const begin = () => {
    starting++;
    return () => void starting--;
  };
  const given: Omit<CardActions, "askBlock"> = { notify: vi.fn(), dismiss: vi.fn(), reload: vi.fn(), askTrust: vi.fn(async () => false), begin, starting: () => starting, ...actions };
  render(<Page row={row} actions={given} />);
  return given;
}

const openMenu = (label: string) => userEvent.click(screen.getByRole("button", { name: `${label} のメニュー` }));

describe("a card's menu", () => {
  it("sends the board plugin's instruction to the Gasho session of the worktree used last", async () => {
    const older = session({ sessionId: "s-old", cwd: "/work/issue-1-x", managed: true, lastActivityAt: 1000 });
    const newer = session({ sessionId: "s-new", cwd: "/work/issue-1-x", managed: true, lastActivityAt: 2000 });
    const m = machine({ sessions: [older, newer], canLaunch: true });
    const actions = draw({
      machine: m,
      card: card({ sessions: [{ sessionId: "s-old", status: "idle", managed: true }, { sessionId: "s-new", status: "idle", managed: true }] }),
    });
    await openMenu("issue-1-x");
    await userEvent.click(screen.getByRole("menuitem", { name: "実装する" }));
    await waitFor(() => expect(sdk.sendInput).toHaveBeenCalledWith({ machine: "m1", sessionId: "s-new", text: "/issue-implement 1" }));
    expect(sdk.launchSession).not.toHaveBeenCalled();
    expect(actions.notify).toHaveBeenLastCalledWith({ text: "issue-1-x に「実装する」を送りました。", session: { machine: "m1", sessionId: "s-new" } });
  });

  it("starts a session in the worktree first when it has no Gasho session, and sends the instruction there", async () => {
    // A session started outside Gasho cannot be sent to, so it does not count.
    const term = session({ sessionId: "term", cwd: "/work/issue-1-x" });
    const actions = draw({ machine: machine({ canLaunch: true, sessions: [term] }), card: card({ sessions: [{ sessionId: "term", status: "idle" }] }) });
    await openMenu("issue-1-x");
    await userEvent.click(screen.getByRole("menuitem", { name: "実装する" }));
    await waitFor(() => expect(sdk.sendInput).toHaveBeenCalledWith({ machine: "m1", sessionId: "launched", text: "/issue-implement 1" }));
    expect(sdk.launchSession).toHaveBeenCalledWith({ machine: "m1", cwd: "/work/issue-1-x" });
    expect(actions.askTrust).not.toHaveBeenCalled();
  });

  it("asks the person before trusting the folder, and starts nothing when they decline", async () => {
    sdk.launchSession.mockReturnValue({ ok: false, error: "trust", needsTrust: true, trustWarnings: [".mcp.json があります"] });
    const actions = draw({ machine: machine({ canLaunch: true }), card: card() }, { askTrust: vi.fn(async () => false) });
    await openMenu("issue-1-x");
    await userEvent.click(screen.getByRole("menuitem", { name: "実装する" }));
    await waitFor(() => expect(actions.askTrust).toHaveBeenCalledWith({ path: "/work/issue-1-x", warnings: [".mcp.json があります"] }));
    expect(sdk.launchSession).toHaveBeenCalledTimes(1);
    expect(sdk.sendInput).not.toHaveBeenCalled();
  });

  it("starts the session trusting the folder once the person agrees", async () => {
    sdk.launchSession.mockReturnValueOnce({ ok: false, error: "trust", needsTrust: true }).mockReturnValueOnce({ ok: true, sessionId: "trusted" });
    draw({ machine: machine({ canLaunch: true }), card: card() }, { askTrust: vi.fn(async () => true) });
    await openMenu("issue-1-x");
    await userEvent.click(screen.getByRole("menuitem", { name: "実装する" }));
    await waitFor(() => expect(sdk.sendInput).toHaveBeenCalledWith(expect.objectContaining({ sessionId: "trusted" })));
    expect(sdk.launchSession).toHaveBeenLastCalledWith({ machine: "m1", cwd: "/work/issue-1-x", trust: true });
  });

  it("shows why a session did not start, and sends nothing", async () => {
    sdk.launchSession.mockReturnValue({ ok: false, error: "claude が見つかりません" });
    const actions = draw({ machine: machine({ canLaunch: true }), card: card() });
    await openMenu("issue-1-x");
    await userEvent.click(screen.getByRole("menuitem", { name: "実装する" }));
    await waitFor(() => expect(actions.notify).toHaveBeenLastCalledWith({ text: "claude が見つかりません", tone: "danger" }));
    expect(sdk.sendInput).not.toHaveBeenCalled();
  });

  it("opens the session it starts from 「セッションを起動して開く」", async () => {
    draw({ machine: machine({ canLaunch: true }), card: card({ actions: undefined }) });
    await openMenu("issue-1-x");
    await userEvent.click(screen.getByRole("menuitem", { name: "セッションを起動して開く" }));
    await waitFor(() => expect(sdk.nav.openSession).toHaveBeenCalledWith("m1", "launched"));
  });

  describe("chosen again before the session has started", () => {
    /** Claude Code and the session answer only when the test says. */
    const slow = () => {
      const launches: ((r: LaunchResult) => void)[] = [];
      const sends: ((r: CallResult<SendInputResult>) => void)[] = [];
      sdk.launchSession.mockImplementation(() => new Promise<LaunchResult>((resolve) => launches.push(resolve)) as unknown as LaunchResult);
      sdk.sendInput.mockImplementation(() => new Promise((resolve) => sends.push(resolve)) as unknown as CallResult<SendInputResult>);
      return { launches, sends };
    };
    const choose = async (item: string) => {
      await openMenu("issue-1-x");
      await userEvent.click(screen.getByRole("menuitem", { name: item }));
    };

    it("starts one session, and opens it", async () => {
      const { launches } = slow();
      draw({ machine: machine({ canLaunch: true }), card: card() });
      await choose("セッションを起動して開く");
      await choose("セッションを起動して開く");
      expect(sdk.launchSession).toHaveBeenCalledTimes(1);
      await act(async () => launches[0]!({ ok: true, sessionId: "one" }));
      expect(new Set(sdk.nav.openSession.mock.calls.map(([m, id]) => `${m}/${id}`))).toEqual(new Set(["m1/one"]));
    });

    it("sends the instructions to that one session, each once the one before was sent", async () => {
      const { launches, sends } = slow();
      draw({ machine: machine({ canLaunch: true }), card: card({ actions: [{ label: "実装する", text: "/issue-implement 1" }, { label: "レビューする", text: "/review" }] }) });
      await choose("実装する");
      await choose("レビューする");
      expect(sdk.launchSession).toHaveBeenCalledTimes(1);
      await act(async () => launches[0]!({ ok: true, sessionId: "one" }));
      const sent = () => sdk.sendInput.mock.calls.map(([input]) => [input.sessionId, input.text]);
      expect(sent()).toEqual([["one", "/issue-implement 1"]]);
      await act(async () => sends[0]!({ ok: true, data: { queued: false } }));
      expect(sent()).toEqual([["one", "/issue-implement 1"], ["one", "/review"]]);
      await act(async () => sends[1]!({ ok: true, data: { queued: false } }));
    });

    it("starts one anew once that one did not start", async () => {
      const { launches } = slow();
      const actions = draw({ machine: machine({ canLaunch: true }), card: card() });
      await choose("セッションを起動して開く");
      await choose("セッションを起動して開く");
      await act(async () => launches[0]!({ ok: false, error: "claude が見つかりません" }));
      expect(actions.notify).toHaveBeenLastCalledWith({ text: "claude が見つかりません", tone: "danger" });
      expect(sdk.launchSession).toHaveBeenCalledTimes(1);
      await choose("セッションを起動して開く");
      expect(sdk.launchSession).toHaveBeenCalledTimes(2);
      await act(async () => launches[1]!({ ok: true, sessionId: "two" }));
      expect(sdk.nav.openSession).toHaveBeenLastCalledWith("m1", "two");
    });
  });

  it("offers no instruction for a pull request without a worktree, and says why", async () => {
    draw({
      machine: machine({ canLaunch: true }),
      card: card({ label: "PR #7", path: undefined, pr: { number: 7, url: "https://github.com/4rtofl/app/pull/7", state: "open" } }),
    });
    await openMenu("PR #7");
    expect(screen.getByRole("menuitem", { name: "実装する" }).getAttribute("aria-disabled")).toBe("true");
    expect(screen.queryByRole("menuitem", { name: "セッションを起動して開く" })).toBeNull();
    expect(screen.getByText("worktree が無いので、セッションを起動できません。")).toBeTruthy();
    expect(screen.getByRole("menuitem", { name: /PR #7 を GitHub で開く/ }).getAttribute("href")).toBe("https://github.com/4rtofl/app/pull/7");
  });

  it("offers no instruction when the working server cannot start sessions and the worktree has none of Gasho's", async () => {
    draw({ machine: machine({ canLaunch: false }), card: card() });
    await openMenu("issue-1-x");
    expect(screen.getByRole("menuitem", { name: "実装する" }).getAttribute("aria-disabled")).toBe("true");
    expect(screen.getByText("この working server では、Gasho からセッションを起動できません。")).toBeTruthy();
  });
});

describe("Blocked", () => {
  it("puts the card in Blocked with the note written for it, and asks for the board again", async () => {
    const actions = draw({ machine: machine({ canLaunch: true }), card: card() });
    await openMenu("issue-1-x");
    await userEvent.click(screen.getByRole("menuitem", { name: "Blocked にする" }));
    const dialog = await screen.findByRole("dialog");
    await userEvent.type(within(dialog).getByRole("textbox", { name: "待っていること" }), " レビューの返事 ");
    await userEvent.click(within(dialog).getByRole("button", { name: "Blocked にする" }));
    await waitFor(() => expect(callsOf("block")).toEqual([{ primary: "/work/app", path: "/work/issue-1-x", note: "レビューの返事" }]));
    expect(actions.reload).toHaveBeenCalledWith("m1");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("puts a pull request without a worktree in Blocked by its number, with an empty note", async () => {
    draw({ machine: machine(), card: card({ label: "PR #7", path: undefined, branch: undefined, pr: { number: 7, url: "https://github.com/4rtofl/app/pull/7", state: "open" } }) });
    await openMenu("PR #7");
    await userEvent.click(screen.getByRole("menuitem", { name: "Blocked にする" }));
    await userEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Blocked にする" }));
    await waitFor(() => expect(callsOf("block")).toEqual([{ primary: "/work/app", pr: 7, note: "" }]));
  });

  it("keeps the dialog and says why when the working server refuses", async () => {
    sdk.call.mockReturnValue({ ok: false, error: "このカードは Blocked にできません。" });
    const actions = draw({ machine: machine(), card: card() });
    await openMenu("issue-1-x");
    await userEvent.click(screen.getByRole("menuitem", { name: "Blocked にする" }));
    const dialog = await screen.findByRole("dialog");
    await userEvent.click(within(dialog).getByRole("button", { name: "Blocked にする" }));
    await waitFor(() => expect(actions.notify).toHaveBeenLastCalledWith({ text: "このカードは Blocked にできません。", tone: "danger" }));
    expect(screen.getByRole("dialog")).toBeTruthy();
    expect(actions.reload).not.toHaveBeenCalled();
  });

  it("shows the note and how long it has waited, keeps the board plugin's instructions on the menu, and takes it out", async () => {
    const blocked = { primary: "/work/app", path: "/work/issue-1-x", note: "レビューの返事", at: NOW - 3 * 3600_000 };
    const actions = draw({ machine: machine({ canLaunch: true }), card: card({ column: "blocked", blocked }) });
    expect(screen.getByText("レビューの返事")).toBeTruthy();
    expect(screen.getByText("3 時間前")).toBeTruthy();
    await openMenu("issue-1-x");
    expect(screen.getByRole("menuitem", { name: "実装する" })).toBeTruthy();
    expect(screen.queryByRole("menuitem", { name: "Blocked にする" })).toBeNull();
    await userEvent.click(screen.getByRole("menuitem", { name: "Blocked を外す" }));
    await waitFor(() => expect(callsOf("unblock")).toEqual([{ primary: "/work/app", path: "/work/issue-1-x" }]));
    expect(actions.reload).toHaveBeenCalledWith("m1");
  });

  it("is not offered for a card whose pull request is merged", async () => {
    draw({ machine: machine(), card: card({ pr: { number: 3, url: "https://github.com/4rtofl/app/pull/3", state: "merged" } }) });
    await openMenu("issue-1-x");
    expect(screen.queryByRole("menuitem", { name: "Blocked にする" })).toBeNull();
  });
});

describe("a card", () => {
  it("opens a Gasho session of its worktree from the session's button on it", async () => {
    const s = session({ sessionId: "s1", cwd: "/work/issue-1-x", managed: true, name: "実装" });
    draw({ machine: machine({ sessions: [s] }), card: card({ sessions: [{ sessionId: "s1", status: "busy", managed: true }] }) });
    await userEvent.click(screen.getByRole("button", { name: "実装" }));
    expect(sdk.nav.openSession).toHaveBeenCalledWith("m1", "s1");
  });
});
