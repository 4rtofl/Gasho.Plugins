<!--
SPDX-FileCopyrightText: 2026 4rtofl

SPDX-License-Identifier: MPL-2.0
-->

# Gasho.Plugins への貢献

貢献の決まり（Issue の立て方、ブランチ、PR、レビューとマージ、リリース）は、Gasho のすべてのリポジトリで共通で、[Gasho.Epic の CONTRIBUTING.md](https://github.com/4rtofl/Gasho.Epic/blob/main/CONTRIBUTING.md) にあります。ここには、このリポジトリだけのことを書きます。

## 必須のチェック

main のルールセットは、PR に次のチェックを求めます。すべて通らないと、マージできません。

- `plugins`（`reuse lint` も流す。下の「著作権とライセンスの表示」。Rust の `cargo fmt --check`・`cargo clippy -- -D warnings`・`cargo test`、SDK の feature `daemon`・`hub`・`app` ごとの `wasm32-wasip3` のビルド、`npm run build` の component のビルドと確かめも流す）
- `UI/UX review`（プラグインの画面を変えた PR を Claude が見る。[4rtofl/uiux-auto-reviewer](https://github.com/4rtofl/uiux-auto-reviewer)）
- `epic-approved`（承認の要る Epic の sub PR を、その Epic の PR が承認されるまで main に入れない。[4rtofl/Gasho.Epic#894](https://github.com/4rtofl/Gasho.Epic/issues/894)）
  - 承認の要る Epic（Epic の bot が、その Epic の PR に承認を求めるもの）の sub PR では、Epic の PR が承認されるまで pending のままです。承認されると、Epic の bot が success にします
  - ほかの PR（承認の要らない Epic の sub PR、sub PR でない PR）には、Gasho.Epic の sub PR の bot（Gasho Triage の App。`.github/workflows/sub-pr-auto-merge.yml`）が、すぐ success を付けます
  - fork からの PR には付きません。fork からの PR は受け付けません（[Gasho.Epic の CONTRIBUTING.md](https://github.com/4rtofl/Gasho.Epic/blob/main/CONTRIBUTING.md)）
  - 判定と付け方は、[Gasho.Epic の README の「sub PR の自動マージ」](https://github.com/4rtofl/Gasho.Epic/blob/main/README.md#承認の要る-epic-の-sub-prepic-approved)にあります

必須のチェックや、下の「手元で確かめる」のコマンドを変えたときは、このファイルを同じ PR で直します。[Gasho.Epic の CONTRIBUTING.md](https://github.com/4rtofl/Gasho.Epic/blob/main/CONTRIBUTING.md) の必須のチェックの表も、同じ親の Issue の中で直します（[この決まりを変えるとき](https://github.com/4rtofl/Gasho.Epic/blob/main/CONTRIBUTING.md#この決まりを変えるとき)）。

## 手元で確かめる

PR を出す前に、次を流します。

Node.js 24.2 以上（`.nvmrc`）で、先に `npm ci` で依存パッケージを入れておきます（GitHub Packages を読むトークンが要ります。[README](README.md) を見てください）。Rust は `rust-toolchain.toml` の版（1.100.1、target `wasm32-wasip3`）を `rustup toolchain install` で入れ、wasm-tools を `cargo install --locked wasm-tools@1.264.0` で入れておきます（`npm test` の component の試験と、`npm run build` の component の確かめが使います）。

```sh
pipx run reuse==6.3.0 lint
node scripts/check.ts
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
for world in hub app; do cargo clippy -p gasho-plugin --features "$world" --all-targets -- -D warnings; done
cargo test --workspace
for world in daemon hub app; do cargo build -p gasho-plugin --features "$world" --target wasm32-wasip3; done
npm run typecheck
npm test
npm run build
```

## 著作権とライセンスの表示

全てのファイルに、[REUSE](https://reuse.software/) の形で著作権とライセンスを書きます。CI の `plugins` が `reuse lint` で確かめ、表示の無いファイルがあると落ちます。

- ファイルを足したら、先頭に表示を入れます: `pipx run reuse==6.3.0 annotate --copyright 4rtofl --year <今年> --license MPL-2.0 <ファイル>`
- コメントを書けないファイル（JSON・画像・lock ファイルなど）と、作ったまま置くファイル（生成物・テストの fixture）は、`REUSE.toml` に書きます
- 第三者が作ったもの（フォント・音・絵・取り込んだ部品のコード）は、元の著作者とライセンスで書き、そのライセンスの本文を `LICENSES/` に置きます（`pipx run reuse==6.3.0 download <SPDX の ID>`）
- `reuse` は libmagic でファイルの文字コードを読みます。macOS では、先に `brew install libmagic` を入れます
