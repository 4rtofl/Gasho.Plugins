// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What plugin API 1.30 adds to MessageInput (4rtofl/Gasho.Web#209), until @gasho/plugin-sdk has it on npm: take this
// file away then, and raise the SDK in package.json.
import type { EffortLevel, SessionModel } from "@gasho/plugin-sdk";

declare module "@gasho/plugin-sdk" {
  /** What the person picked in MessageInput's pickers. */
  interface MessagePicks {
    model?: SessionModel;
    effort?: EffortLevel;
    agentModel?: string;
    agentEffort?: string;
  }
  interface MessageInputProps {
    /** Plugin API 1.30: the model and effort buttons left of the send button (not while just-chat-pickers is Off). */
    pickers?: boolean;
    /** Codex's and Antigravity's model (AgentModel.id) and effort (one of its efforts). */
    agentModel?: string;
    agentEffort?: string;
    onPicksChange?: (picks: MessagePicks) => void;
  }
}
