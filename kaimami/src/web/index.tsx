// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The web part of KAIMAMI: 「覗く」 in a session's header, right of 「シェル」 (order 450), and the panel it opens
// (panel.tsx), for the sessions whose agent can fork them.
import { Eye } from "lucide-react";
import { definePlugin, type SessionContext } from "@gasho/plugin-sdk";
import { PLUGIN_API } from "@gasho/plugin-sdk/exports";
import { accountOf, AGENTS, apiAtLeast, SESSION_RUN_API } from "../types.ts";
import { PeekPanel } from "./panel";
import "./style.css";

/**
 * Sessions of an agent that forks, where the daemon part can be asked: those of the home account, and the others (of
 * another account, of an API connection) where the fork runs with the session's account and connection, which needs
 * plugin API 1.31 of gasho-daemon (MachineInfo.pluginApi) and of the SDK this plugin is built with (`sdkApi`). Elsewhere
 * the fork would run as the home account, and send the conversation of an API connection's session to Anthropic
 * (README.md「アカウントと環境」).
 */
export const showsWith = (sdkApi: string) => (c: SessionContext) => {
  const account = accountOf(c.session);
  return (
    c.machine.connected &&
    c.daemon.ready &&
    (AGENTS as readonly string[]).includes(c.session.agent ?? "claude") &&
    (account === undefined || account === "home" || (apiAtLeast(sdkApi, SESSION_RUN_API) && apiAtLeast(c.machine.pluginApi, SESSION_RUN_API)))
  );
};

export const shows = showsWith(PLUGIN_API);

export default definePlugin({
  sessionHeader: [
    {
      id: "peek",
      label: "覗く",
      icon: Eye,
      title: "このセッションのいまの様子を、会話に何も残さずに聞く",
      order: 460,
      when: shows,
      panel: { id: "peek" },
    },
  ],
  sessionPanels: { peek: PeekPanel },
});
