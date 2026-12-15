// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Pure helpers for the Conversession web UI: working server choice, available models
// (Claude/Codex for participants and router; Antigravity additionally allowed for minutes writer only),
// default role configs, day grouping, participant visual identity, and alternating speaker layout.
import type { MachineInfo } from "@gasho/plugin-sdk";
import type {
  CodexModelInfo,
  MeetingAgent,
  MeetingEntry,
  MeetingSummary,
  MinutesAgent,
  MinutesModelConfig,
  ModelConfig,
} from "../types.ts";

/** Shared-state key for the working server new meetings start on. */
export const WORKING_SERVER = "workingServer";

/** Available model option offered in the setup screen (Claude Code or Codex only; never Antigravity). */
export interface AvailableModel {
  key: string;
  agent: MeetingAgent;
  model: string;
  label: string;
  efforts: string[];
  defaultEffort: string;
}

/** Available model option for the minutes writer (allows Antigravity in addition to Claude/Codex). */
export interface AvailableMinutesModel {
  key: string;
  agent: MinutesAgent;
  model: string;
  label: string;
  efforts: string[];
  defaultEffort: string;
}

const CLAUDE_DEFAULT_MODELS: { id: string; name: string; efforts: string[]; defaultEffort: string }[] = [
  { id: "opus", name: "Opus", efforts: ["low", "medium", "high", "xhigh", "max"], defaultEffort: "medium" },
  { id: "sonnet", name: "Sonnet", efforts: ["low", "medium", "high", "xhigh", "max"], defaultEffort: "medium" },
  { id: "haiku", name: "Haiku", efforts: ["low", "medium", "high"], defaultEffort: "low" },
];

const CLAUDE_EFFORTS_BY_ID: Record<string, { efforts: string[]; defaultEffort: string }> = {
  opus: { efforts: ["low", "medium", "high", "xhigh", "max"], defaultEffort: "medium" },
  fable: { efforts: ["low", "medium", "high", "xhigh", "max"], defaultEffort: "medium" },
  sonnet: { efforts: ["low", "medium", "high", "xhigh", "max"], defaultEffort: "medium" },
  haiku: { efforts: ["low", "medium", "high"], defaultEffort: "low" },
};

export const modelKey = (agent: MinutesAgent, model: string): string => `${agent}:${model}`;

/** Working server new meetings start on: chosen one if still listed, else first connected, else first. */
export function meetingMachine(machines: MachineInfo[], chosen: string | undefined): MachineInfo | undefined {
  return machines.find((m) => m.id === chosen) ?? machines.find((m) => m.connected) ?? machines[0];
}

/**
 * Claude Code and Codex models available on a working server (Antigravity is always excluded).
 * Falls back to `daemonCodexModels` (read by the plugin's daemon `models` method) when
 * `machine.agents.codex.models` has not yet been populated by gasho-daemon.
 */
export function availableModels(machine: MachineInfo | undefined, daemonCodexModels?: readonly CodexModelInfo[]): AvailableModel[] {
  if (!machine) return [];
  const options: AvailableModel[] = [];

  const claudeReady = !machine.agents || machine.agents.claude?.status === "available";
  if (claudeReady) {
    const listed = machine.models?.filter((m) => m.id !== "default") ?? [];
    if (listed.length > 0) {
      for (const m of listed) {
        const meta = CLAUDE_EFFORTS_BY_ID[m.id] ?? { efforts: ["low", "medium", "high"], defaultEffort: "medium" };
        options.push({
          key: modelKey("claude", m.id),
          agent: "claude",
          model: m.id,
          label: m.name,
          efforts: meta.efforts,
          defaultEffort: meta.defaultEffort,
        });
      }
    } else {
      for (const m of CLAUDE_DEFAULT_MODELS) {
        options.push({
          key: modelKey("claude", m.id),
          agent: "claude",
          model: m.id,
          label: m.name,
          efforts: m.efforts,
          defaultEffort: m.defaultEffort,
        });
      }
    }
  }

  const codex = machine.agents?.codex;
  const codexAvailable = codex?.status === "available" || (!machine.agents && (daemonCodexModels?.length ?? 0) > 0);
  if (codexAvailable) {
    const codexList = codex?.models && codex.models.length > 0 ? codex.models : daemonCodexModels;
    if (codexList && codexList.length > 0) {
      for (const m of codexList) {
        const efforts = m.efforts.length > 0 ? [...m.efforts] : ["low", "medium", "high"];
        const defaultEffort = m.defaultEffort && efforts.includes(m.defaultEffort) ? m.defaultEffort : (efforts.includes("medium") ? "medium" : efforts[0]!);
        options.push({
          key: modelKey("codex", m.id),
          agent: "codex",
          model: m.id,
          label: m.name,
          efforts,
          defaultEffort,
        });
      }
    } else {
      options.push({
        key: modelKey("codex", ""),
        agent: "codex",
        model: "",
        label: "Codex",
        efforts: ["low", "medium", "high"],
        defaultEffort: "medium",
      });
    }
  }

  return options;
}

