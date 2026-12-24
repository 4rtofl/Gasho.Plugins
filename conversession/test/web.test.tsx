// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { CallResult, MachineInfo } from "@gasho/plugin-sdk";
import { answerCalls, callsOf, changed, machine, NOW, respond, sdk, set } from "../../test/sdk.tsx";
import type { MeetingEntry, MeetingSnapshot, MeetingSummary } from "../src/types.ts";
import plugin from "../src/web/index.tsx";
import { MeetingView } from "../src/web/meeting-view.tsx";
import { availableMinutesModels, availableModels, computeTimelineSides, defaultMinutesWriter, defaultRouter } from "../src/web/models.ts";
import { ConversessionPage } from "../src/web/page.tsx";
import { Settings } from "../src/web/settings.tsx";

const ID1 = "11111111-1111-4111-8111-111111111111";
const ID2 = "22222222-2222-4222-8222-222222222222";

const server = (over: Partial<MachineInfo> = {}): MachineInfo =>
  machine({
    models: [
      { id: "opus", name: "Opus 5.5" },
      { id: "sonnet", name: "Sonnet 5.5" },
      { id: "haiku", name: "Haiku 5.5" },
    ],
    agents: {
      claude: { status: "available", canLaunch: true },
      codex: {
        status: "available",
        canLaunch: true,
        models: [{ id: "gpt-5.4", name: "GPT-5.4", efforts: ["low", "medium", "high", "xhigh"], defaultEffort: "medium" }],
      },
      antigravity: {
        status: "available",
        canLaunch: true,
        models: [{ id: "gemini-3", name: "Gemini 3", efforts: ["low", "high"] }],
      },
    },
    ...over,
  });

const summary = (over: Partial<MeetingSummary> = {}): MeetingSummary => ({
  id: ID1,
  topic: "Rust 書き直し",
  createdAt: NOW - 60_000,
  updatedAt: NOW - 30_000,
  status: "discussing",
  paused: false,
  durationMinutes: 15,
  elapsedMs: 120_000,
  runningSince: NOW,
  aiTurnCount: 3,
  maxTurns: 80,
  participantCount: 2,
  entryCount: 3,
  ...over,
});

const snapshot = (over: Partial<MeetingSnapshot> = {}): MeetingSnapshot => ({
  id: ID1,
  topic: "社内ツールを Rust で書き直すべきか",
  createdAt: NOW - 60_000,
  updatedAt: NOW - 10_000,
  durationMinutes: 15,
  maxTurns: 80,
  participants: [
    { id: "p1", agent: "claude", model: "opus", modelLabel: "Opus 5.5", effort: "medium", name: "Opus", colorIndex: 0, status: "active", consecutiveFailures: 0, turnCount: 2, researching: null },
    { id: "p2", agent: "codex", model: "gpt-5.4", modelLabel: "GPT-5.4", effort: "medium", name: "GPT-5.4", colorIndex: 1, status: "active", consecutiveFailures: 0, turnCount: 1, researching: null },
  ],
  router: { agent: "claude", model: "haiku", modelLabel: "Haiku 5.5", effort: "low" },
  minutesWriter: { agent: "claude", model: "opus", modelLabel: "Opus 5.5", effort: "high" },
  status: "discussing",
  phase: "mid",
  elapsedMs: 500_000,
  runningSince: NOW,
  aiTurnCount: 3,
  maxResearch: 5,
  researchCount: 0,
  manualPaused: false,
  handRaised: null,
  paused: false,
  wrapUpRequested: false,
  speakingParticipantIds: [],
  generatingMinutes: false,
  lastSeq: 3,
  entries: [
    { seq: 1, kind: "ai", participantId: "p1", at: NOW - 50_000, stage: "opening", speech: "速度の恩恵は大きいです。", monologue: "ただ学習コストが気になる。" },
    { seq: 2, kind: "human", at: NOW - 40_000, text: "チームは3人です。" },
    { seq: 3, kind: "ai", participantId: "p1", at: NOW - 30_000, stage: "discussing", speech: "3人だと保守負荷が重いですね。", monologue: null },
  ],
  ...over,
});

/** Lets the tab be seen, or hides it. */
function show(state: "visible" | "hidden"): void {
  vi.spyOn(document, "visibilityState", "get").mockReturnValue(state);
  act(() => void document.dispatchEvent(new Event("visibilitychange")));
}

