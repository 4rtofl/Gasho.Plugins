// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The web part of KAIMAMI: 「覗く」 in a session's header, right of 「シェル」 (order 450), and the panel it opens
// (panel.tsx), for the sessions whose agent can fork them.
import { Eye } from "lucide-react";
import { definePlugin, type SessionContext } from "@gasho/plugin-sdk";
import { AGENTS } from "../types.ts";
import { PeekPanel } from "./panel";
import "./style.css";

/**
 * SessionInfo.account, which the SDK this repository builds with lacks. The fork runs as the home account: a session
 * of another account or of an API connection must not be forked there (README.md「アカウントと環境」).
 */
const accountOf = (c: SessionContext) => (c.session as { account?: string }).account;

/** Sessions of an agent that forks, of the home account, where the daemon part can be asked. */
export const shows = (c: SessionContext) =>
  c.machine.connected &&
  c.daemon.ready &&
  (AGENTS as readonly string[]).includes(c.session.agent ?? "claude") &&
  (accountOf(c) === undefined || accountOf(c) === "home");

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