/**
 * Models available for the minutes writer only: includes Claude Code and Codex from `availableModels`,
 * plus Antigravity models when `machine.agents.antigravity.status === "available"`.
 */
export function availableMinutesModels(
  machine: MachineInfo | undefined,
  daemonCodexModels?: readonly CodexModelInfo[],
  daemonAgyModels?: readonly CodexModelInfo[],
): AvailableMinutesModel[] {
  const options: AvailableMinutesModel[] = [...availableModels(machine, daemonCodexModels)];
  if (!machine) return options;

  const agy = machine.agents?.antigravity;
  if (agy?.status === "available") {
    const agyList = agy.models && agy.models.length > 0 ? agy.models : daemonAgyModels;
    if (agyList && agyList.length > 0) {
      for (const m of agyList) {
        const efforts = [...m.efforts];
        const defaultEffort =
          efforts.length === 0
            ? ""
            : m.defaultEffort && efforts.includes(m.defaultEffort)
              ? m.defaultEffort
              : efforts.includes("high")
                ? "high"
                : efforts[0]!;
        options.push({
          key: modelKey("antigravity", m.id),
          agent: "antigravity",
          model: m.id,
          label: m.name,
          efforts,
          defaultEffort,
        });
      }
    } else {
      options.push({
        key: modelKey("antigravity", ""),
        agent: "antigravity",
        model: "",
        label: "Antigravity",
        efforts: ["low", "medium", "high", "xhigh"],
        defaultEffort: "high",
      });
    }
  }

  return options;
}

export function toModelConfig(m: AvailableModel, effortOverride?: string): ModelConfig {
  const effort = effortOverride && m.efforts.includes(effortOverride) ? effortOverride : m.defaultEffort;
  return { agent: m.agent, model: m.model, modelLabel: m.label, effort };
}

export function toMinutesModelConfig(m: AvailableMinutesModel, effortOverride?: string): MinutesModelConfig {
  const effort = effortOverride && m.efforts.includes(effortOverride) ? effortOverride : m.defaultEffort;
  return { agent: m.agent, model: m.model, modelLabel: m.label, effort };
}

/** Default 2 participants: prefers mixing Claude + Codex when both are available. */
export function defaultParticipants(models: readonly AvailableModel[]): ModelConfig[] {
  if (models.length === 0) return [];
  const claudeModels = models.filter((m) => m.agent === "claude");
  const codexModels = models.filter((m) => m.agent === "codex");
  if (claudeModels.length > 0 && codexModels.length > 0) {
    const c = claudeModels.find((m) => m.model === "opus") ?? claudeModels[0]!;
    const x = codexModels[0]!;
    return [toModelConfig(c), toModelConfig(x)];
  }
  const first = models[0]!;
  const second = models[1] ?? models[0]!;
  return [toModelConfig(first), toModelConfig(second)];
}

/** Default router: Claude Haiku · low (Spec 2), falling back to the first available model. */
export function defaultRouter(models: readonly AvailableModel[]): ModelConfig | undefined {
  const haiku = models.find((m) => m.agent === "claude" && m.model === "haiku");
  if (haiku) return toModelConfig(haiku, "low");
  return models[0] ? toModelConfig(models[0], "low") : undefined;
}

/** Default minutes writer: Claude Opus · high (Spec 2), falling back to Claude or Codex (never Antigravity). */
export function defaultMinutesWriter(models: readonly AvailableMinutesModel[]): MinutesModelConfig | undefined {
  const nonAgy = models.filter((m) => m.agent !== "antigravity");
  const opus = nonAgy.find((m) => m.agent === "claude" && m.model === "opus");
  if (opus) return toMinutesModelConfig(opus, "high");
  return nonAgy[0] ? toMinutesModelConfig(nonAgy[0], "high") : undefined;
}

/** Distinct visual identity (shape symbol + color classes) per participant index (0..4) so color is never the sole cue. */
export interface ParticipantStyle {
  symbol: string;
  text: string;
  border: string;
  bg: string;
  badgeBg: string;
}

