// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Just Chat's section of Gasho's settings (definePlugin's `settings`): the working server new chats start on, kept on
// the Gasho server (useSharedState), so that every browser starts them there. A chat already made goes on on the
// working server it was made on.
import { useMachines, useSharedState } from "@gasho/plugin-sdk";
import { useId, useState } from "react";
import { chatMachine, startsChats, WORKING_SERVER } from "./chats.ts";
import { SELECT } from "./ui.ts";

export function Settings() {
  const machines = useMachines();
  const [chosen, setChosen] = useSharedState<string | undefined>(WORKING_SERVER, undefined);
  const [error, setError] = useState<string>();
  const id = useId();
  const candidates = machines.filter(startsChats);
  const current = chatMachine(machines, chosen);

  const change = async (next: string) => {
    setError(undefined);
    try {
      await setChosen(next);
    } catch (e) {
      setError(`覚えられませんでした：${e instanceof Error ? e.message : String(e)}`);
    }
  };

  return (
    <div className="flex max-w-lg flex-col gap-1.5 text-sm">
      <label htmlFor={id} className="font-medium">
        working server
      </label>
      <p id={`${id}-help`} className="text-xs text-muted-foreground">
        新しいチャットを、この working server で起動する。今あるチャットは、作った working server で動き続ける。
      </p>
      {candidates.length === 0 ? (
        <p className="text-xs text-muted-foreground">チャットを起動できる working server がありません。チャットに対応した gasho-daemon に更新してください。</p>
      ) : (
        <select id={id} aria-describedby={`${id}-help`} className={SELECT} value={current?.id ?? ""} onChange={(e) => void change(e.target.value)}>
          {candidates.map((m) => (
            <option key={m.id} value={m.id} disabled={!m.connected}>
              {m.connected ? m.name : `${m.name}（オフライン）`}
            </option>
          ))}
        </select>
      )}
      {error && (
        <p role="alert" className="text-xs text-red-400">
          {error}
        </p>
      )}
    </div>
  );
}
