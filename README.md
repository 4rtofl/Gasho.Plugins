<!--
SPDX-FileCopyrightText: 2026 4rtofl

SPDX-License-Identifier: MPL-2.0
-->

<p align="center">
  <a href="https://gasho.app/plugins/">
    <img src="./assets/readme/logo.svg" width="76" height="76" alt="Gasho ロゴ" />
  </a>
</p>

<h1 align="center">Gasho Plugins</h1>

<p align="center">
  <strong>Gasho の公式プラグインカタログと、プラグイン開発用の Rust SDK</strong>
</p>

<p align="center">
  <a href="https://github.com/4rtofl/Gasho.Plugins/releases"><img src="https://img.shields.io/github/v/release/4rtofl/Gasho.Plugins?label=plugins&color=08C" alt="最新リリース" /></a>
  <img src="https://img.shields.io/badge/license-MPL--2.0-08C" alt="License: MPL-2.0" />
  <img src="https://img.shields.io/badge/Rust%20(WASM)%20%7C%20TypeScript-4493F8" alt="Rust (WASM) / TypeScript" />
  <a href="https://github.com/4rtofl/Gasho.Plugins"><img src="https://img.shields.io/github/stars/4rtofl/Gasho.Plugins?style=flat&label=%E2%98%85&color=08C" alt="GitHub stars" /></a>
</p>

<p align="center">
  <sub><strong>日本語</strong> · <a href="./README.en.md">English</a></sub>
</p>

<p align="center">
  <a href="https://gasho.app/download/"><strong>Gasho をダウンロード</strong></a> ·
  <a href="https://gasho.app/plugins/">プラグイン一覧</a> ·
  <a href="https://gasho.app/docs/">ドキュメント</a> ·
  <a href="https://gasho.app">公式サイト</a> ·
  <a href="https://github.com/4rtofl/Gasho.Epic/issues">Issues</a>
</p>

<p align="center">
  <a href="https://gasho.app/plugins/">
    <img src="./assets/readme/hero-ja.webp" width="100%" alt="Gasho の「プラグイン」画面に公式プラグインのカードが並んでいるイメージ" />
  </a>
  <br />
  <sub>画面はイメージです。実際の表示や説明文とは異なります。</sub>
</p>

[Gasho](https://github.com/4rtofl/Gasho.GPUI) は、Claude Code や Codex などの AI コーディングエージェントを並行して動かすデスクトップアプリです。このリポジトリには、Gasho に GitHub 連携・カンバン・チャット・テーマなどを足す公式プラグインと、プラグインを Rust で書くための SDK（`gasho-plugin`）があります。

## 主な特徴

- **アプリの中から追加できる。** 公開済みのプラグインは Gasho の「プラグイン」画面に並びます。新しい版が出ると、同じ画面に「更新」が表示されます。
- **必要な機能を選べる。** 連携・作業の管理・監視・見た目・開発ツール・テーマなどのジャンルから探せます。
- **自分でも作れる。** 画面とマシン側の処理は TypeScript で書けます。プラグインの API 2.x では、Rust で書いて WebAssembly にビルドします。

## プラグイン一覧

### GitHub と作業の管理

| プラグイン | できること |
| --- | --- |
| [GitHub Implement](./github-implement/README.md) | worktree の Issue と Pull request を、セッションと並んだタブで読み、コメントや担当の変更をする |
| [GitHub Review](./github-review/README.md) | レビューする Pull request を探し、専用の worktree とセッションを作って指示を送る |
| [GitHub](./github/README.md) | リポジトリの Actions・Projects・Packages を右のパネルで読む |
| [Git](./git) | セッションのリポジトリで開いている Issue と Pull request を読む |
| [カンバン](./kanban/README.md) | 選んだリポジトリの worktree と自分の Pull request を、列のボードに並べる |

### チャットとセッション

| プラグイン | できること |
| --- | --- |
| [Just Chat](./just-chat/README.md) | フォルダーを選ばずに、Claude・GPT・Gemini とチャットする |
| [Conversession](./conversession/README.md) | 複数の AI と人間が制限時間つきの会議で議論し、議事録まで作る |
| [KAIMAMI](./kaimami/README.md) | 作業中のセッションの様子を、会話に何も残さずに確かめる |
| [OK](./ok/README.md) | Claude の返答のあとに、次に送りそうな指示をボタンで出す |
| [Word Meaning](./word-meaning/README.md) | Claude の回答で選んだ語の意味を、前後の文に合わせて一言で出す |
| [Remote Control Shell](./remote-control-shell/README.md) | セッションのフォルダーのターミナルをパネルで開く |
| [Session List Rewind](./session-list-rewind/README.md) | サイドバーのセッションを、リポジトリごとのカテゴリに分けて並べる |

### テーマ

| プラグイン | できること |
| --- | --- |
| [ayu Dark](./ayu-dark/README.md) | 画面全体を ayu の暗い配色にする |
| [VS Code Dark 2026](./vscode-dark-2026/README.md) | 画面全体を VS Code の Dark 2026 の配色にする |

対応する Gasho や `gasho-daemon` の条件は、プラグインごとに異なります。[フォルダーごとの説明](./docs/development.md#プラグインのフォルダー)を参照してください。

## Gasho に入れる

カタログは Gasho サーバーが GitHub CLI で取得します。先に、Gasho サーバーを動かしているマシンで `gh auth login` を実行してください。

1. Gasho のサイドバーで「プラグイン」を開き、「探す」を選びます。
2. 使いたいプラグインを検索するか、ジャンルで絞り込みます。
3. 権限と動作する場所を確認し、「入れる」を押します。

有効・無効の切り替えとアンインストールは「入れているもの」で行います。詳しくは[プラグインのドキュメント](https://gasho.app/docs/plugins/)を参照してください。

## プラグインを作る

はじめて作るときは、[入門ガイド](https://gasho.app/plugins/make/)から始められます。よく使う指示のボタンを会話の下に出す小さなプラグインを、TypeScript で作ります。

Rust で書く場合は、[docs/development.md の「Rust で書く」](./docs/development.md#rust-で書くプラグインの-api-2x)を参照してください。SDK は [`sdk/`](./sdk)、API の定義（WIT）は [`wit/`](./wit) にあります。

## ドキュメント

- [プラグイン](https://gasho.app/docs/plugins/)：入れ方、権限、作り方
- [公開中のプラグイン](https://gasho.app/docs/published-plugins/)：各プラグインの説明と選び方
- [プラグインを作る](https://gasho.app/plugins/make/)：最初の 1 つを作る手順
- [Gasho のクイックスタート](https://gasho.app/docs/)：Gasho 本体の導入

## 開発・コントリビュート

Issue の管理と全リポジトリ共通の決まりは [4rtofl/Gasho.Epic](https://github.com/4rtofl/Gasho.Epic) にあります。

- 貢献のルールと必須のチェック：[CONTRIBUTING.md](./CONTRIBUTING.md)
- ビルド・テスト・Rust SDK・開発中のプラグインの入れ方：[docs/development.md](./docs/development.md)
- 公開の仕組みと sub PR の自動マージ：[docs/release.md](./docs/release.md)

## ライセンス

[Mozilla Public License 2.0 (MPL-2.0)](./LICENSE) で公開しています。テーマの配色やロゴなど、第三者の素材を含むファイルのライセンスは [`REUSE.toml`](./REUSE.toml) と [`LICENSES/`](./LICENSES) を参照してください。
