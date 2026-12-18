// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// New meeting configuration screen: topic (<=4,000 chars), time limit (default 15 min),
// turn limit (default 80), 2-5 participating AIs (model + effort each, no personality presets),
// and router / minutes writer model + effort.
import { cn, useCall, useMachines, useNavigation, useRequest, useSharedState } from "@gasho/plugin-sdk";
import { ArrowLeft, MessagesSquare, Plus, X } from "lucide-react";
import { useEffect, useId, useMemo, useState } from "react";
import {
  assignDisplayNames,
  DEFAULT_DURATION_MINUTES,
  DEFAULT_MAX_TURNS,
  MAX_DURATION_MINUTES,
  MAX_MAX_TURNS,
  MAX_PARTICIPANTS,
  MAX_TOPIC_CHARS,
  MIN_DURATION_MINUTES,
  MIN_MAX_TURNS,
  MIN_PARTICIPANTS,
  type DaemonModelsResponse,
  type MeetingSnapshot,
  type MinutesModelConfig,
  type ModelConfig,
  type StartMeetingParams,
} from "../types.ts";
import {
  availableMinutesModels,
  availableModels,
  defaultMinutesWriter,
  defaultParticipants,
  defaultRouter,
  meetingMachine,
  modelKey,
  styleOfParticipant,
  toMinutesModelConfig,
  toModelConfig,
  WORKING_SERVER,
  type AvailableMinutesModel,
} from "./models.ts";
import type { Sources } from "./page.tsx";
import { Select } from "./select.tsx";
import { BUTTON, ICON_BUTTON, INPUT, PRIMARY, TEXTAREA } from "./ui.ts";

export const SETTINGS_HREF = "#/settings/p/conversession";

interface ModelPickerProps<T extends MinutesModelConfig, M extends AvailableMinutesModel> {
  id: string;
  label: string;
  value: T;
  models: readonly M[];
  disabled?: boolean;
  onChange: (next: T) => void;
}

function ModelEffortPicker<T extends MinutesModelConfig, M extends AvailableMinutesModel>({
  id,
  label,
  value,
  models,
  disabled,
  onChange,
}: ModelPickerProps<T, M>) {
  const claude = models.filter((m) => m.agent === "claude");
  const codex = models.filter((m) => m.agent === "codex");
  const antigravity = models.filter((m) => m.agent === "antigravity");
  const currentKey = modelKey(value.agent, value.model);
  const selected = models.find((m) => m.key === currentKey) ?? models[0];
  const efforts = selected ? selected.efforts : ["low", "medium", "high"];

  const pickModel = (key: string) => {
    const found = models.find((m) => m.key === key);
    if (!found) return;
    const effort = found.efforts.includes(value.effort) ? value.effort : found.defaultEffort;
    onChange({
      agent: found.agent,
      model: found.model,
      modelLabel: found.label,
      effort,
    } as T);
  };

  return (
    <div className="flex min-w-0 flex-1 items-center gap-2">
      <Select
        id={`${id}-model`}
        aria-label={`${label}のモデル`}
        boxClassName="flex-1"
        value={selected?.key ?? ""}
        disabled={disabled || models.length === 0}
        onChange={(e) => pickModel(e.target.value)}
      >
        {claude.length > 0 && (
          <optgroup label="Claude Code">
            {claude.map((m) => (
              <option key={m.key} value={m.key}>
                {m.label}
              </option>
            ))}
          </optgroup>
        )}
        {codex.length > 0 && (
          <optgroup label="Codex">
            {codex.map((m) => (
              <option key={m.key} value={m.key}>
                {m.label}
              </option>
            ))}
          </optgroup>
        )}
        {antigravity.length > 0 && (
          <optgroup label="Antigravity">
            {antigravity.map((m) => (
              <option key={m.key} value={m.key}>
                {m.label}
              </option>
            ))}
          </optgroup>
        )}
      </Select>
      <Select
        id={`${id}-effort`}
        aria-label={`${label}のエフォート`}
        boxClassName="w-28 shrink-0"
        value={efforts.includes(value.effort) ? value.effort : (efforts[0] ?? "")}
        disabled={disabled || efforts.length === 0}
        onChange={(e) => onChange({ ...value, effort: e.target.value })}
      >
        {efforts.length === 0 ? (
          <option value="">—</option>
        ) : (
          efforts.map((ef) => (
            <option key={ef} value={ef}>
              {ef}
            </option>
          ))
        )}
      </Select>
    </div>
  );
}

