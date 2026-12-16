// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The shell panel of a session (README.md「パネル」): the terminal of the session's folder, drawn by Gasho's screen
// (the SDK's Terminal), and "終了" in its header, which ends the shell at once.
import { useState } from "react";
import { Panel, PANEL_BUTTON, Terminal, useNavigation, useTerminalEnd, type PanelProps, type TerminalExit } from "@gasho/plugin-sdk";

export function ShellPanel({ machine, session }: PanelProps) {
  const end = useTerminalEnd();
  const nav = useNavigation();
  const [ending, setEnding] = useState(false);
  const [error, setError] = useState<string>();
  const target = { machine: machine.id, sessionId: session.sessionId };

  // Not disabled while ending: a disabled button drops the focus to the page's body, and it should stay on "終了"
  // when the shell could not be ended.
  const endShell = async () => {
    if (ending) return;
    setEnding(true);
    setError(undefined);
    const r = await end(target);
    setEnding(false);
    if (!r.ok) setError(r.error);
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
        <button type="button" className={PANEL_BUTTON} onClick={() => void endShell()}>
          終了
        </button>
      }
    >
      <div className="flex h-full flex-col gap-2">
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