describe("models.ts", () => {
  it("lists only Claude Code and Codex models, falls back to daemonCodexModels when machine.agents.codex.models is absent, and excludes Antigravity", () => {
    const models = availableModels(server());
    expect(models.some((m) => m.agent === "claude" && m.model === "opus")).toBe(true);
    expect(models.some((m) => m.agent === "codex" && m.model === "gpt-5.4")).toBe(true);
    expect(models.some((m) => m.label.includes("Gemini"))).toBe(false);
    expect(defaultRouter(models)).toMatchObject({ agent: "claude", model: "haiku", effort: "low" });
    expect(defaultMinutesWriter(models)).toMatchObject({ agent: "claude", model: "opus", effort: "high" });

    // Working server where gasho-daemon has not connected to Codex yet (agents.codex.models is undefined).
    const noModelsMachine = server({
      agents: {
        claude: { status: "available", canLaunch: true },
        codex: { status: "available", canLaunch: true },
      },
    });
    const fallback = availableModels(noModelsMachine, [
      { id: "gpt-6.3-astra", name: "GPT-6.3-Astra", efforts: ["low", "medium", "ultra"], defaultEffort: "low" },
      { id: "gpt-6.2-sol", name: "GPT-6.2-Sol", efforts: ["low", "medium", "high"], defaultEffort: "medium" },
    ]);
    expect(fallback.filter((m) => m.agent === "codex").map((m) => m.model)).toEqual(["gpt-6.3-astra", "gpt-6.2-sol"]);
    expect(fallback.find((m) => m.model === "gpt-6.3-astra")?.efforts).toEqual(["low", "medium", "ultra"]);
  });

  it("exposes Antigravity models only in availableMinutesModels and keeps defaultMinutesWriter on Claude/Codex", () => {
    const minutesModels = availableMinutesModels(server());
    expect(minutesModels.some((m) => m.agent === "antigravity" && m.model === "gemini-3")).toBe(true);
    // Default minutes writer stays Claude/Codex even when Antigravity is present.
    expect(defaultMinutesWriter(minutesModels)).toMatchObject({ agent: "claude", model: "opus", effort: "high" });

    // Even when only Antigravity is passed, defaultMinutesWriter never picks Antigravity.
    const agyOnly = minutesModels.filter((m) => m.agent === "antigravity");
    expect(defaultMinutesWriter(agyOnly)).toBeUndefined();

    // Daemon fallback when machine.agents.antigravity.models is absent (including effort-less model).
    const unpolledAgy = server({
      agents: {
        claude: { status: "available", canLaunch: true },
        codex: { status: "available", canLaunch: true },
        antigravity: { status: "available", canLaunch: true },
      },
    });
    const withDaemonAgy = availableMinutesModels(unpolledAgy, undefined, [
      { id: "gemini-4-neon", name: "Gemini 4 Neon", efforts: ["low", "medium", "high", "xhigh"], defaultEffort: "high" },
      { id: "gemini-pro-orchestrator", name: "Orchestrator (Carbon)", efforts: [] },
    ]);
    expect(withDaemonAgy.filter((m) => m.agent === "antigravity").map((m) => m.model)).toEqual([
      "gemini-4-neon",
      "gemini-pro-orchestrator",
    ]);
    expect(withDaemonAgy.find((m) => m.model === "gemini-pro-orchestrator")?.efforts).toEqual([]);
  });

  it("flips left/right side on AI speaker change and preserves reference AI across human messages (Spec 9)", () => {
    const entries: MeetingEntry[] = [
      { seq: 1, kind: "ai", participantId: "p1", at: 1, stage: "opening", speech: "a", monologue: null },
      { seq: 2, kind: "human", at: 2, text: "human" },
      { seq: 3, kind: "ai", participantId: "p1", at: 3, stage: "discussing", speech: "b", monologue: null },
      { seq: 4, kind: "ai", participantId: "p2", at: 4, stage: "discussing", speech: "c", monologue: null },
      { seq: 5, kind: "ai", participantId: "p2", at: 5, stage: "discussing", speech: "d", monologue: null },
      { seq: 6, kind: "ai", participantId: "p1", at: 6, stage: "discussing", speech: "e", monologue: null },
    ];
    const sides = computeTimelineSides(entries);
    expect(sides.get(1)).toBe("left");
    expect(sides.get(3)).toBe("left"); // same AI even after human message
    expect(sides.get(4)).toBe("right"); // changed AI -> flip
    expect(sides.get(5)).toBe("right"); // consecutive same AI -> stay
    expect(sides.get(6)).toBe("left"); // changed AI -> flip back
  });
});

