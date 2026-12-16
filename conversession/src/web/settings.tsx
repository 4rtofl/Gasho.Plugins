// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Conversession's section of Gasho's settings: picks the working server new meetings run on.
import { useMachines, useSharedState } from "@gasho/plugin-sdk";
import { useId, useState } from "react";
import { meetingMachine, WORKING_SERVER } from "./models.ts";
import { SELECT } from "./ui.ts";

export function Settings() {
  const machines = useMachines();
  const [chosen, setChosen] = useSharedState<string | undefined>(WORKING_SERVER, undefined);
  const [error, setError] = useState<string>();
  const id = useId();
  const current = meetingMachine(machines, chosen);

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
        新しい会議は、この working server で進めます。作った会議は、作った working server に残ります。
      </p>
      {machines.length === 0 ? (
        <p className="text-xs text-muted-foreground">つながっている working server がありません。</p>
      ) : (
        <select id={id} aria-describedby={`${id}-help`} className={SELECT} value={current?.id ?? ""} onChange={(e) => void change(e.target.value)}>
          {machines.map((m) => (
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
