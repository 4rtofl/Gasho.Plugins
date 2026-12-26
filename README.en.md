<!--
SPDX-FileCopyrightText: 2026 4rtofl

SPDX-License-Identifier: MPL-2.0
-->

<p align="center">
  <a href="https://gasho.app/en/plugins/">
    <img src="./assets/readme/logo.svg" width="76" height="76" alt="Gasho logo" />
  </a>
</p>

<h1 align="center">Gasho Plugins</h1>

<p align="center">
  <strong>The official Gasho plugin catalog and the Rust SDK for building plugins.</strong>
</p>

<p align="center">
  <a href="https://github.com/4rtofl/Gasho.Plugins/releases"><img src="https://img.shields.io/github/v/release/4rtofl/Gasho.Plugins?label=plugins&color=08C" alt="Latest release" /></a>
  <img src="https://img.shields.io/badge/license-MPL--2.0-08C" alt="License: MPL-2.0" />
  <img src="https://img.shields.io/badge/Rust%20(WASM)%20%7C%20TypeScript-4493F8" alt="Rust (WASM) / TypeScript" />
  <a href="https://github.com/4rtofl/Gasho.Plugins"><img src="https://img.shields.io/github/stars/4rtofl/Gasho.Plugins?style=flat&label=%E2%98%85&color=08C" alt="GitHub stars" /></a>
</p>

<p align="center">
  <sub><a href="./README.md">日本語</a> · <strong>English</strong></sub>
</p>

<p align="center">
  <a href="https://gasho.app/download/"><strong>Download Gasho</strong></a> ·
  <a href="https://gasho.app/en/plugins/">Plugin list</a> ·
  <a href="https://gasho.app/docs/">Docs (ja)</a> ·
  <a href="https://gasho.app">Website</a> ·
  <a href="https://github.com/4rtofl/Gasho.Epic/issues">Issues</a>
</p>

<p align="center">
  <a href="https://gasho.app/en/plugins/">
    <img src="./assets/readme/hero-en.webp" width="100%" alt="Illustration of the Gasho Plugins screen showing cards for official plugins" />
  </a>
  <br />
  <sub>Illustration only. The actual screen and descriptions differ.</sub>
</p>

[Gasho](https://github.com/4rtofl/Gasho.GPUI) is a desktop app for running AI coding agents such as Claude Code and Codex in parallel. This repository contains the official plugins that add GitHub workflows, a Kanban board, chat, themes, and more to Gasho, along with an SDK (`gasho-plugin`) for writing plugins in Rust.

## Features

- **Add plugins from inside the app.** Published plugins appear on the Plugins screen in Gasho. When a new version is available, an update appears on the same screen.
- **Choose what you need.** Browse by genre, including integrations, work management, monitoring, appearance, developer tools, and themes.
- **Build your own.** Write the UI and machine-side code in TypeScript. With plugin API 2.x, you write plugins in Rust and build them to WebAssembly.

## Plugins

Plugin pages linked below are in Japanese.

### GitHub and work management

| Plugin | What it does |
| --- | --- |
| [GitHub Implement](./github-implement/README.md) | Read a worktree's issue and pull request in tabs beside the session, comment, and change assignees |
| [GitHub Review](./github-review/README.md) | Find pull requests to review, create a dedicated worktree and session, and send instructions |
| [GitHub](./github/README.md) | Read a repository's Actions, Projects, and Packages in the right panel |
| [Git](./git) | Read open issues and pull requests in the session's repository |
| [Kanban](./kanban/README.md) (カンバン) | Arrange worktrees from selected repositories and your pull requests in board columns |

### Chat and sessions

| Plugin | What it does |
| --- | --- |
| [Just Chat](./just-chat/README.md) | Chat with Claude, GPT, or Gemini without choosing a folder |
| [Conversession](./conversession/README.md) | Hold a timed meeting between multiple AIs and people, and produce the minutes |
| [KAIMAMI](./kaimami/README.md) | Check on a working session without leaving anything in its conversation |
| [OK](./ok/README.md) | Show buttons for the instructions you are likely to send after Claude replies |
| [Word Meaning](./word-meaning/README.md) | Briefly explain a term selected in Claude's answer, based on the surrounding text |
| [Remote Control Shell](./remote-control-shell/README.md) | Open a terminal in the session's folder in a panel |
| [Session List Rewind](./session-list-rewind/README.md) | Group sessions in the sidebar into categories by repository |

### Themes

| Plugin | What it does |
| --- | --- |
| [ayu Dark](./ayu-dark/README.md) | Apply the dark ayu colors to the whole app |
| [VS Code Dark 2026](./vscode-dark-2026/README.md) | Apply the VS Code Dark 2026 colors to the whole app |

The required versions of Gasho and `gasho-daemon` vary by plugin. See the [notes for each folder](./docs/development.md#プラグインのフォルダー) (ja).

## Install a plugin

The Gasho server fetches the catalog with GitHub CLI. First, run `gh auth login` on the machine running your Gasho server.

1. Open Plugins (「プラグイン」) in the Gasho sidebar and select Find (「探す」).
2. Search for a plugin, or filter by genre.
3. Check its permissions and where it runs, then press Install (「入れる」).

Enable, disable, or uninstall plugins under Installed (「入れているもの」). See the [plugin documentation](https://gasho.app/docs/plugins/) (ja) for details.

## Build a plugin

If this is your first plugin, start with the [beginner's guide](https://gasho.app/en/plugins/make/). It walks you through a small TypeScript plugin that adds buttons for frequently used instructions below the conversation.

To write a plugin in Rust, see [the Rust section of docs/development.md](./docs/development.md#rust-で書くプラグインの-api-2x) (ja). The SDK is in [`sdk/`](./sdk), and the API definitions (WIT) are in [`wit/`](./wit).

## Documentation

- [Plugins](https://gasho.app/docs/plugins/) (ja): installation, permissions, and authoring
- [Published plugins](https://gasho.app/docs/published-plugins/) (ja): descriptions and how to choose
- [Make a plugin](https://gasho.app/en/plugins/make/): steps for building your first plugin
- [Gasho quick start](https://gasho.app/docs/) (ja): setting up Gasho itself

## Development & Contributing

Issues and rules shared by all repositories are managed in [4rtofl/Gasho.Epic](https://github.com/4rtofl/Gasho.Epic). The documents below are in Japanese.

- Contribution guidelines and required checks: [CONTRIBUTING.md](./CONTRIBUTING.md)
- Building, testing, the Rust SDK, and installing plugins under development: [docs/development.md](./docs/development.md)
- Publishing and automatic merging of sub PRs: [docs/release.md](./docs/release.md)

## License

Licensed under the [Mozilla Public License 2.0 (MPL-2.0)](./LICENSE). For files containing third-party material, such as theme colors and the logo, see [`REUSE.toml`](./REUSE.toml) and [`LICENSES/`](./LICENSES).
