// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// A file read as text, which Vite's import.meta.glob gives with ?raw (test/daemon.ts expands it).
declare global {
  interface ImportMeta {
    glob<T>(pattern: string | string[], options: { eager: true; query?: string; import?: string }): Record<string, T>;
  }
}

export const TEXTS = import.meta.glob<string>("./index.ts", { query: "?raw", import: "default", eager: true });
