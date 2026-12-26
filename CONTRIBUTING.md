<!--
SPDX-FileCopyrightText: 2026 4rtofl

SPDX-License-Identifier: MPL-2.0
-->

# Gasho.Plugins への貢献

貢献の決まり（Issue の立て方、ブランチ、PR、レビューとマージ、リリース）は、Gasho のすべてのリポジトリで共通で、[Gasho.Epic の CONTRIBUTING.md](https://github.com/4rtofl/Gasho.Epic/blob/main/CONTRIBUTING.md) にあります。ここには、このリポジトリだけのことを書きます。

## 必須のチェック

main のルールセットは、PR に次のチェックを求めます。すべて通らないと、マージできません。

- `plugins`（`reuse lint` も流す。下の「著作権とライセンスの表示」。Rust の `cargo fmt --check`、world ごと（SDK の feature `daemon`・`hub`・`app` ごと、プラグインの crate の part ごと。`node scripts/wasm.ts cargo`）の `cargo clippy -- -D warnings`・`cargo test`・`wasm32-wasip3` のビルド、`npm run build` の component のビルドと確かめも流す）
- `UI/UX review`（プラグインの画面を変えた PR を Claude が見る。[4rtofl/uiux-auto-reviewer](https://github.com/4rtofl/uiux-auto-reviewer)）
- `epic-approved`（承認の要る Epic の sub PR を、その Epic の PR が承認されるまで main に入れない。[4rtofl/Gasho.Epic#894](https://github.com/4rtofl/Gasho.Epic/issues/894)）
  - 承認の要る Epic（Epic の bot が、その Epic の PR に承認を求めるもの）の sub PR では、Epic の PR が承認されるまで pending のままです。承認されると、Epic の bot が success にします
  - ほかの PR（承認の要らない Epic の sub PR、sub PR でない PR）には、Gasho.Epic の sub PR の bot（Gasho Triage の App。`.github/workflows/sub-pr-auto-merge.yml`）が、すぐ success を付けます
  - fork からの PR には付きません。fork からの PR は受け付けません（[Gasho.Epic の CONTRIBUTING.md](https://github.com/4rtofl/Gasho.Epic/blob/main/CONTRIBUTING.md)）
  - 判定と付け方は、[Gasho.Epic の README の「sub PR の自動マージ」](https://github.com/4rtofl/Gasho.Epic/blob/main/README.md#承認の要る-epic-の-sub-prepic-approved)にあります

必須のチェックや、下の「手元で確かめる」のコマンドを変えたときは、このファイルを同じ PR で直します。[Gasho.Epic の CONTRIBUTING.md](https://github.com/4rtofl/Gasho.Epic/blob/main/CONTRIBUTING.md) の必須のチェックの表も、同じ親の Issue の中で直します（[この決まりを変えるとき](https://github.com/4rtofl/Gasho.Epic/blob/main/CONTRIBUTING.md#この決まりを変えるとき)）。

## 手元で確かめる

PR を出す前に、次を流します。

Node.js 24.2 以上（`.nvmrc`）で、先に `npm ci` で依存パッケージを入れておきます（GitHub Packages を読むトークンが要ります。[docs/development.md](docs/development.md#ビルドする) を見てください）。Rust は `rust-toolchain.toml` の版（1.100.1、target `wasm32-wasip3`）を `rustup toolchain install` で入れ、wasm-tools を `cargo install --locked wasm-tools@1.264.0` で入れておきます（`npm test` の component の試験と、`npm run build` の component の確かめが使います）。

```sh
pipx run reuse==6.3.0 lint
node scripts/check.ts
cargo fmt --all --check
node scripts/wasm.ts cargo clippy --all-targets -- -D warnings
node scripts/wasm.ts cargo test
node scripts/wasm.ts cargo build --target wasm32-wasip3
npm run typecheck
npm test
npm run build
```

## daemon の部分を Rust に移す

1.x の daemon の部分（TypeScript の `daemon.js`）を Rust の component に移す PR は、次の順に進めます。置き場、見本の録り方と使い方は、[docs/development.md の「daemon の部分を Rust に移す」](docs/development.md#daemon-の部分を-rust-に移す)にあります。

1. 今の答えを見本に録る（`npm run samples -- <プラグイン>`）。見本は、Rust より先のコミットに入れます
2. Rust を `<プラグイン>/src/daemon/` に書き、見本との突き合わせ（`gasho_plugin::samples`）を通す
3. TypeScript の daemon の部分とその試験を消し、`src/daemon/index.ts` を、古い gasho-daemon に更新を促すだけのもの（`old-daemon/`）に替える
4. `gasho-plugin.json` に `wasm` を足して `version` を上げる。`Cargo.toml` の `version` も同じにします

3 のあとは録り直せません。見本と違う答えにするときは、見本を手で直し、わけを PR に書きます。

## AEL

`.ael/` には、このリポジトリの設計を [AEL](https://ael.sh/docs/)（[0xff-ai/ael](https://github.com/0xff-ai/ael) の v0.3.0）の KCL で書いています（[4rtofl/Gasho.Epic#1200](https://github.com/4rtofl/Gasho.Epic/issues/1200)）。主なコンポーネントと、それぞれが持つファイル（`impl.Bind` の `owns`）、禁じる依存（`forbids`）とその理由の Decision、守っている不変条件と、それを確かめる試験（`verified_by`）です。CI の `ael` の job（`.github/workflows/ael.yml`）が、`ael check` で、LLM を呼ばずに構文木でコードと突き合わせます。禁じた依存を破る import を足すと、理由の Decision を添えて落ちます。

- `ael` の job は、main のルールセットの必須のチェックに入れていません。2 週の様子見のあとに、別の Issue で決めます。落ちたときは、`gh run view <run> --log-failed` で読んで直します
- PR では `ael check --allow-spec-edit --incremental --base <base> --strict` と `ael diff --base <base> --fail-on-breaking HEAD` を、main の push では `ael check --strict` を流します。`<base>` は、checkout したマージのコミットの 1 つめの親（`HEAD^1`）で、そのマージを作ったときの base です。CI を待つあいだに base のブランチが進んでも、比べる相手は変わりません。`--allow-spec-edit` は、job が変えた `.ael/` でもコードと突き合わせるためのもので、変更を受け入れることではありません
- `.ael/` を変える PR は、親の `bump:*` を問わず、人のレビューに回します。受け入れるかは、Gasho.Epic の Epic の PR で、CODEOWNERS の `*` の行の人が Approve して決めます（[Gasho.Epic の CONTRIBUTING.md](https://github.com/4rtofl/Gasho.Epic/blob/main/CONTRIBUTING.md)）
- 今のコードが破っている境界は、仕様を曲げて合わせず、`impl.Gap` か Decision に書きます。仕様に合わせるためにコードを直すのは、別の Issue で行います
- 画面の部分（`src/web`）のあるプラグインを足すときは、`.ael/system.k` の `web_side` の `owns` に、そのプラグインの glob を足します。足さないと、そのファイルは持ち主が無く（`bind/unowned-file`）、`ael` の job が落ちます。AEL は、ファイルに当たる glob の全てのコンポーネントの `forbids` を当てるので、`*/src/web/**` のようにまとめると、`github_implement_web` のファイルにまで `web_side` の `forbids` が当たります
- プラグインの API 2.0 の Rust（`src/*.rs`）を持つプラグインを足すときも同じに、daemon の部分なら `daemon_side`、hub の部分なら `hub_side`、app の部分なら `app_side` の `owns` に、そのプラグインの `<プラグイン>/src/*.rs` を足します。`*/src/*.rs` とまとめると、`plugin_sdk` の `sdk/src/*.rs` にまで当たります
- daemon の部分の Rust を `<プラグイン>/src/daemon/` に置くとき（1.x の daemon の部分を Rust に移すとき。[docs/development.md](docs/development.md#daemon-の部分を-rust-に移す)）は、`.ael/` に足しません。`daemon_side` の `*/src/daemon/**` が、もう持ち主です。同じわけで、`sdk/src/daemon/` というフォルダーは作りません（SDK のファイルが `daemon_side` のものにもなります）
- `.ael/` の文面（title・statement・rationale・reason・Gap の reason など）は日本語で、ID・記号・glob・package の名前は英語で書きます

### エージェントが触るとき

- コードや `.ael/` を触る前に、AEL のスキルの ael-understand で、触るファイルの持ち主・禁じた依存・結んだ試験を読みます。スキルは、`ael setup` と同じ置き場の `.claude/skills/` と `.agents/skills/` に、v0.3.0 の `skills/` の 4 つ（ael-understand・ael-init・ael-edit・ael-code）をそのまま置いています（Apache-2.0。`REUSE.toml`）
- 手元の機械では `ael` を入れず、動かしません（入れるかは利用者が決めます）。`ael check` は CI に任せ、試すときは Draft の PR で CI を回します
- スキルが言う `ael map`・`ael contract` などは手元で流せないので、`.ael/*.k` を読んで代えます

### pins を作り直す

`code`・`verified_by` で記号に結ぶと、`ael check --strict` は、`.ael/ael.pins` が結び先と合わないと落ちます。pins のハッシュは `ael pin` でしか作れないので、`ael` の job の最後の手順が、check が落ちても `ael pin` で `.ael/ael.pins` を作り直し、Artifact `ael-pins`（中身は `ael.pins` だけ）に上げます。

1. 結び先を変えたコミットを push して、`ael` の job を回します
2. 届いた pins を受け取ります：`gh run download <run> -n ael-pins -D <一時のフォルダー>`（`<一時のフォルダー>/ael.pins` に届きます）
3. 受け取った `ael.pins` と手元の `.ael/ael.pins` の差分を読み、増えた・変わった結び先が意図どおりか（結ぶつもりの記号と試験だけか）を確かめてから、`.ael/ael.pins` に置いてコミットします

pins の変更も `.ael/` の変更で、人のレビューに回ります。

### 版を上げる

AEL の版は、`.github/workflows/ael.yml` の `AEL_VERSION` の 1 か所にあります。上げるときは、同じ版の `skills/*/SKILL.md` を `.claude/skills/` と `.agents/skills/` に置き直し、`.ael/kcl.mod` の `edition` をその版の `ael init` が書くものに合わせ、`REUSE.toml` の版の書き込みも直します。`ael diff` は、新しい版で main の `.ael/` を読めないと 70 で落ちます。版の上げ方の決まりは、[Gasho.Epic の CONTRIBUTING.md](https://github.com/4rtofl/Gasho.Epic/blob/main/CONTRIBUTING.md) に従います。

## 著作権とライセンスの表示

全てのファイルに、[REUSE](https://reuse.software/) の形で著作権とライセンスを書きます。CI の `plugins` が `reuse lint` で確かめ、表示の無いファイルがあると落ちます。

- ファイルを足したら、先頭に表示を入れます: `pipx run reuse==6.3.0 annotate --copyright 4rtofl --year <今年> --license MPL-2.0 <ファイル>`
- コメントを書けないファイル（JSON・画像・lock ファイルなど）と、作ったまま置くファイル（生成物・テストの fixture）は、`REUSE.toml` に書きます
- 第三者が作ったもの（フォント・音・絵・取り込んだ部品のコード）は、元の著作者とライセンスで書き、そのライセンスの本文を `LICENSES/` に置きます（`pipx run reuse==6.3.0 download <SPDX の ID>`）
- `reuse` は libmagic でファイルの文字コードを読みます。macOS では、先に `brew install libmagic` を入れます