describe("ConversessionPage & NewMeeting", () => {
  it("registers sidebar item, page, and settings", () => {
    expect(plugin.sidebar?.[0]?.label).toBe("Conversession");
    expect(plugin.pages?.conversession).toBeDefined();
    expect(plugin.settings).toBe(Settings);
  });

  it("shows new meeting setup with defaults and starts a meeting", async () => {
    const user = userEvent.setup();
    set({ machines: [server()] });
    respond({ list: { data: { meetings: [], activeMeetingId: null } } });
    answerCalls({ start: { ok: true, data: snapshot() } });

    render(<ConversessionPage params={{}} />);
    expect(screen.getByRole("heading", { name: "新しい会議" })).toBeTruthy();
    expect(screen.getByLabelText("制限時間（分）")).toHaveProperty("value", "15");
    expect(screen.getByLabelText("発言数の上限（AI の合計）")).toHaveProperty("value", "80");

    // Add a 3rd AI participant
    await user.click(screen.getByRole("button", { name: "AI を追加" }));
    expect(screen.getByText(/参加 AI（3 \/ 5 体）/)).toBeTruthy();

    // Fill topic and submit
    await user.type(screen.getByLabelText("議題"), "社内ツールを Rust で書き直すべきか");
    await user.click(screen.getByRole("button", { name: "会議を始める" }));

    await waitFor(() => expect(callsOf("start")).toHaveLength(1));
    expect(callsOf("start")[0]).toMatchObject({
      topic: "社内ツールを Rust で書き直すべきか",
      durationMinutes: 15,
      maxTurns: 80,
      router: { agent: "claude", model: "haiku", effort: "low" },
      minutesWriter: { agent: "claude", model: "opus", effort: "high" },
    });
    expect(sdk.nav.openPage).toHaveBeenCalledWith("conversession", { machine: "m1", meeting: ID1 });
  });

  it("loads Codex models from the daemon models method when machine.agents.codex.models is absent", async () => {
    const user = userEvent.setup();
    const unpolledCodex = server({
      agents: {
        claude: { status: "available", canLaunch: true },
        codex: { status: "available", canLaunch: true },
      },
    });
    set({ machines: [unpolledCodex] });
    respond({
      list: { data: { meetings: [], activeMeetingId: null } },
      models: {
        data: {
          codex: [
            { id: "gpt-6.3-astra", name: "GPT-6.3-Astra", efforts: ["low", "medium", "high", "ultra"], defaultEffort: "low" },
            { id: "gpt-6.2-sol", name: "GPT-6.2-Sol", efforts: ["low", "medium", "high"], defaultEffort: "medium" },
          ],
        },
      },
    });
    answerCalls({ start: { ok: true, data: snapshot() } });

    render(<ConversessionPage params={{}} />);

    // Participant 2 (Codex) is upgraded from placeholder to concrete Codex model and offers both Codex models.
    const p2Model = await screen.findByLabelText(/参加 AI 2.*のモデル/);
    expect(within(p2Model).getByRole("option", { name: "GPT-6.3-Astra" })).toBeTruthy();
    expect(within(p2Model).getByRole("option", { name: "GPT-6.2-Sol" })).toBeTruthy();

    await user.selectOptions(p2Model, "codex:gpt-6.2-sol");
    await user.type(screen.getByLabelText("議題"), "Codex モデル選択テスト");
    await user.click(screen.getByRole("button", { name: "会議を始める" }));

    await waitFor(() => expect(callsOf("start")).toHaveLength(1));
    expect(callsOf("start")[0]).toMatchObject({
      participants: expect.arrayContaining([expect.objectContaining({ agent: "codex", model: "gpt-6.2-sol", modelLabel: "GPT-6.2-Sol" })]),
    });
  });

  it("offers Antigravity only in the minutes writer picker, keeps Claude/Codex default, and shows Google terms & log notice when selected", async () => {
    const user = userEvent.setup();
    set({ machines: [server()] });
    respond({ list: { data: { meetings: [], activeMeetingId: null } } });
    answerCalls({ start: { ok: true, data: snapshot() } });

    render(<ConversessionPage params={{}} />);

    // Participant and router pickers must NOT include Antigravity.
    const p1Model = screen.getByLabelText(/参加 AI 1.*のモデル/);
    const routerModel = screen.getByLabelText("ルーターのモデル");
    const minutesModel = screen.getByLabelText("議事録担当のモデル");
    expect(within(p1Model).queryByRole("option", { name: "Gemini 3" })).toBeNull();
    expect(within(routerModel).queryByRole("option", { name: "Gemini 3" })).toBeNull();
    expect(within(minutesModel).getByRole("option", { name: "Gemini 3" })).toBeTruthy();

    // Default minutes writer is Claude Opus; notice is hidden until Antigravity is selected.
    expect(minutesModel).toHaveProperty("value", "claude:opus");
    expect(screen.queryByText(/Google の規約上の扱いははっきりしていません/)).toBeNull();

    // Selecting Antigravity shows both the terms ambiguity and Google log transmission notice.
    await user.selectOptions(minutesModel, "antigravity:gemini-3");
    const notice = screen.getByRole("note");
    expect(notice.textContent).toContain("Google の規約上の扱いははっきりしていません");
    expect(notice.textContent).toContain("会議のログが Google に送られます");

    await user.type(screen.getByLabelText("議題"), "議事録だけ Antigravity テスト");
    await user.click(screen.getByRole("button", { name: "会議を始める" }));

    await waitFor(() => expect(callsOf("start")).toHaveLength(1));
    expect(callsOf("start")[0]).toMatchObject({
      minutesWriter: { agent: "antigravity", model: "gemini-3", modelLabel: "Gemini 3", effort: "high" },
    });
  });

  it("loads Antigravity models from daemon models method when machine.agents.antigravity.models is absent", async () => {
    const unpolledAgy = server({
      agents: {
        claude: { status: "available", canLaunch: true },
        codex: {
          status: "available",
          canLaunch: true,
          models: [{ id: "gpt-5.4", name: "GPT-5.4", efforts: ["low", "medium", "high"], defaultEffort: "medium" }],
        },
        antigravity: { status: "available", canLaunch: true },
      },
    });
    set({ machines: [unpolledAgy] });
    respond({
      list: { data: { meetings: [], activeMeetingId: null } },
      models: {
        data: {
          codex: [],
          antigravity: [{ id: "gemini-4-neon", name: "Gemini 4 Neon", efforts: ["low", "medium", "high", "xhigh"], defaultEffort: "high" }],
        },
      },
    });

    render(<ConversessionPage params={{}} />);
    const minutesModel = await screen.findByLabelText("議事録担当のモデル");
    expect(within(minutesModel).getByRole("option", { name: "Gemini 4 Neon" })).toBeTruthy();
    // Still absent from participant picker.
    const p1Model = screen.getByLabelText(/参加 AI 1.*のモデル/);
    expect(within(p1Model).queryByRole("option", { name: "Gemini 4 Neon" })).toBeNull();
  });

  it("groups past and active meetings by day in the left sidebar", () => {
    set({ machines: [server()] });
    respond({
      list: {
        data: {
          meetings: [
            summary({ id: ID1, topic: "Rust 書き直し", updatedAt: NOW - 10_000 }),
            summary({ id: ID2, topic: "新機能の名前", status: "finished", updatedAt: NOW - 3 * 86_400_000 }),
          ],
          activeMeetingId: ID1,
        },
      },
    });
    answerCalls({ get: { ok: true, data: snapshot() } });

    render(<ConversessionPage params={{}} />);
    const nav = screen.getByRole("navigation", { name: "会議の一覧" });
    expect(within(nav).getByRole("region", { name: "今日" })).toBeTruthy();
    expect(within(nav).getByRole("region", { name: "それより前" })).toBeTruthy();
    expect(within(nav).getByText("Rust 書き直し")).toBeTruthy();
    expect(within(nav).getByText("新機能の名前")).toBeTruthy();
  });
});

