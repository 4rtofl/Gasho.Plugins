// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The first screen of a new chat: the chat icon, 「Just Chat」, and a button for each agent (Claude = Claude Code, GPT =
// Codex, Gemini = Antigravity), which starts a chat of it at once on the working server of the settings
// (settings.tsx). Below them, that working server, with a link to the settings, and why a button cannot be pressed.
import { useMachines, useNavigation, usePluginState, useSharedState } from "@gasho/plugin-sdk";
import { ArrowLeft, MessageCircle } from "lucide-react";
import { useId, useState } from "react";
import { CHAT_AGENTS, type ChatAgent } from "../types.ts";
import { AgentMark, START_NAMES } from "./agents.tsx";
import { agentProblem, chatMachine, machineProblem, WORKING_SERVER } from "./chats.ts";
import type { Sources } from "./page.tsx";
import { START_ERRORS, useStartChat } from "./start.ts";
import { START } from "./ui.ts";

/** Where Gasho's settings show Just Chat's section (#/settings/p/<plugin>). */
export const SETTINGS_HREF = "#/settings/p/just-chat";

export function NewChat({ sources, reload }: { sources: Sources; reload: (machine: string) => void }) {
  const machines = useMachines();
  const nav = useNavigation();
  const start = useStartChat();
  const [chosen] = useSharedState<string | undefined>(WORKING_SERVER, undefined);
  const machine = chatMachine(machines, chosen);
  const [, setStartErrors] = usePluginState<Record<string, string>>(START_ERRORS, {});
  const [busy, setBusy] = useState<ChatAgent>();
  const [error, setError] = useState<string>();
  const reasonsId = useId();

  // Until the page has the working server's source (whether Just Chat's daemon part runs there), nothing is known yet:
  // the buttons wait, without a reason.
  const loading = machine !== undefined && machine.connected && sources[machine.id] === undefined;
  const problem = machine && !loading ? machineProblem(machine, sources[machine.id]?.ready === true) : undefined;
  const problems = Object.fromEntries(CHAT_AGENTS.map((a) => [a, machine && !loading && !problem ? agentProblem(machine, a) : undefined])) as Record<
    ChatAgent,
    string | undefined
  >;
  const reasons = CHAT_AGENTS.flatMap((a) => (problems[a] ? [{ agent: a, text: problems[a] }] : []));

  const begin = async (agent: ChatAgent) => {
    if (!machine || busy) return;
    setBusy(agent);
    setError(undefined);
    const r = await start(machine.id, agent);
    setBusy(undefined);
    reload(machine.id);
    if (!r.ok && r.chat) {
      const id = r.chat.id;
      setStartErrors((cur) => ({ ...cur, [id]: r.error }));
    }
    if (r.chat) nav.openPage("chat", { machine: machine.id, chat: r.chat.id });
    else if (!r.ok) setError(r.error);
  };

  return (
    <div className="flex h-full min-h-0 flex-col">
      <a href={nav.pageHref("chat")} className="m-3 self-start text-muted-foreground hover:text-foreground md:hidden" aria-label="チャットの一覧">
        <ArrowLeft className="size-4" aria-hidden />
      </a>
      <div className="mx-auto flex w-full max-w-2xl flex-1 flex-col items-center justify-center gap-6 p-6 text-center">
        <div className="flex flex-col items-center gap-3">
          <span className="flex size-12 items-center justify-center rounded-2xl border border-border bg-surface">
            <MessageCircle className="size-6 text-foreground" aria-hidden />
          </span>
          <h2 className="text-xl font-semibold">Just Chat</h2>
        </div>
        {!machine ? (
          <p className="text-sm text-muted-foreground">チャットを起動できる working server がありません。チャットに対応した gasho-daemon に更新してください。</p>
        ) : (
          <>
            <div className="flex flex-wrap justify-center gap-2">
              {CHAT_AGENTS.map((agent) => (
                <button
                  key={agent}
                  type="button"
                  className={START}
                  onClick={() => void begin(agent)}
                  disabled={loading || problem !== undefined || problems[agent] !== undefined || busy !== undefined}
                  aria-describedby={problem || problems[agent] ? reasonsId : undefined}
                >
                  <AgentMark agent={agent} decorative />
                  {busy === agent ? "起動しています…" : `${START_NAMES[agent]} でチャットを始める`}
                </button>
              ))}
            </div>
            <p className="text-xs text-muted-foreground">
              {machine.name} で動きます ·{" "}
              <a href={SETTINGS_HREF} className="underline underline-offset-2 hover:text-foreground">
                設定で変える
              </a>
            </p>
            {loading && (
              <p role="status" className="text-xs text-muted-foreground">
                読み込み中…
              </p>
            )}
            {(problem || reasons.length > 0) && (
              <ul id={reasonsId} className="flex flex-col gap-0.5 text-xs text-muted-foreground">
                {problem ? (
                  <li>{problem}</li>
                ) : (
                  reasons.map((r) => (
                    <li key={r.agent}>
                      {START_NAMES[r.agent]}：{r.text}
                    </li>
                  ))
                )}
              </ul>
            )}
            {error && (
              <p role="alert" className="text-sm text-red-400">
                {error}
              </p>
            )}
          </>
        )}
      </div>
    </div>
  );
}
