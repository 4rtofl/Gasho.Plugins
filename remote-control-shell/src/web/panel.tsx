// The shell panel of a session (README.md「パネル」): the terminal of the session's folder, drawn by Gasho's screen
// (the SDK's Terminal), and "終了" in its header, which ends the shell after asking.
import { useState } from "react";
import { cn, Panel, PANEL_BUTTON, Terminal, useTerminalEnd, type PanelProps } from "@gasho/plugin-sdk";

export function ShellPanel({ machine, session }: PanelProps) {
  const end = useTerminalEnd();
  const [asking, setAsking] = useState(false);
  const [ending, setEnding] = useState(false);
  const [error, setError] = useState<string>();
  const target = { machine: machine.id, sessionId: session.sessionId };

  const endShell = async () => {
    setEnding(true);
    setError(undefined);
    const r = await end(target);
    setEnding(false);
    setAsking(false);
    if (!r.ok) setError(r.error);
  };

  const actions = asking ? (
    <span className="flex items-center gap-1.5 text-xs">
      <span>シェルを終了しますか？</span>
      <button type="button" className={cn(PANEL_BUTTON, "text-red-400")} disabled={ending} onClick={() => void endShell()}>
        終了する
      </button>
      <button type="button" className={PANEL_BUTTON} disabled={ending} onClick={() => setAsking(false)}>
        やめる
      </button>
    </span>
  ) : (
    <button
      type="button"
      className={PANEL_BUTTON}
      title="このフォルダーのシェルと、その中で動いているものを終了する（ほかのブラウザーのターミナルも終わる）"
      onClick={() => {
        setError(undefined);
        setAsking(true);
      }}
    >
      終了
    </button>
  );

  return (
    <Panel title="シェル" subtitle={`${machine.name} · ${session.cwd}`} actions={actions}>
      <div className="flex h-full flex-col gap-2">
        {error && (
          <p role="alert" className="text-sm text-red-400">
            {error}
          </p>
        )}
        <Terminal {...target} className="flex-1" />
      </div>
    </Panel>
  );
}