export function NewMeeting({ sources, reload }: { sources: Sources; reload: (machine: string) => void }) {
  const machines = useMachines();
  const nav = useNavigation();
  const call = useCall();
  const [chosen] = useSharedState<string | undefined>(WORKING_SERVER, undefined);
  const machine = meetingMachine(machines, chosen);

  const source = machine ? sources[machine.id] : undefined;
  const loading = machine !== undefined && machine.connected && source === undefined;
  const activeMeetingId = source?.list?.activeMeetingId ?? null;
  const daemonReady = source?.ready === true;

  // gasho-daemon populates Codex and Antigravity model lists only after a session connects, so ask
  // our daemon's `models` method whenever either list is absent on a ready working server.
  const needsCodexModels =
    machine !== undefined &&
    !(machine.agents?.codex?.models && machine.agents.codex.models.length > 0) &&
    machine.agents?.codex?.status !== "loginRequired";
  const needsAgyModels =
    machine !== undefined &&
    machine.agents?.antigravity?.status === "available" &&
    !(machine.agents.antigravity.models && machine.agents.antigravity.models.length > 0);
  const needsDaemonModels = machine !== undefined && machine.connected && daemonReady && (needsCodexModels || needsAgyModels);
  const modelsReq = useRequest<DaemonModelsResponse>(
    needsDaemonModels
      ? {
          machine: machine.id,
          method: "models",
          params: { wantCodex: needsCodexModels, wantAntigravity: needsAgyModels },
        }
      : undefined,
    { staleSeconds: 60 },
  );

  const models = useMemo(() => availableModels(machine, modelsReq.data?.codex), [machine, modelsReq.data?.codex]);
  const minutesModels = useMemo(
    () => availableMinutesModels(machine, modelsReq.data?.codex, modelsReq.data?.antigravity),
    [machine, modelsReq.data?.codex, modelsReq.data?.antigravity],
  );
  const modelSignature = useMemo(() => models.map((m) => m.key).join(","), [models]);
  const minutesModelSignature = useMemo(() => minutesModels.map((m) => m.key).join(","), [minutesModels]);

  const [topic, setTopic] = useState("");
  const [durationMinutes, setDurationMinutes] = useState(String(DEFAULT_DURATION_MINUTES));
  const [maxTurns, setMaxTurns] = useState(String(DEFAULT_MAX_TURNS));
  const [participants, setParticipants] = useState<ModelConfig[]>(() => defaultParticipants(models));
  const [router, setRouter] = useState<ModelConfig | undefined>(() => defaultRouter(models));
  const [minutesWriter, setMinutesWriter] = useState<MinutesModelConfig | undefined>(() => defaultMinutesWriter(models));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();

  // Sync defaults and upgrade placeholder Codex / Antigravity selections once available models load.
  useEffect(() => {
    const resolveMeetingConfig = (cfg: ModelConfig): ModelConfig | undefined => {
      if (models.some((m) => m.key === modelKey(cfg.agent, cfg.model))) return cfg;
      if (cfg.agent === "codex" && cfg.model === "") {
        const firstCodex = models.find((m) => m.agent === "codex" && m.model !== "");
        if (firstCodex) {
          return toModelConfig(firstCodex, firstCodex.efforts.includes(cfg.effort) ? cfg.effort : undefined);
        }
      }
      return undefined;
    };
    const resolveMinutesConfig = (cfg: MinutesModelConfig): MinutesModelConfig | undefined => {
      if (minutesModels.some((m) => m.key === modelKey(cfg.agent, cfg.model))) return cfg;
      if ((cfg.agent === "codex" || cfg.agent === "antigravity") && cfg.model === "") {
        const firstForAgent = minutesModels.find((m) => m.agent === cfg.agent && m.model !== "");
        if (firstForAgent) {
          return toMinutesModelConfig(firstForAgent, firstForAgent.efforts.includes(cfg.effort) ? cfg.effort : undefined);
        }
      }
      return undefined;
    };
    setParticipants((cur) => {
      const resolved = cur.map(resolveMeetingConfig).filter((c): c is ModelConfig => c !== undefined);
      return resolved.length >= MIN_PARTICIPANTS ? resolved : defaultParticipants(models);
    });
    setRouter((cur) => (cur ? (resolveMeetingConfig(cur) ?? defaultRouter(models)) : defaultRouter(models)));
    setMinutesWriter((cur) => (cur ? (resolveMinutesConfig(cur) ?? defaultMinutesWriter(models)) : defaultMinutesWriter(models)));
  }, [modelSignature, minutesModelSignature]);

  const topicId = useId();
  const durationId = useId();
  const maxTurnsId = useId();
  const routerId = useId();
  const minutesId = useId();

  const machineIssue = useMemo(() => {
    if (!machine) return "working server が見つかりません。Gasho に working server を接続してからやり直してください。";
    if (!machine.connected) return `${machine.name} はオフラインです。接続を待つか、設定で別の working server を選んでください。`;
    if (loading) return undefined;
    if (!daemonReady) return `${machine.name} で会議を始める準備ができていません。このサーバーでプラグインを有効にするか、設定で別の working server を選んでください。`;
    if (models.length === 0) return `${machine.name} で使える Claude Code または Codex が見つかりません。ログインを確認するか、設定で別の working server を選んでください。`;
    return undefined;
  }, [machine, loading, daemonReady, models.length]);

  const displayNames = useMemo(() => assignDisplayNames(participants), [participants]);
  const topicChars = [...topic.trim()].length;

  const addParticipant = () => {
    if (participants.length >= MAX_PARTICIPANTS || models.length === 0) return;
    const nextModel = models[participants.length % models.length]!;
    setParticipants((cur) => [...cur, toModelConfig(nextModel)]);
  };

  const removeParticipant = (index: number) => {
    if (participants.length <= MIN_PARTICIPANTS) return;
    setParticipants((cur) => cur.filter((_, i) => i !== index));
  };

  const updateParticipant = (index: number, next: ModelConfig) => {
    setParticipants((cur) => cur.map((p, i) => (i === index ? next : p)));
  };

  const canStart =
    !busy &&
    !loading &&
    !machineIssue &&
    !activeMeetingId &&
    topicChars > 0 &&
    topicChars <= MAX_TOPIC_CHARS &&
    participants.length >= MIN_PARTICIPANTS &&
    participants.length <= MAX_PARTICIPANTS &&
    router !== undefined &&
    minutesWriter !== undefined;

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!machine || !canStart || !router || !minutesWriter) return;
    const dur = Number.parseInt(durationMinutes, 10);
    const turns = Number.parseInt(maxTurns, 10);
    if (!Number.isFinite(dur) || dur < MIN_DURATION_MINUTES || dur > MAX_DURATION_MINUTES) {
      setError(`制限時間は ${MIN_DURATION_MINUTES}〜${MAX_DURATION_MINUTES} 分で入力してください。`);
      return;
    }
    if (!Number.isFinite(turns) || turns < MIN_MAX_TURNS || turns > MAX_MAX_TURNS) {
      setError(`発言数の上限は ${MIN_MAX_TURNS}〜${MAX_MAX_TURNS} で入力してください。`);
      return;
    }
    setBusy(true);
    setError(undefined);
    const params: StartMeetingParams = {
      topic: topic.trim(),
      durationMinutes: dur,
      maxTurns: turns,
      participants,
      router,
      minutesWriter,
    };
    const r = await call<MeetingSnapshot>({
      machine: machine.id,
      method: "start",
      params,
      summary: "Conversession の会議を始める",
    });
    setBusy(false);
    if (!r.ok) {
      setError(r.error);
      return;
    }
    reload(machine.id);
    nav.openPage("conversession", { machine: machine.id, meeting: r.data.id });
  };

  return (
    <div className="flex h-full min-h-0 flex-col">
      <header className="flex flex-wrap items-center gap-2 border-b border-border px-4 py-2.5">
        <a
          href={nav.pageHref("conversession", { list: "1" })}
          className="inline-flex size-9 shrink-0 items-center justify-center rounded-md text-muted-foreground hover:bg-surface-hover hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/50 md:hidden"
          aria-label="会議の一覧"
        >
          <ArrowLeft className="size-4" aria-hidden />
        </a>
        <MessagesSquare className="size-4 text-muted-foreground" aria-hidden />
        <h2 className="text-sm font-semibold">新しい会議</h2>
        {machine && (
          <p className="ml-auto flex flex-wrap items-center gap-x-2 text-xs text-muted-foreground">
            <span>{machine.name} で動きます</span>
            <a href={SETTINGS_HREF} className="underline underline-offset-2 hover:text-foreground">
              設定で変える
            </a>
          </p>
        )}
      </header>

      <div className="min-h-0 flex-1 overflow-y-auto">
        <form onSubmit={(e) => void submit(e)} className="mx-auto flex w-full max-w-2xl flex-col gap-5 p-4 md:p-6">
          {machineIssue && (
            <div role="alert" className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border bg-surface px-3 py-2 text-xs text-muted-foreground">
              <span>{machineIssue}</span>
              {machine && (
                <a href={SETTINGS_HREF} className="shrink-0 text-foreground underline underline-offset-2 hover:opacity-80">
                  設定を開く
                </a>
              )}
            </div>
          )}
          {activeMeetingId && machine && (
            <div role="status" className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs">
              <span>{machine.name} では現在進行中の会議があります（同時に進められる会議は 1 つです）。</span>
              <a
                href={nav.pageHref("conversession", { machine: machine.id, meeting: activeMeetingId })}
                className={BUTTON}
              >
                進行中の会議を開く
              </a>
            </div>
          )}

          {/* 議題 */}
          <div className="flex flex-col gap-1.5">
            <div className="flex items-baseline justify-between">
              <label htmlFor={topicId} className="text-sm font-medium">
                議題
              </label>
              <span className={cn("text-xs", topicChars > MAX_TOPIC_CHARS ? "text-red-400" : "text-muted-foreground")}>
                {topicChars.toLocaleString()} / {MAX_TOPIC_CHARS.toLocaleString()}
              </span>
            </div>
            <textarea
              id={topicId}
              className={cn(TEXTAREA, "min-h-24 resize-y")}
              placeholder="議論したいテーマや迷っている判断を書いてください…"
              value={topic}
              maxLength={MAX_TOPIC_CHARS}
              onChange={(e) => setTopic(e.target.value)}
              disabled={busy}
            />
          </div>

          {/* 制限時間と発言数の上限 */}
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <div className="flex flex-col gap-1">
              <label htmlFor={durationId} className="text-xs font-medium text-muted-foreground">
                制限時間（分）
              </label>
              <input
                id={durationId}
                type="number"
                min={MIN_DURATION_MINUTES}
                max={MAX_DURATION_MINUTES}
                className={INPUT}
                value={durationMinutes}
                onChange={(e) => setDurationMinutes(e.target.value)}
                disabled={busy}
              />
            </div>
            <div className="flex flex-col gap-1">
              <label htmlFor={maxTurnsId} className="text-xs font-medium text-muted-foreground">
                発言数の上限（AI の合計）
              </label>
              <input
                id={maxTurnsId}
                type="number"
                min={MIN_MAX_TURNS}
                max={MAX_MAX_TURNS}
                className={INPUT}
                value={maxTurns}
                onChange={(e) => setMaxTurns(e.target.value)}
                disabled={busy}
              />
            </div>
          </div>

          {/* 参加 AI（2〜5 体） */}
          <fieldset className="flex flex-col gap-2">
            <div className="flex items-center justify-between">
              <legend className="text-sm font-medium">
                参加 AI（{participants.length} / {MAX_PARTICIPANTS} 体）
              </legend>
              <button
                type="button"
                className={BUTTON}
                onClick={addParticipant}
                disabled={busy || participants.length >= MAX_PARTICIPANTS || models.length === 0}
              >
                <Plus className="size-3.5" aria-hidden />
                AI を追加
              </button>
            </div>
            <div className="flex flex-col gap-2">
              {participants.map((p, idx) => {
                const style = styleOfParticipant(idx);
                const name = displayNames[idx] ?? `AI ${idx + 1}`;
                return (
                  <div key={idx} className="flex flex-col gap-2 rounded-lg border border-border bg-surface px-2.5 py-2 sm:flex-row sm:items-center">
                    <div className="flex items-center justify-between gap-2 sm:w-24 sm:shrink-0">
                      <span className={cn("inline-flex min-w-0 items-center gap-1.5 truncate text-xs font-medium", style.text)} title={name}>
                        <span aria-hidden>{style.symbol}</span>
                        <span className="truncate text-foreground">{name}</span>
                      </span>
                      <button
                        type="button"
                        className={cn(ICON_BUTTON, "sm:hidden")}
                        aria-label={`${name} を外す`}
                        title="外す"
                        disabled={busy || participants.length <= MIN_PARTICIPANTS}
                        onClick={() => removeParticipant(idx)}
                      >
                        <X className="size-4" aria-hidden />
                      </button>
                    </div>
                    <ModelEffortPicker
                      id={`participant-${idx}`}
                      label={`参加 AI ${idx + 1}（${name}）`}
                      value={p}
                      models={models}
                      disabled={busy}
                      onChange={(next) => updateParticipant(idx, next)}
                    />
                    <button
                      type="button"
                      className={cn(ICON_BUTTON, "hidden sm:inline-flex")}
                      aria-label={`${name} を外す`}
                      title="外す"
                      disabled={busy || participants.length <= MIN_PARTICIPANTS}
                      onClick={() => removeParticipant(idx)}
                    >
                      <X className="size-4" aria-hidden />
                    </button>
                  </div>
                );
              })}
            </div>
          </fieldset>

          {/* ルーターと議事録担当 */}
          <div className="flex flex-col gap-2.5 rounded-lg border border-border bg-surface/60 p-3">
            <h3 className="text-xs font-medium text-muted-foreground">進行役（ルーター・議事録担当）</h3>
            {router && (
              <div className="flex flex-col gap-1 sm:flex-row sm:items-center sm:gap-3">
                <label htmlFor={`${routerId}-model`} className="w-24 shrink-0 text-xs font-medium">
                  ルーター
                </label>
                <ModelEffortPicker id={routerId} label="ルーター" value={router} models={models} disabled={busy} onChange={setRouter} />
              </div>
            )}
            {minutesWriter && (
              <div className="flex flex-col gap-2">
                <div className="flex flex-col gap-1 sm:flex-row sm:items-center sm:gap-3">
                  <label htmlFor={`${minutesId}-model`} className="w-24 shrink-0 text-xs font-medium">
                    議事録担当
                  </label>
                  <ModelEffortPicker
                    id={minutesId}
                    label="議事録担当"
                    value={minutesWriter}
                    models={minutesModels}
                    disabled={busy}
                    onChange={setMinutesWriter}
                  />
                </div>
                {minutesWriter.agent === "antigravity" && (
                  <p
                    role="note"
                    className="rounded-md border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs leading-relaxed text-foreground sm:ml-[6.75rem]"
                  >
                    Antigravity を議事録担当に選んだ場合、Google の規約上の扱いははっきりしていません。また、議事録作成のために会議のログが Google に送られます。呼び出しは 1 会議につき 1 回だけで、失敗しても自動では再試行・他モデルへの切り替えを行いません。
                  </p>
                )}
              </div>
            )}
          </div>

          {error && (
            <p role="alert" className="text-xs text-red-400">
              {error}
            </p>
          )}

          <div className="flex items-center justify-end gap-2">
            <button type="submit" className={PRIMARY} disabled={!canStart}>
              {busy ? "開始しています…" : "会議を始める"}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