export const PARTICIPANT_STYLES: readonly ParticipantStyle[] = [
  {
    symbol: "◆",
    text: "text-amber-400",
    border: "border-amber-500/35",
    bg: "bg-amber-500/[0.06]",
    badgeBg: "bg-amber-500/15",
  },
  {
    symbol: "●",
    text: "text-sky-400",
    border: "border-sky-500/35",
    bg: "bg-sky-500/[0.06]",
    badgeBg: "bg-sky-500/15",
  },
  {
    symbol: "▲",
    text: "text-emerald-400",
    border: "border-emerald-500/35",
    bg: "bg-emerald-500/[0.06]",
    badgeBg: "bg-emerald-500/15",
  },
  {
    symbol: "■",
    text: "text-violet-400",
    border: "border-violet-500/35",
    bg: "bg-violet-500/[0.06]",
    badgeBg: "bg-violet-500/15",
  },
  {
    symbol: "★",
    text: "text-rose-400",
    border: "border-rose-500/35",
    bg: "bg-rose-500/[0.06]",
    badgeBg: "bg-rose-500/15",
  },
];

export function styleOfParticipant(colorIndex: number): ParticipantStyle {
  return PARTICIPANT_STYLES[Math.abs(colorIndex) % PARTICIPANT_STYLES.length]!;
}

/**
 * Compute left/right side for every AI entry in the timeline (Spec 9):
 * flips side whenever the AI speaker changes; consecutive turns by the same AI stay on the same side;
 * human or system entries in between do NOT reset the reference AI speaker.
 */
export function computeTimelineSides(entries: readonly MeetingEntry[]): Map<number, "left" | "right"> {
  const sides = new Map<number, "left" | "right">();
  let lastAiId: string | undefined;
  let lastSide: "left" | "right" = "left";
  for (const e of entries) {
    if (e.kind !== "ai") continue;
    if (lastAiId === undefined) {
      lastSide = "left";
      lastAiId = e.participantId;
    } else if (e.participantId !== lastAiId) {
      lastSide = lastSide === "left" ? "right" : "left";
      lastAiId = e.participantId;
    }
    sides.set(e.seq, lastSide);
  }
  return sides;
}

/** Determine which side a currently-typing AI indicator will appear on. */
export function nextSideForSpeaker(entries: readonly MeetingEntry[], participantId: string): "left" | "right" {
  let lastAiId: string | undefined;
  let lastSide: "left" | "right" = "left";
  for (const e of entries) {
    if (e.kind !== "ai") continue;
    if (lastAiId === undefined) {
      lastSide = "left";
      lastAiId = e.participantId;
    } else if (e.participantId !== lastAiId) {
      lastSide = lastSide === "left" ? "right" : "left";
      lastAiId = e.participantId;
    }
  }
  if (lastAiId === undefined) return "left";
  return lastAiId === participantId ? lastSide : lastSide === "left" ? "right" : "left";
}

export interface ListedMeeting {
  machine: MachineInfo;
  meeting: MeetingSummary;
}

export function listMeetings(machines: MachineInfo[], lists: Record<string, MeetingSummary[] | undefined>): ListedMeeting[] {
  return machines
    .flatMap((machine) => (lists[machine.id] ?? []).map((meeting) => ({ machine, meeting })))
    .sort((a, b) => b.meeting.updatedAt - a.meeting.updatedAt || b.meeting.createdAt - a.meeting.createdAt);
}

export type Day = "today" | "yesterday" | "earlier";
export const DAY_NAMES: Record<Day, string> = { today: "今日", yesterday: "昨日", earlier: "それより前" };
const DAYS: readonly Day[] = ["today", "yesterday", "earlier"];

export function dayOf(at: number, now: number): Day {
  const start = new Date(now);
  start.setHours(0, 0, 0, 0);
  const today = start.getTime();
  if (at >= today) return "today";
  start.setDate(start.getDate() - 1);
  return at >= start.getTime() ? "yesterday" : "earlier";
}

export function byDay(items: ListedMeeting[], now: number): { day: Day; items: ListedMeeting[] }[] {
  return DAYS.map((day) => ({ day, items: items.filter((m) => dayOf(m.meeting.updatedAt, now) === day) })).filter((g) => g.items.length > 0);
}

export function formatClock(ms: number): string {
  const totalSec = Math.max(0, Math.ceil(ms / 1000));
  const m = Math.floor(totalSec / 60);
  const s = totalSec % 60;
  return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
}
