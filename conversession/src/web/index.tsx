// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The web part of Conversession: sidebar entry, main page, and working server setting.
import { definePlugin } from "@gasho/plugin-sdk";
import { MessagesSquare } from "lucide-react";
import { ConversessionPage } from "./page.tsx";
import { Settings } from "./settings.tsx";
import "./style.css";

export default definePlugin({
  sidebar: [{ id: "conversession", label: "Conversession", icon: MessagesSquare, page: { id: "conversession" } }],
  pages: { conversession: ConversessionPage },
  settings: Settings,
});
