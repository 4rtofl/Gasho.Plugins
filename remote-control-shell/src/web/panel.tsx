// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The shell panel of a session (README.md「パネル」): the terminal of the session's folder, drawn by Gasho's screen
// (the SDK's Terminal), and "終了" in its header, which ends the shell after asking in a row above the terminal.
import { useEffect, useRef, useState } from "react";
import { cn, Panel, PANEL_BUTTON, Terminal, useNavigation, useTerminalEnd, type PanelProps, type TerminalExit } from "@gasho/plugin-sdk";

export const END_QUESTION = "シェルを終了しますか？動いているコマンドと、ほかのブラウザーのターミナルも終わります。";

export function ShellPanel({ machine, session }: PanelProps) {
  const end = useTerminalEnd();
  const nav = useNavigation();
  const [asking, setAsking] = useState(false);
  const [ending, setEnding] = useState(false);
  const [error, setError] = useState<string>();
  const endButton = useRef<HTMLButtonElement>(null);
  const cancelButton = useRef<HTMLButtonElement>(null);
  /** Once the question goes away, the focus goes back to "終了" rather than to the page's body. */
  const focusEnd = useRef(false);
  const target = { machine: machine.id, sessionId: session.sessionId };

  useEffect(() => {
    if (asking) cancelButton.current?.focus();
    else if (focusEnd.current) {
      focusEnd.current = false;
      endButton.current?.focus();
    }
  }, [asking]);

  const close = () => {
    focusEnd.current = true;
    setAsking(false);
  };
  const endShell = async () => {
    setEnding(true);
    setError(undefined);
    const r = await end(target);
    setEnding(false);
    if (!r.ok) setError(r.error);
    close();
  };
  // The shell ended ("終了" here or in another browser, or `exit`): the panel closes. With an error, Gasho's server
  // only lost the working server (the shell may run on), so the terminal stays to say why and to open it again.
  const exited = (exit: TerminalExit) => {
    if (exit.error === undefined) nav.closePanel();
  };

  return (
    <Panel
      title="シェル"
      subtitle={`${machine.name} · ${session.cwd}`}
      actions={
        <button
          ref={endButton}
          type="button"
          className={PANEL_BUTTON}
          aria-expanded={asking}
          onClick={() => {
            setError(undefined);
            if (asking) cancelButton.current?.focus();
            else setAsking(true);
          }}
        >
          終了
        </button>
      }
    >
      <div className="flex h-full flex-col gap-2">
        {asking && (
          <div role="group" aria-label="シェルの終了" className="flex flex-wrap items-center gap-x-3 gap-y-1.5 text-sm">
            <p className="min-w-0 flex-1 basis-60">{END_QUESTION}</p>
            <span className="flex shrink-0 gap-1.5">
              <button type="button" className={cn(PANEL_BUTTON, "text-red-400")} disabled={ending} onClick={() => void endShell()}>
                終了する
              </button>
              <button ref={cancelButton} type="button" className={PANEL_BUTTON} disabled={ending} onClick={close}>
                やめる
              </button>
            </span>
          </div>
        )}
        {error && (
          <p role="alert" className="text-sm text-red-400">
            {error}
          </p>
        )}
        <Terminal {...target} className="flex-1" onExit={exited} />
      </div>
    </Panel>
  );
}
