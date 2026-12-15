// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The web part of Remote Control Shell: "シェル" in a session's header, right of "ファイル" (order 400), and the panel
// it opens, with the terminal of the session's folder (README.md「画面」).
import { SquareTerminal } from "lucide-react";
import { definePlugin } from "@gasho/plugin-sdk";
import { ShellPanel } from "./panel";

export default definePlugin({
  sessionHeader: [
    {
      id: "shell",
      label: "シェル",
      icon: SquareTerminal,
      title: "このセッションのフォルダーのターミナルを開く（出力は会話に入らない）",
      order: 450,
      panel: { id: "shell" },
    },
  ],
  sessionPanels: { shell: ShellPanel },
});
