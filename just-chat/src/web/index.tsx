// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The web part of Just Chat: "Chat" in the sidebar (P1), which opens the chat used last, and the Chat page (P2) with
// the chats of every working server and the one open (page.tsx), and its section of Gasho's settings (settings.tsx).
import { definePlugin } from "@gasho/plugin-sdk";
import { MessageCircle } from "lucide-react";
import { ChatPage } from "./page.tsx";
import { Settings } from "./settings.tsx";
import "./style.css";

export default definePlugin({
  sidebar: [{ id: "chat", label: "Chat", icon: MessageCircle, page: { id: "chat" } }],
  pages: { chat: ChatPage },
  settings: Settings,
});