describe("ConversessionPage opened without choosing a meeting", () => {
  /** What `list` gives on each working server; undefined while it is being read for the first time. */
  type Listed = { meetings: MeetingSummary[]; loading?: boolean } | undefined;
  const lists = (byMachine: Record<string, Listed>) => {
    // The same data at every draw, as in Gasho.
    const states = new Map(
      Object.entries(byMachine).map(([id, l]) => [id, l && { data: { meetings: l.meetings, activeMeetingId: null }, loading: l.loading ?? false }]),
    );
    sdk.request.mockImplementation((t) => (t.method === "list" ? states.get(t.machine) : undefined));
    changed();
  };
  const m1 = server();
  const m2 = server({ id: "m2", name: "linux" });
  const older = summary({ id: ID1, topic: "先に開いた会議" });
  const newer = summary({ id: ID2, topic: "ほかの端末の会議", updatedAt: NOW });
  const openTopics = () =>
    within(screen.getByRole("navigation", { name: "会議の一覧" }))
      .getAllByRole("link")
      .filter((a) => a.getAttribute("aria-current") === "page")
      .map((a) => a.textContent);

  beforeEach(() => {
    answerCalls({
      get: (p: { id: string }) => ({ ok: true, data: snapshot({ id: p.id }) }),
      remove: (p: { id: string }) => ({ ok: true, data: { id: p.id } }),
    });
  });

  it("keeps the topic being written when another working server connects and when a meeting starts elsewhere", async () => {
    const user = userEvent.setup();
    set({ machines: [m1] });
    lists({ m1: { meetings: [] } });
    render(<ConversessionPage params={{}} />);
    await user.type(screen.getByLabelText("議題"), "書きかけの議題");
    const kept = () => expect(screen.getByLabelText("議題")).toHaveProperty("value", "書きかけの議題");

    act(() => set({ machines: [m1, m2] })); // its list is not read yet
    kept();
    act(() => lists({ m1: { meetings: [] }, m2: { meetings: [newer] } }));
    kept();
    act(() => lists({ m1: { meetings: [older] }, m2: { meetings: [newer] } }));
    kept();
    expect(openTopics()).toEqual([]);
  });

  it("keeps the meeting it opened with while others become newer and other working servers connect", () => {
    set({ machines: [m1] });
    lists({ m1: { meetings: [older] } });
    render(<ConversessionPage params={{}} />);
    expect(openTopics()).toEqual(["進行中先に開いた会議"]);

    act(() => lists({ m1: { meetings: [newer, older] } }));
    expect(openTopics()).toEqual(["進行中先に開いた会議"]);
    act(() => set({ machines: [m1, m2] }));
    expect(openTopics()).toEqual(["進行中先に開いた会議"]);
  });

  it("chooses from the list read now, not from the one kept since the page was last open", () => {
    set({ machines: [m1] });
    // As in Gasho, the first draw gives the list kept, and says it is being read only once that was asked for.
    lists({ m1: { meetings: [older] } });
    sdk.reload.mockImplementation((method) => {
      if (method === "list") lists({ m1: { meetings: [older], loading: true } });
    });
    render(<ConversessionPage params={{}} />);
    expect(openTopics()).toEqual([]);
    expect(screen.getByText("読み込み中…")).toBeTruthy();
    act(() => lists({ m1: { meetings: [newer, older] } }));
    expect(openTopics()).toEqual(["進行中ほかの端末の会議"]);
  });

  it("opens the next meeting when the person deletes the open one, but not when it is deleted elsewhere", async () => {
    const user = userEvent.setup();
    set({ machines: [m1] });
    lists({ m1: { meetings: [newer, older] } });
    render(<ConversessionPage params={{}} />);
    expect(openTopics()).toEqual(["進行中ほかの端末の会議"]);
    await user.click(await screen.findByRole("button", { name: "会議を削除" }));
    await user.click(screen.getByRole("button", { name: "削除する" }));
    expect(callsOf("remove")).toEqual([{ id: ID2 }]);
    // The list still has the deleted one until it is read again.
    expect(openTopics()).toEqual(["進行中先に開いた会議"]);

    const another = summary({ id: "33333333-3333-4333-8333-333333333333", topic: "別の会議" });
    act(() => lists({ m1: { meetings: [another] } }));
    expect(openTopics()).toEqual([]);
    expect(screen.getByText(/この会議は見つかりません/)).toBeTruthy();
  });

  it("keeps the last error while the list is read again, until it is read", () => {
    const list = (state: Parameters<typeof respond>[0][string]) => act(() => respond({ list: state }));
    set({ machines: [m1] });
    list({ loading: false, error: "つながりません" });
    render(<ConversessionPage params={{}} />);
    for (let n = 0; n < 2; n++) {
      expect(screen.getByText(/つながりません/)).toBeTruthy();
      expect(screen.getByText("会議はまだありません。")).toBeTruthy();
      list(undefined);
      expect(screen.getByText(/つながりません/)).toBeTruthy();
      expect(screen.getByText("会議はまだありません。")).toBeTruthy();
      list({ loading: false, error: "つながりません" });
    }
    list({ loading: false, data: { meetings: [newer], activeMeetingId: null } });
    expect(screen.queryByText(/つながりません/)).toBeNull();
    list({ loading: true, data: { meetings: [newer], activeMeetingId: null } });
    expect(screen.queryByText(/つながりません/)).toBeNull();
  });

  it("reads the lists again within 10 seconds, over and over, while the page is seen", () => {
    vi.useFakeTimers();
    try {
      const off = server({ id: "m2", connected: false });
      set({ machines: [m1, off] });
      lists({ m1: { meetings: [older, newer] } });
      const { unmount } = render(<ConversessionPage params={{}} />);
      sdk.reload.mockClear();
      for (let n = 1; n <= 3; n++) {
        act(() => void vi.advanceTimersByTime(8_000));
        expect(sdk.reload.mock.calls).toEqual(Array(n).fill(["list"]));
      }

      // Not while the tab is hidden; at once when it is back.
      show("hidden");
      act(() => void vi.advanceTimersByTime(60_000));
      expect(sdk.reload).toHaveBeenCalledTimes(3);
      show("visible");
      expect(sdk.reload).toHaveBeenCalledTimes(4);
      act(() => void vi.advanceTimersByTime(8_000));
      expect(sdk.reload).toHaveBeenCalledTimes(5);

      unmount();
      act(() => void vi.advanceTimersByTime(60_000));
      expect(sdk.reload).toHaveBeenCalledTimes(5);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("MeetingView", () => {
  it("renders alternating AI sides, dashed monologue, centered human card, typing/research indicators, and handles auto hand-raise + send", async () => {
    const user = userEvent.setup();
    const m = server();
    set({ machines: [m] });

    const snap = snapshot({
      participants: [
        {
          id: "p1",
          agent: "claude",
          model: "opus",
          modelLabel: "Opus 5.5",
          effort: "medium",
          name: "Opus",
          colorIndex: 0,
          status: "active",
          consecutiveFailures: 0,
          turnCount: 2,
          researching: { query: "Rust 採用事例", startedAt: NOW },
        },
        {
          id: "p2",
          agent: "codex",
          model: "gpt-5.4",
          modelLabel: "GPT-5.4",
          effort: "medium",
          name: "GPT-5.4",
          colorIndex: 1,
          status: "departed",
          departedReason: "3回続けて失敗しました",
          consecutiveFailures: 3,
          turnCount: 1,
          researching: null,
        },
      ],
      speakingParticipantIds: ["p1"],
      entries: [
        { seq: 1, kind: "ai", participantId: "p1", at: NOW - 50_000, stage: "opening", speech: "速度が魅力です。", monologue: "保守が心配だな。" },
        { seq: 2, kind: "human", at: NOW - 40_000, text: "運用体制も考えてください。" },
        { seq: 3, kind: "ai", participantId: "p2", at: NOW - 30_000, stage: "discussing", speech: "移行コストが高いです。", monologue: null },
      ],
    });

    answerCalls({
      get: { ok: true, data: snap },
      handRaise: (p: { raised: boolean; source: "typing" | "button" }) => ({
        ok: true,
        data: { ...snap, handRaised: p.raised ? { source: p.source, updatedAt: NOW } : null, paused: p.raised },
      }),
      send: (p: { text: string }) => ({
        ok: true,
        data: {
          ...snap,
          handRaised: null,
          paused: false,
          lastSeq: 4,
          entries: [...snap.entries, { seq: 4, kind: "human", at: NOW, text: p.text }],
        },
      }),
      rejoin: { ok: true, data: snap },
    });

    render(<MeetingView machine={m} meetingId={ID1} reloadList={() => {}} />);

    await waitFor(() => expect(screen.getByText("速度が魅力です。")).toBeTruthy());
    expect(screen.getByText("保守が心配だな。")).toBeTruthy();
    expect(screen.getByText("独り言")).toBeTruthy();
    expect(screen.getByText("運用体制も考えてください。")).toBeTruthy();
    expect(screen.getByText("Opus が調べています：Rust 採用事例")).toBeTruthy();
    expect(screen.getByText("入力中…")).toBeTruthy();

    // Alternating sides: p1 (left) -> human (center) -> p2 (right)
    const aiArticles = screen.getAllByRole("article");
    expect(aiArticles[0]?.getAttribute("data-side")).toBe("left");
    expect(aiArticles[2]?.getAttribute("data-side")).toBe("right");

    // Typing triggers automatic hand-raise; clearing triggers release; sending posts message.
    const box = screen.getByLabelText("会議への発言");
    await user.type(box, "補足します");
    expect(callsOf("handRaise")[0]).toEqual({ id: ID1, raised: true, source: "typing" });

    await user.click(screen.getByRole("button", { name: "送信" }));
    expect(callsOf("send")[0]).toEqual({ id: ID1, text: "補足します" });

    // Departed AI has a 「戻す」 button with accessible participant name
    await user.click(screen.getByRole("button", { name: "GPT-5.4 を戻す" }));
    expect(callsOf("rejoin")[0]).toEqual({ id: ID1, participantId: "p2" });
  });

  it("asks for inline confirmation before wrapping up and keeps Enter as newline on touch devices", async () => {
    const user = userEvent.setup();
    const m = server();
    set({ machines: [m] });
    const snap = snapshot();
    answerCalls({
      get: { ok: true, data: snap },
      wrapUp: { ok: true, data: { ...snap, status: "closing", wrapUpRequested: true } },
      handRaise: { ok: true, data: snap },
      send: { ok: true, data: snap },
    });

    const origMatchMedia = window.matchMedia;
    window.matchMedia = vi.fn().mockImplementation((query: string) => ({
      matches: query === "(pointer: coarse)",
      media: query,
      onchange: null,
      addListener: vi.fn(),
      removeListener: vi.fn(),
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      dispatchEvent: vi.fn(),
    }));
    try {
      render(<MeetingView machine={m} meetingId={ID1} reloadList={() => {}} />);
      await waitFor(() => expect(screen.getByRole("button", { name: "まとめに入る" })).toBeTruthy());

      // Clicking 「まとめに入る」 opens inline confirmation and moves focus into it.
      await user.click(screen.getByRole("button", { name: "まとめに入る" }));
      expect(callsOf("wrapUp")).toHaveLength(0);
      expect(screen.getByRole("group", { name: "まとめの確認" })).toBeTruthy();
      expect(document.activeElement).toBe(screen.getByRole("button", { name: "まとめに進む" }));

      // Canceling closes confirmation and restores focus back to 「まとめに入る」.
      await user.click(screen.getByRole("button", { name: "やめる" }));
      expect(callsOf("wrapUp")).toHaveLength(0);
      await waitFor(() => expect(document.activeElement).toBe(screen.getByRole("button", { name: "まとめに入る" })));

      // Confirming calls wrapUp.
      await user.click(screen.getByRole("button", { name: "まとめに入る" }));
      await user.click(screen.getByRole("button", { name: "まとめに進む" }));
      expect(callsOf("wrapUp")).toEqual([{ id: ID1 }]);

      // Touch device: pressing Enter inserts a newline instead of sending.
      const box = screen.getByLabelText("会議への発言");
      await user.type(box, "1行目{Enter}2行目");
      expect(callsOf("send")).toHaveLength(0);
    } finally {
      window.matchMedia = origMatchMedia;
    }
  });

  it("merges the entries that came since and renders copyable Markdown minutes", async () => {
    const user = userEvent.setup();
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });

    const m = server();
    set({ machines: [m] });

    const initial = snapshot({ status: "discussing", lastSeq: 1, entries: [snapshot().entries[0]!] });
    const updated = snapshot({
      status: "finished",
      paused: false,
      runningSince: null,
      lastSeq: 2,
      entries: [{ seq: 2, kind: "ai", participantId: "p2", at: NOW, stage: "closing", speech: "最終まとめです。", monologue: null }],
      minutes: "## 合意点\n- PoC を実施する",
    });

    answerCalls({
      get: (p: { afterSeq?: number }) => ({ ok: true, data: p.afterSeq ? updated : initial }),
    });

    render(<MeetingView machine={m} meetingId={ID1} reloadList={() => {}} />);
    await waitFor(() => expect(screen.getByText("速度の恩恵は大きいです。")).toBeTruthy());

    // The next reading asks only for what came since.
    await waitFor(() => expect(screen.getByText("最終まとめです。")).toBeTruthy(), { timeout: 2_000 });
    expect(callsOf("get").slice(0, 2)).toEqual([{ id: ID1, afterSeq: 0 }, { id: ID1, afterSeq: 1 }]);
    // Previous entry is preserved alongside the incrementally fetched entry!
    expect(screen.getByText("速度の恩恵は大きいです。")).toBeTruthy();
    expect(screen.getByRole("region", { name: "議事録" })).toBeTruthy();

    await user.click(screen.getByRole("button", { name: "Markdown をコピー" }));
    expect(writeText).toHaveBeenCalledWith("## 合意点\n- PoC を実施する");
  });

  it("distinguishes pause reasons and shows retry button when minutes fail", async () => {
    const user = userEvent.setup();
    const m = server();
    set({ machines: [m] });

    answerCalls({
      get: {
        ok: true,
        data: snapshot({
          status: "minutes",
          generatingMinutes: false,
          minutesError: "タイムアウトしました",
        }),
      },
      retryMinutes: { ok: true, data: snapshot({ status: "minutes", generatingMinutes: true }) },
    });

    render(<MeetingView machine={m} meetingId={ID1} reloadList={() => {}} />);
    await waitFor(() => expect(screen.getByText(/タイムアウトしました/)).toBeTruthy());
    await user.click(screen.getByRole("button", { name: "もう一度作る" }));
    expect(callsOf("retryMinutes")).toEqual([{ id: ID1 }]);
  });
});

describe("MeetingView while it is open", () => {
  const reads = () => callsOf("get").length;

  it("reads the meeting again within 2 seconds while it is seen, and not in a hidden tab, offline or once it is closed", async () => {
    vi.useFakeTimers();
    try {
      const m = server();
      set({ machines: [m] });
      answerCalls({ get: { ok: true, data: snapshot() } });
      const { rerender, unmount } = render(<MeetingView machine={m} meetingId={ID1} reloadList={() => {}} />);
      await act(() => vi.advanceTimersByTimeAsync(0));
      expect(reads()).toBe(1);
      await act(() => vi.advanceTimersByTimeAsync(6_000));
      expect(reads()).toBe(5);

      show("hidden");
      await act(() => vi.advanceTimersByTimeAsync(60_000));
      expect(reads()).toBe(5);
      show("visible");
      expect(reads()).toBe(6);

      rerender(<MeetingView machine={{ ...m, connected: false }} meetingId={ID1} reloadList={() => {}} />);
      const before = reads();
      await act(() => vi.advanceTimersByTimeAsync(60_000));
      expect(reads()).toBe(before);

      rerender(<MeetingView machine={m} meetingId={ID1} reloadList={() => {}} />);
      await act(() => vi.advanceTimersByTimeAsync(3_000));
      const last = reads();
      expect(last).toBeGreaterThan(before);
      unmount();
      await act(() => vi.advanceTimersByTimeAsync(60_000));
      expect(reads()).toBe(last);
    } finally {
      vi.useRealTimers();
    }
  });

  it("does not ask again before a slow answer is back, and reads a finished meeting as seldom as the list", async () => {
    vi.useFakeTimers();
    try {
      const m = server();
      set({ machines: [m] });
      let answer = (_: CallResult<unknown>) => {};
      answerCalls({ get: () => new Promise<CallResult<unknown>>((resolve) => (answer = resolve)) });
      render(<MeetingView machine={m} meetingId={ID1} reloadList={() => {}} />);
      await act(() => vi.advanceTimersByTimeAsync(20_000));
      expect(reads()).toBe(1);

      answerCalls({ get: { ok: true, data: snapshot({ status: "finished", runningSince: null }) } });
      await act(async () => answer({ ok: true, data: snapshot({ status: "finished", runningSince: null }) }));
      await act(() => vi.advanceTimersByTimeAsync(7_900));
      expect(reads()).toBe(1);
      await act(() => vi.advanceTimersByTimeAsync(200));
      expect(reads()).toBe(2);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("MeetingView hand-raise while writing", () => {
  const raisedCalls = () => callsOf("handRaise").filter((p) => (p as { raised: boolean }).raised);

  it("raises the hand again within 30 seconds, over and over, while the person keeps typing for 80 seconds", async () => {
    vi.useFakeTimers();
    try {
      const m = server();
      set({ machines: [m] });
      const raisedAt: number[] = [];
      answerCalls({
        get: { ok: true, data: snapshot() },
        handRaise: (p: { raised: boolean }) => {
          if (p.raised) raisedAt.push(Date.now());
          return { ok: true, data: snapshot({ handRaised: { source: "typing", updatedAt: Date.now() }, paused: true }) };
        },
      });
      render(<MeetingView machine={m} meetingId={ID1} reloadList={() => {}} />);
      await act(() => vi.advanceTimersByTimeAsync(0));

      const box = screen.getByLabelText("会議への発言");
      const start = Date.now();
      let text = "";
      while (Date.now() - start < 80_000) {
        text += "あ";
        fireEvent.change(box, { target: { value: text } });
        await act(() => vi.advanceTimersByTimeAsync(2_000));
      }
      const gaps = [...raisedAt, Date.now()].map((t, i) => t - (i === 0 ? start : raisedAt[i - 1]!));
      expect(Math.max(...gaps)).toBeLessThan(30_000);
    } finally {
      vi.useRealTimers();
    }
  });

  it("raises the hand once when the person adds to a draft left from before", async () => {
    const user = userEvent.setup();
    const m = server();
    set({ machines: [m] });
    window.localStorage.setItem(`conversession:draft:m1:${ID1}`, "書きかけ");
    try {
      answerCalls({ get: { ok: true, data: snapshot() }, handRaise: { ok: true, data: snapshot({ handRaised: { source: "typing", updatedAt: NOW }, paused: true }) } });
      render(<MeetingView machine={m} meetingId={ID1} reloadList={() => {}} />);
      const box = await screen.findByLabelText("会議への発言");
      expect(box).toHaveProperty("value", "書きかけ");
      expect(raisedCalls()).toHaveLength(0);

      await user.type(box, "の続き");
      expect(raisedCalls()).toEqual([{ id: ID1, raised: true, source: "typing" }]);
    } finally {
      window.localStorage.clear();
    }
  });
});

describe("Settings", () => {
  it("saves the selected working server in shared state", async () => {
    const user = userEvent.setup();
    set({ machines: [server({ id: "m1", name: "mac" }), server({ id: "m2", name: "linux" })] });
    render(<Settings />);
    await user.selectOptions(screen.getByLabelText("working server"), "m2");
    expect(sdk.setShared).toHaveBeenCalledWith("workingServer", "m2");
  });
});
