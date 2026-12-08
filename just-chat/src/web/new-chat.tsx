// The form of a new chat: the working server, the agent (Claude Code / Codex), the model and the effort, starting from
// what was chosen last (kept for every browser with useSharedState).
import { useMachines, useNavigation, usePluginState, useSharedState, type EffortLevel, type SessionModel } from "@gasho/plugin-sdk";
import { ArrowLeft } from "lucide-react";
import { useId, useState } from "react";
import type { ChatAgent } from "../types.ts";
import { AGENT_NAMES, agentsOf, defaultChoice, effortsOf, fitChoice, machineProblem, modelsOf, startsChats, type Choice } from "./chats.ts";
import type { Sources } from "./page.tsx";
import { useStartChat } from "./start.ts";
import { PRIMARY, SELECT } from "./ui.ts";

export const LAST_CHOICE = "lastChoice";
/** Why the session of a chat could not be started, by the chat's id: shown by the chat, kept while the page is open. */
export const START_ERRORS = "startErrors";

export function NewChat({ sources, reload }: { sources: Sources; reload: (machine: string) => void }) {
  const machines = useMachines();
  const nav = useNavigation();
  const start = useStartChat();
  const [last, setLast] = useSharedState<Choice | undefined>(LAST_CHOICE, undefined);
  const candidates = machines.filter(startsChats);
  const usable = candidates.filter((m) => machineProblem(m, sources[m.id]?.ready === true) === undefined);
  // What the person changed here; the last choice (or the first that fits) until then.
  const [picked, setPicked] = useState<Choice>();
  const choice = picked ?? defaultChoice(last, usable);
  const machine = machines.find((m) => m.id === choice?.machine);
  const [, setStartErrors] = usePluginState<Record<string, string>>(START_ERRORS, {});
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const ids = { machine: useId(), agent: useId(), model: useId(), effort: useId() };

  const change = (next: Partial<Choice>) => {
    if (!choice) return;
    const c = { ...choice, ...next };
    const m = machines.find((x) => x.id === c.machine);
    // Another working server may not run the agent chosen.
    if (m && !agentsOf(m).includes(c.agent)) c.agent = agentsOf(m)[0] ?? c.agent;
    setPicked(fitChoice(c, m));
  };

  const submit = async () => {
    if (!choice || busy) return;
    setBusy(true);
    setError(undefined);
    const r = await start(choice);
    setBusy(false);
    // Kept also when the start failed: it is what the person wants next time.
    void setLast(choice).catch(() => undefined);
    reload(choice.machine);
    if (!r.ok && r.chat) {
      const id = r.chat.id;
      setStartErrors((cur) => ({ ...cur, [id]: r.error }));
    }
    if (r.chat) nav.openPage("chat", { machine: choice.machine, chat: r.chat.id });
    else if (!r.ok) setError(r.error);
  };

  return (
    <div className="mx-auto flex w-full max-w-lg flex-col gap-4 p-4 md:p-6">
      <div className="flex items-center gap-2">
        <a href={nav.pageHref("chat")} className="text-muted-foreground hover:text-foreground md:hidden" aria-label="チャットの一覧">
          <ArrowLeft className="size-4" aria-hidden />
        </a>
        <h2 className="text-lg font-semibold">新しいチャット</h2>
      </div>
      <p className="text-sm text-muted-foreground">
        どのフォルダーにも属さないチャットです。選んだ working server で動き、使えるのは Web 検索と Web からの取得だけです（ファイルとシェルは使えません）。
      </p>
      {candidates.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          チャットを起動できる working server がありません。チャットに対応した gasho-daemon に更新してください。
        </p>
      ) : !choice ? (
        <ul className="flex flex-col gap-1 text-sm text-muted-foreground">
          {candidates.map((m) => (
            <li key={m.id}>
              {m.name}：{machineProblem(m, sources[m.id]?.ready === true) ?? "読み込み中…"}
            </li>
          ))}
        </ul>
      ) : (
        <form
          className="flex flex-col gap-3"
          onSubmit={(e) => {
            e.preventDefault();
            void submit();
          }}
        >
          <label htmlFor={ids.machine} className="flex flex-col gap-1 text-sm">
            working server
            <select id={ids.machine} className={SELECT} value={choice.machine} onChange={(e) => change({ machine: e.target.value })} disabled={busy}>
              {candidates.map((m) => {
                const problem = machineProblem(m, sources[m.id]?.ready === true);
                return (
                  <option key={m.id} value={m.id} disabled={problem !== undefined}>
                    {problem ? `${m.name}（${problem}）` : m.name}
                  </option>
                );
              })}
            </select>
          </label>
          <label htmlFor={ids.agent} className="flex flex-col gap-1 text-sm">
            エージェント
            <select id={ids.agent} className={SELECT} value={choice.agent} onChange={(e) => change({ agent: e.target.value as ChatAgent })} disabled={busy}>
              {machine &&
                agentsOf(machine).map((a) => (
                  <option key={a} value={a}>
                    {AGENT_NAMES[a]}
                  </option>
                ))}
            </select>
          </label>
          <label htmlFor={ids.model} className="flex flex-col gap-1 text-sm">
            モデル
            <select
              id={ids.model}
              className={SELECT}
              value={choice.model ?? ""}
              onChange={(e) => change({ model: (e.target.value || undefined) as SessionModel | undefined })}
              disabled={busy || choice.agent !== "claude"}
            >
              <option value="">{choice.agent === "claude" ? "Gasho の既定" : "Codex の既定"}</option>
              {choice.agent === "claude" &&
                modelsOf(machine).map((m) => (
                  <option key={m.id} value={m.id}>
                    {m.name}
                  </option>
                ))}
            </select>
          </label>
          <label htmlFor={ids.effort} className="flex flex-col gap-1 text-sm">
            effort
            <select
              id={ids.effort}
              className={SELECT}
              value={choice.effort ?? ""}
              onChange={(e) => change({ effort: (e.target.value || undefined) as EffortLevel | undefined })}
              disabled={busy}
            >
              <option value="">Gasho の既定</option>
              {effortsOf(choice.agent).map((e) => (
                <option key={e} value={e}>
                  {e}
                </option>
              ))}
            </select>
          </label>
          <div className="flex items-center gap-3">
            <button type="submit" className={PRIMARY} disabled={busy}>
              {busy ? "起動しています…" : "チャットを始める"}
            </button>
          </div>
          {error && (
            <p role="alert" className="text-sm text-red-400">
              {error}
            </p>
          )}
        </form>
      )}
    </div>
  );
}
