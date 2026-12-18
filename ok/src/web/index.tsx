// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The web part of OK: once Claude has replied in a session, buttons with the prompts the person is likely to send next
// (suggestions.tsx), and useSendInput (the permission session.input) to send one. They go at the bottom of the latest
// reply's card (replyCardEnd, P24, plugin API 1.29) on a screen that has it (the Beta feature ai-response-cards on), and
// else at the end of the conversation (P13, plugin API 1.2), right above the chat box, as before. On the settings screen,
// the history of what was sent after them on each working server (settings.tsx).
//
// gasho-plugin.json keeps "api": "1.4", so that a screen of plugin API 1.28 or older still loads the plugin: such a
// screen reads no replyCardEnd, and its SessionContext.replyCardEnd is undefined, so the buttons show in P13 there.
import { definePlugin, type ConversationEndItem, type PluginDefinition, type SessionContext } from "@gasho/plugin-sdk";
import { Settings } from "./settings";
import { Suggestions } from "./suggestions";
import "./style.css";

/** SessionInfo.agent (plugin API 1.16; absent means Claude Code), which the SDK this repository builds with lacks. */
const agentOf = (c: SessionContext) => (c.session as { agent?: string }).agent ?? "claude";

/**
 * SessionContext.replyCardEnd (plugin API 1.29), which the SDK this repository builds with lacks: true when the
 * session's screen has the bottom of the latest reply's card, false when it does not, undefined on an older screen.
 */
export const hasReplyCardEnd = (c: SessionContext) => (c as { replyCardEnd?: boolean }).replyCardEnd === true;

/** Sessions Gasho can type into, of Claude Code, waiting for the person after a reply. */
export const shows = (c: SessionContext) =>
  c.machine.connected && c.daemon.ready && c.session.managed === true && agentOf(c) === "claude" && c.session.status === "idle";

/** PluginDefinition.replyCardEnd (plugin API 1.29), which the SDK this repository builds with lacks: shaped as conversationEnd. */
type Definition = PluginDefinition & { replyCardEnd?: ConversationEndItem[] };

const definition: Definition = {
  // On a screen with the bottom of the latest reply's card: there, and only there.
  replyCardEnd: [{ id: "suggestions", order: 900, when: shows, component: Suggestions }],
  // On a screen without it (ai-response-cards off, or an older Gasho): at the end of the conversation, as before.
  conversationEnd: [{ id: "suggestions", order: 900, when: (c) => !hasReplyCardEnd(c) && shows(c), component: Suggestions }],
  settings: Settings,
};

export default definePlugin(definition);
