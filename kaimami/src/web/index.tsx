// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The web part of KAIMAMI: 「覗く」 in a session's header, right of 「シェル」 (order 450), and the panel it opens
// (panel.tsx), for the sessions whose agent can fork them.
import { Eye } from "lucide-react";
import { definePlugin, type SessionContext } from "@gasho/plugin-sdk";
import { apiAtLeast, isPeekAgent, SESSION_RUN_API } from "../types.ts";
import { PeekPanel } from "./panel";
import "./style.css";

/**
 * Sessions of an agent that forks, where the daemon part can be asked: those of the home account, and the others (of
 * another account, of an API connection) where gasho-daemon runs the fork with the session's account and connection,
 * from plugin API 1.31 (MachineInfo.pluginApi). An older one would fork them as the home account, and send the
 * conversation of an API connection's session to Anthropic: the daemon part refuses them (README.md「アカウントと環境」).
 */
export const shows = (c: SessionContext) =>
  c.machine.connected &&
  c.daemon.ready &&
  isPeekAgent(c.session.agent ?? "claude") &&
  (c.session.account === undefined || c.session.account === "home" || apiAtLeast(c.machine.pluginApi, SESSION_RUN_API));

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
