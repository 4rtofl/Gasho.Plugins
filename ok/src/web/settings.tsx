// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// OK's section of Gasho's settings, below the setting learn: how many prompts sent after the suggestions each working
// server keeps (the daemon part's history.ts), and a button to remove them.
import { useId, useState } from "react";
import { useCall, useDaemonReady, useMachines, useRequest } from "@gasho/plugin-sdk";
import type { HistoryInfo } from "../types.ts";

const BUTTON =
  "inline-flex h-7 shrink-0 cursor-pointer items-center rounded-md border border-border bg-background px-2 text-xs text-foreground outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-default disabled:opacity-50";
const DANGER =
  "inline-flex h-7 shrink-0 cursor-pointer items-center rounded-md border border-red-500/40 bg-background px-2 text-xs text-red-600 outline-none hover:bg-red-500/10 focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-default disabled:opacity-50 dark:text-red-400";

export function Settings() {
  const machines = useMachines().filter((m) => m.connected);
  const id = useId();
  return (
    <section className="flex max-w-lg flex-col gap-2 text-sm" aria-labelledby={id}>
      <h3 id={id} className="font-medium">
        送った指示の記録
      </h3>
      <p className="text-xs text-muted-foreground">
        working server ごとに、プラグインのフォルダーに残す。新しいほうから決まった件数まで残し、gasho-hub やほかの機械には送らない。
      </p>
      {machines.length === 0 ? (
        <p className="text-xs text-muted-foreground">つながっている working server がありません。</p>
      ) : (
        machines.map((m) => <MachineHistory key={m.id} machine={m.id} name={m.name} />)
      )}
    </section>
  );
}

/** The examples kept on one working server, and the button that removes them (asked again before it does). */
function MachineHistory({ machine, name }: { machine: string; name: string }) {
  const daemon = useDaemonReady(machine);
  const r = useRequest<HistoryInfo>(daemon.ready ? { machine, method: "history" } : undefined, { staleSeconds: 0 });
  const call = useCall();
  const [asking, setAsking] = useState(false);
  const [removing, setRemoving] = useState(false);
  const [failed, setFailed] = useState<string>();
  if (!daemon.ready || !r.data) return null;
  const { count, max } = r.data;

  const remove = async () => {
    setRemoving(true);
    setFailed(undefined);
    const res = await call({ machine, method: "clearHistory", summary: `${name} の OK の記録を消す` });
    setRemoving(false);
    setAsking(false);
    if (res.ok) r.reload();
    else setFailed(res.error);
  };

  return (
    <div className="flex flex-col gap-1">
      <div className="flex flex-wrap items-center gap-2 rounded-lg border border-border px-3 py-2">
        <span className="min-w-0 flex-1 tabular-nums">
          {name}：{count === 0 ? "記録はありません" : `${count.toLocaleString()} 件`}
          <span className="text-xs text-muted-foreground">（{max.toLocaleString()} 件まで）</span>
        </span>
        {asking ? (
          <>
            <span className="text-xs">{count.toLocaleString()} 件の記録を消します。</span>
            <button type="button" className={DANGER} disabled={removing} onClick={() => void remove()}>
              消す
            </button>
            <button type="button" className={BUTTON} disabled={removing} onClick={() => setAsking(false)}>
              やめる
            </button>
          </>
        ) : (
          <button type="button" className={BUTTON} disabled={count === 0} onClick={() => setAsking(true)}>
            記録を消す
          </button>
        )}
      </div>
      {failed && (
        <p className="text-xs text-red-600 dark:text-red-400" role="alert">
          {failed}
        </p>
      )}
    </div>
  );
}
