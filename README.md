<!--
SPDX-FileCopyrightText: 2026 4rtofl

SPDX-License-Identifier: MPL-2.0
-->

# GashoPlugins

[Gasho](https://github.com/4rtofl/Gasho) のプラグインを置くリポジトリ。プラグインごとに、ID と同じ名前のフォルダーを並べる。プラグインの仕組みと API は、Gasho の [docs/plugins.md](https://github.com/4rtofl/Gasho/blob/main/docs/plugins.md) にまとめた。

| フォルダー | プラグイン |
|---|---|
| `ayu-dark/` | Gasho の画面全体を、ayu Dark（ayu-theme/vscode-ayu の `ayu-dark.json`、MIT）の色にするテーマ。プラグインの API 1.6 に対応した Gasho が要る |
| `conversession/` | 複数の AI（Claude Code・Codex）と人間が、制限時間つきで会議のように議論し、議事録まで作る。会議の進行とログの保存は working server の daemon の部分が担い、ブラウザーを閉じても進む。プラグインの API 1.16 に対応した Gasho が要る。daemon の部分は API 2 の wasm（`daemon.wasm`）で、`wasm.api` のプラグインの API に対応した gasho-daemon と Gasho サーバーで動く。仕様は [conversession/README.md](conversession/README.md) |
| `git/` | セッションのリポジトリの、開いている Issue と Pull request を読む。ホームのタイルに、リポジトリごとの数を出す。working server の GitHub CLI（gh）を使う。Rust で書いた daemon の部分（`daemon.wasm`、パネル）と hub の部分（`hub.wasm`、タイル）だけを持つ。プラグインの API 2.2 に対応した Gasho と gasho-daemon が要る |
| `github/` | セッションのヘッダーの「Actions」「Projects」「Packages」から右にパネルを開き、リポジトリの GitHub Actions の実行（ジョブ、ステップ、失敗したログの末尾）、Project のボード、パッケージの版を読む。読むだけで、GitHub は変えない。Rust で書いた daemon の部分（`daemon.wasm`）だけを持つ。プラグインの API 2.2 に対応した Gasho と gasho-daemon が要る。仕様は [github/README.md](github/README.md) |
| `github-implement/` | worktree の Issue（ブランチ名の番号）と Pull request（そのブランチのもの）を、セッションと並んだタブで読む。1 件の画面は会話・コミット・チェック・ファイルのタブに分かれ、題と本文の変更、担当、ラベル、コメント、閉じる・開き直す、Draft の切り替えを、GitHub を開かずに行う。マージ済みの Pull request の画面からは、その worktree とセッションをまとめて削除できる。設定すると、マージ済みで使わなくなった worktree を、自動で削除する。ここ 24 時間に開いた worktree を、設定の間隔（既定は 60 秒）で読み直す。プラグインの API 1.10 に対応した Gasho が要る。daemon の部分は wasm で、`wasm.api` のプラグインの API に対応した gasho-daemon が要る。仕様と足し方は [github-implement/README.md](github-implement/README.md) |
| `github-review/` | 自分にレビューを頼まれた Pull request、選んだ repo で自分が作った Pull request、選んだ repo の Pull request を、GitHub の一覧と同じ書き方で探す。行から、primary checkout の隣にレビュー用の worktree（`review-<リポジトリ名>-<PR 番号>`）を作り、その中でセッションを起動して、選んだテンプレートの指示を送る。済んだら worktree とローカルのブランチを片付ける。working server の git と gh を使う。プラグインの API 1.15 に対応した Gasho サーバーと gasho-daemon が要る。daemon の部分は wasm で、プラグインの API 2.2 に対応したものが要る。仕様は [github-review/README.md](github-review/README.md) |
| `just-chat/` | どのフォルダーにも属さないチャットを、working server の Claude Code・Codex・Antigravity で使う。サイドバーの「Chat」の画面で、左に日付で分けたチャットの一覧、右に会話を出す。最初の画面の「Claude／GPT／Gemini でチャットを始める」で、設定の working server に、プラグインの `dataDir/chats/<chatId>/` の空のフォルダーで、Web 検索と Web からの取得だけを使えるセッションとして起動する。入力欄でモデルと effort を変えられる（Beta 機能 `just-chat-pickers`）。一覧（題名・エージェント・作った時刻・セッション ID）だけを持ち、会話の中身は持たない。名前の変更と削除もできる。Gasho の記録から消えたチャットは、開いたときに続きから開き直す。プラグインの API 1.30 に対応した Gasho と、チャットの起動に対応した gasho-daemon が要る。daemon の部分は API 2 の wasm（`daemon.wasm`）で、`wasm.api` のプラグインの API に対応した gasho-daemon と Gasho サーバーで動く。仕様は [just-chat/README.md](just-chat/README.md) |
| `kaimami/` | 作業中のセッションの様子を、会話に何も残さずに覗く。セッションのヘッダーの「覗く」から右にパネルを開き、押すたびに、gasho-daemon に頼んで、セッションを**フォーク**した写しに 1 回だけ聞き（Claude Code・Codex・Antigravity）、いまの様子を時刻つきのカードで出す。質問を書くこともできる。写しは、セッションと同じアカウント・同じ接続先で、ツールを使えない状態で動き、答えのあとも、失敗のあとも、止めたあとも、gasho-daemon が片付ける。親のセッションは止めず、会話・記録・一覧に何も残さない。同じセッションの同じ質問は答えを分け合い、同時に動かすのは同じセッションで 2 つ、全体で 4 つまで。答えは、セッションごとに新しいものから 50 件を working server に残し、最後に覗いてから 30 日で消す。覗くには、`wasm.api` のプラグインの API に対応した Gasho サーバーと gasho-daemon が要る。仕様は [kaimami/README.md](kaimami/README.md) |
| `kanban/` | 選んだ repo の worktree と自分の Pull request を、列のボードに並べる。working server の git と gh を使う。daemon の部分は wasm で、`wasm.api` のプラグインの API に対応した gasho-daemon が要る。カンバン用のプラグインを、ボードの横の欄で Claude と話しながら作れる。仕様は [kanban/README.md](kanban/README.md) |
| `ok/` | Claude が返答したあと、利用者が次に送りそうな指示を予測して（既定は 3 つ。数と長さは設定で決める）、最新の返答のカードの下端（プラグインの API 1.29 の Gasho で `ai-response-cards` が On のとき）か、入力欄のすぐ上（会話の末尾）にボタンで出す。押すと、その指示をセッションに送る。予測は、working server の daemon の部分（Rust の component、`daemon.wasm`）が、会話の終わりを gasho-daemon から受け取り、プラグインの設定のモデル（既定は Haiku）の Claude Code に、ツールなしで頼む。返答に答えて送った指示を working server のプラグインのフォルダーに記録し、次の予測で手本にする（同じフォルダーの記録を先に使う。設定で切れる）。Gasho から起動した Claude Code のセッションだけに出す。プラグインの API 2.2 に対応した gasho-daemon と Gasho サーバーが要る。仕様は [ok/README.md](ok/README.md) |
| `remote-control-shell/` | セッションのヘッダーの「シェル」から右にパネルを開き、セッションのフォルダーのターミナル（ログインシェル）を出す。vim や top、パスワードの入力、Tab の補完、Ctrl+C がふつうのターミナルと同じに動き、出力は Claude の会話には入らない。パネルを閉じてもシェルは動き続け、パネルの「終了」で終える。権限 `terminal` を使う。Rust で書いた daemon の部分（`daemon.wasm`）だけを持つ。プラグインの API 2.2 に対応した Gasho と gasho-daemon が要る。仕様は [remote-control-shell/README.md](remote-control-shell/README.md) |
| `session-list-rewind/` | サイドバーに、worktree の行の代わりに、リポジトリごとのカテゴリに分けたセッションを並べる。カテゴリは畳め、カテゴリもセッションもドラッグで並べ替えられる。セッション画面の上の行からは、セッションのタブと「＋」を外す。プラグインの API 1.7 に対応した Gasho が要る。プラグインの API 2 の hub の部分（Rust で書いた `hub.wasm`）も持つ。hub の部分の view を描ける画面では、一覧を `web.js` の代わりに hub の部分の木で出す。仕様は [session-list-rewind/README.md](session-list-rewind/README.md) |
| `vscode-dark-2026/` | Gasho の画面全体を、VS Code の既定の暗いテーマ Dark 2026（microsoft/vscode の `2026-dark.json`、MIT）の色にするテーマ。プラグインの API 1.6 に対応した Gasho が要る |
| `word-meaning/` | 会話の Claude の回答で語を選ぶと、選んだ範囲の下に「意味を調べる」を出し、押すと、その語の意味を前後の文に合わせて一言で出す。意味は、working server の Claude Code に、プラグインの設定のモデル（既定は Haiku）で、語と前後を合わせた 600 字（設定で変えられる）を渡して聞く。プラグインの API 1.21 に対応した Gasho と gasho-daemon が要る。プラグインの API 2 の wasm（Rust で書いた `daemon.wasm`・`app.wasm`）も持ち、gasho-daemon は `daemon.wasm` を動かす。wasm を動かせるアプリ（今は Gasho.GPUI の Gasho Canary）は `app.wasm` で、daemon の部分の view を描けるほかの画面は daemon の部分で、吹き出しを画面の木で出す。仕様は [word-meaning/README.md](word-meaning/README.md) |

## ジャンル

プラグインは、`gasho-plugin.json` の `genre` に、ジャンルの ID を1つ書く。使えるジャンルは `genres.json` に並べた、連携（`integration`）、作業の管理（`workflow`）、監視（`monitoring`）、見た目（`appearance`）、開発ツール（`devtools`）、テーマ（`theme`）、その他（`other`）である。それぞれにどんなプラグインが当てはまるかも、`genres.json` に書いた。いまのプラグインは、`git` と `github` と `github-implement` が連携、`kanban` と `github-review` が作業の管理、`session-list-rewind` が見た目、`remote-control-shell` が開発ツール、`kaimami` が監視、`ayu-dark` と `vscode-dark-2026` がテーマ、`ok` と `word-meaning` と `just-chat` と `conversession` がその他である。Gasho のプラグインの画面は、カードにジャンルの名前を出し、「GashoPlugins にあるもの」をジャンルごとに分けて、`genres.json` の順に並べる。

```json
{
  "id": "git",
  "name": "Git",
  "version": "1.0.0",
  "description": "リポジトリの開いている Issue と Pull request を読む",
  "genre": "integration",
  ...
}
```

Pull request と main への push のたびに、GitHub Actions が `scripts/check.ts` で確かめる。`genre` のないプラグインや、`genres.json` にないジャンルを書いたプラグインがあると、依存パッケージを入れる前に失敗し、Pull request のそのファイルにエラーを出す。ID がフォルダーの名前と違うもの、`package.json` の `workspaces` にないプラグインのフォルダー、Gasho サーバーが受け付けない `gasho-plugin.json`（name が 41 文字以上、api が 1.0 の形でない、無い権限の名前、`timeoutSeconds` が 120 を超える、web・daemon・theme のどれも無い、など。規則は `scripts/manifest.ts`）も、同じく失敗にする。web か daemon のあるプラグインは、`package.json` に `typecheck` の script が要る（無いと `npm run typecheck` がそのプラグインの型を確かめない）。手元では `npm run check` で確かめられる。

ジャンルを足すときや名前を変えるときは、`genres.json` を直す。プラグインの画面は、ジャンルの名前と並びをカタログ（`catalog.json` の `genres`）から読むので、Gasho は直さなくてよい。

## ビルドする

Node.js は 24.2 以上を使う（`.nvmrc`）。それより古いと `npm ci` が止まる。

SDK は、GitHub Packages の `@4rtofl/gasho-plugin-sdk` を `@gasho/plugin-sdk` の名前で入れて使う。GitHub Packages から入れるには、`read:packages` の権限のあるトークンを `~/.npmrc` に書いておく。書き方は、Gasho の [docs/daemon-setup.md](https://github.com/4rtofl/Gasho/blob/main/docs/daemon-setup.md) と同じ。

```bash
npm install
npm run build -w git          # git/dist/ に gasho-plugin.json、daemon.wasm、hub.wasm を書く
npm run dev -w kanban         # 保存するたびにビルドし直す
npm run samples -- <名前>     # TypeScript の daemon の部分の答えを、見本（<名前>/test/samples/）に録る
npm run check                 # どのプラグインも Gasho サーバーが受け付ける gasho-plugin.json で、genres.json のジャンルを書いているか
npm run typecheck
npm test                      # npm run test:node と npm run test:web を順に流す
npm run test:node             # .ts の処理のテスト（node --test）
npm run test:web              # 画面の部品のテスト（Vitest）
npx vitest run kanban         # 画面の部品のテストを、パスで絞って流す
npm run test:coverage         # npm run test:node と同じテストを流し、テストが通ったコードの割合をプラグインごとに出す
```

`npm run test:node` は `*/test/*.test.ts` を `node --test` で流し、`npm run test:web` は `*/test/*.test.tsx` を Vitest で流す。GitHub Actions は、`npm run test:coverage` と `npm run test:web` を別の step で流す。`.tsx` のテストは、画面の部品を happy-dom の上に描き、Testing Library で押したり文字を読んだりする。

`@gasho/plugin-sdk` の hooks と部品は、Gasho の画面が実行時に渡すので、テストの中には無い。Vitest は、`@gasho/plugin-sdk` の import を `test/sdk.tsx` に向ける（`vitest.config.ts`）。

- hooks は、テストが `set`（`useMachines`・`useNow`・`useSetting`・`useDaemonReady` などが返す値）・`respond`（`useRequest` がメソッドごとに返す値）・`answerCalls`（`useCall` の関数が返す値）で決めた値を返す。決めていない `useRequest` は読み込み中を返す。`useDaemonReady` の値は、working server の ID を受ける関数でも渡せる
- `respond` に関数を渡すときは、描くたびに同じオブジェクトを返す。描くたびに新しい `data` を返すと、`data` を effect の依存に持つ部品は描き直しを止めない
- 受けた引数は `sdk` のモック（`sdk.request`・`sdk.call`・`sdk.nav.openPanel` など）に残る。`callsOf`・`lastRequest` で、メソッドごとに取り出せる
- `Page`・`Panel`・`Tile` などの部品は、受け取った題と中身を描くだけにした。`Popover` は、trigger を押すと開き、開いているあいだだけ中身を描く。Gasho の見た目や、`Popover` の出る位置は確かめられない
- 決めた値と記録は、テストごとに `test/setup.ts` が消す
- SDK の版を上げて hooks や部品が増えたら、`test/sdk.tsx` にも足す。足りないと、`npm run typecheck`（`tsc -p test`）が足りない名前を出して落ちる

`npm run test:coverage`（`scripts/coverage.ts`）は、テストが通った行・分岐・関数の割合（カバレッジ）を、プラグインのフォルダーと `scripts/` ごとの表で出す。GitHub Actions では、`npm run test:node` の代わりに流し、表をジョブの Summary に出す。数字は目標にしないので、割合がいくつでも失敗にはしない。失敗にするのは、テストが落ちたときだけである。

- テストが読み込まない `.ts` も数える。Node がテストの読み込んだファイルを数えるのと同じく、空行とコメントの行もふくめたファイルのすべての行を、通っていない行として数える。型を消すとコードの行が残らないファイル（型だけのファイル）は数えない。
- テストが読み込まない `.ts` の分岐と関数は数えない。Node は、ファイルを読み込んで動かさないと、分岐と関数を数えられないためである。分岐と関数の割合は、テストが読み込んだファイルだけのものになる。
- 画面の `.tsx` は数えない。Node は JSX を読み込めないので、`node --test` からは測れない。
- `.d.ts` と、`test/` の中のファイルと `*.test.ts`、`vitest.config.ts` も数えない。

## Rust で書く（プラグインの API 2.x）

プラグインの API 2.x では、プラグインの部分を Rust で書き、WebAssembly の component（WASI 0.3、target `wasm32-wasip3`）にする。API は WIT で決め、`wit/` に置いた（package `gasho:plugin@2.2.0`。world は daemon の部分の `daemon-plugin`、hub の部分の `hub-plugin`、app の部分の `app-plugin`）。2.0 のあとに足したものには `@since(version = 2.2.0)` のように足したバージョンを書き、前からあるものは変えない（`scripts/test/component.test.ts` が見る）。`wit/deps/` は、world が include する WASI 0.3.0 の WIT（WebAssembly/WASI の v0.3.0 のタグ）である。設計と移し方は 4rtofl/Gasho.Epic#1174 にある。移すあいだは、1 つのプラグインが 1.x の部分（`web.js`・`daemon.js`）と 2.x の部分を両方持つ。いまは word-meaning の daemon の部分と app の部分、session-list-rewind の hub の部分を移した。

Rust と道具は、`rust-toolchain.toml` の版（1.100.1、target `wasm32-wasip3`）を rustup が入れる。component を確かめる wasm-tools は、別に入れる。

```bash
rustup toolchain install                       # rust-toolchain.toml の版と target
cargo install --locked wasm-tools@1.264.0
node scripts/wasm.ts cargo test                # SDK と、Rust で書いたプラグインの試験を world ごとに（手元の CPU で、偽の host の上で動かす）
npm run build -w word-meaning                  # dist/ に 1.x の部分と daemon.wasm・app.wasm を書く
npm run build -w session-list-rewind           # dist/ に web.js と hub.wasm を書く
```

### プラグインの crate

プラグインのフォルダーに `Cargo.toml` を置き、ルートの `Cargo.toml` の `members` に足す。crate は `sdk/` の `gasho-plugin` に path で依存し、part ごとに feature（`daemon`・`hub`・`app`）を持つ。SDK の feature は 1 度に 1 つの world なので、crate は part ごとに feature を 1 つだけ選んでビルドし、試す（`cargo test --workspace` は使わず、`node scripts/wasm.ts cargo test`）。版は `gasho-plugin.json` の `version` と同じにする（`scripts/check.ts` が確かめる）。`crate-type` は `["cdylib", "rlib"]`（cdylib が component、rlib が試験のため）。

```toml
[package]
name = "gasho-plugin-word-meaning"
version = "1.2.0"

[lib]
crate-type = ["cdylib", "rlib"]

[features]
default = ["daemon"]
daemon = ["gasho-plugin/daemon"]
app = ["gasho-plugin/app"]

[dependencies]
gasho-plugin = { path = "../sdk" }
```

`package.json` の `build` は、`gasho-plugin build && node ../scripts/wasm.ts build` にする。`web` も `daemon` も無いプラグイン（下の「画面を Rust に移す」）は、`node ../scripts/wasm.ts build` だけにする。`scripts/wasm.ts` は、`gasho-plugin.json` の `wasm` の part ごとに `cargo build --release --target wasm32-wasip3 --no-default-features --features <part>` で component を作って `dist/` に置き、world を確かめる（wasm-tools が無ければ、確かめずにそう言う）。

### gasho-plugin.json の `wasm`

2.x の部分は、`wasm` の欄にまとめる。1.x の部分（`web`・`daemon`）も持つあいだ、一番上の `api` は 1.x のままにする（2.x を知らない Gasho サーバー・gasho-daemon・画面は `wasm` を読まず、今と同じに動く）。一番上の `api` に `2.N` を書けるのは、`web` と `daemon` を持たないプラグインだけで、`wasm` があれば `wasm.api` と同じ値にする。一番上の `permissions`（`session.input`・`terminal` など）は、今と同じに書く。テーマだけのプラグインも書ける。

```json
"wasm": {
  "api": "2.2",
  "daemon": "daemon.wasm",
  "app": "app.wasm",
  "permissions": ["process"],
  "commands": ["claude"],
  "contributes": {
    "answerSelection": [{ "id": "meaning", "label": "意味を調べる", "icon": "book-open", "parts": ["app", "daemon"] }]
  }
}
```

- `api`：component を作った API の版（`2.N`）。host は、自分より新しい版の component を動かさない
- `daemon`・`hub`・`app`：component のファイル（`dist/` の中の `.wasm`）。どれも省ける
- `permissions`：2.x だけの権限。どれも daemon の部分だけが使う。1.x の権限は上の `permissions` に書く
  - `process`：`commands` に書いたコマンドを動かす
  - `github.read`・`github.write`（`api` が `2.1` 以上）：GitHub を読む・変える。`2.0` のプラグインは、書かなくても使えていた。`2.1` 以上で `gasho:plugin/github` を使うなら、どちらかを書く
  - `files.read`（`2.1` 以上）：git のリポジトリのファイルを読む
  - `session.read`（`2.1` 以上）：セッションの会話を読む
  - `session.ask`（`2.1` 以上）：セッションの写しに聞く
- `commands`：`process` で動かせるコマンドの名前。`process` が無いときは書けない。`gh` は書けない（GitHub は `github.read`・`github.write` で読み書きする）
- `contributes`：場所（`answerSelection`・`sessionPanel`・`page` など）ごとの view。`id` は a-z・0-9・- の 1〜64 字。`parts` は描く part を使う順に並べる（省くと、その場所の part。Gasho.Web は `app` を飛ばす）
- `contributes` の `sessionCategories`・`worktreeGroupings`・`sidebarBadges`：Gasho の一覧（サイドバーのセッション・worktree の一覧、サイドバーのバッジ）に hub の部分が足すもの。項目は 1 つで、`id` は場所の名前（`session-categories` など）。書いた場所だけ、画面が hub の部分の `ui.contributions` を求める。`sessionCategories` の `hideSessionTabs: true` は、1.x の同じ名前の値と同じく、一覧を出すあいだセッション画面の上のセッションのタブを隠す
- `contributes` に、`api` が `2.2` 以上のときだけ書けるもの：
  - 場所 `sessionHeader`（`id` は `session-header`。会話の上のヘッダーに足すボタン）と `worktreeTabs`（`worktree-tabs`。worktree のタブの行に足すタブ）。daemon の部分が `contributions` で返す
  - `sessionPanel` の `order`（ヘッダーのボタンの順。既定は 500）・`title`（ボタンの説明）・`when: "github"`（GitHub のリポジトリのセッションだけに出す）・`agents`（`["claude"]` のように書いたエージェントのセッションだけに出す）・`opens`（そのパネルが開いているあいだ、このボタンも押してある印にする、同じプラグインのパネルの `id`）
  - `page` の `layout: "full"`（余白と幅の限りなしで、画面の高さいっぱいに出す）
  - `homeTile` の `after`（このタイルのあとに置く、ホームのタイルの `id`）・`size`（`stat`・`small`・`medium`・`large`）・`tall`（縦に長い）
- `settings`：scope `hub` の設定（Gasho サーバーに 1 つ。hub の部分が `hub-host.settings` で読む）。形は上の `settings` と同じで、scope は `hub` だけ。上の `settings` には `hub` を書けない（1.x の Gasho サーバーが知らない scope で断るため）

`wasm` があれば、`web`・`daemon`・`theme` は無くてよい。`methods` は、`daemon`・`wasm.daemon`・`wasm.hub` のどれかがあれば書ける。

規則は `scripts/manifest.ts` にある。`catalog.json` の項目には、`wasm` の `api`・`permissions`・`commands` を写す（画面が、入れる前に `process` と `commands` を出すため）。

### `github` と `process` で動かせるもの

gasho-daemon は、一覧にあるものだけを通す。ほかは gh もコマンドも起動せず、どの引数がなぜだめかを書いた誤り（`exec-error`）を返す。オプションごとの一覧は Gasho.Daemon の [docs/wasm-plugins.md](https://github.com/4rtofl/Gasho.Daemon/blob/main/docs/wasm-plugins.md) にある。足りないものがあるときは、その一覧と試験に足す。

- `github.read`：`issue list|view`、`pr list|view|checks`、`run list|view`、`workflow list`、`label list`、`repo list`、`api`（GET と、query だけの `graphql`。`graphql` のほかで `-f`・`-F` を付けると POST になるので使えない）
- `github.write`：`issue close|reopen|edit|lock|unlock|pin|unpin|transfer|comment`、`pr close|reopen|edit|lock|unlock|comment|merge|ready|update-branch`、`run rerun`、`api`（`--method` を付けたものと、`graphql` の query・mutation）
- 行き先は github.com だけ。`--repo OWNER/REPO` を必ず付け（`repo list` と `api` のほか）、Issue・Pull request・実行は番号で指す（URL とブランチの名前は使えない）。`api` には path を渡し、`{owner}` などの置き換えは使わない
- `api` の path は決まったものだけ。`github.read` は `user`・`rate_limit`・`user/packages`・`orgs|users/<名前>/packages` と、`repos/OWNER/REPO/` の `assignees`・`branches`・`commits`・`compare`・`issues`・`labels`・`milestones`・`pulls`・`actions/runs|jobs|workflows`（`user`・`rate_limit` のほかは、その下を含む）。`github.write` は `repos/OWNER/REPO/` の `issues`・`labels`・`milestones`・`pulls` とその下
- `graphql` の文書には、`"""` の文字列を書けない（値は `-f` の変数で渡す）。`github.read` の文書には、コメントや文字列の中にも `mutation`・`subscription` の語を書けない。`tempCloneToken`・`recoveryCodes` は、どちらでも使えない
- `github.write` の `repo` は、`--repo` か `api` の path のリポジトリと同じにする
- 長い本文は、`github.write` の `--body-file=<ファイル>` か `-F <名前>=@<ファイル>` で渡せる。`host.data-dir` の中の普通のファイル（1 MiB まで）だけを、絶対パスで受ける。1.x の `os.tmpdir()` のファイルは使えない。`github.read` は、ファイルも標準入力も受けない
- `--web`・`--template`・`--input`・`--hostname`・`--jq` の中の `env` と、別名・拡張・`gh auth token` は使えない
- `process` のプログラムは、gasho-daemon の `PATH` の絶対パスのフォルダーから探す（`cwd` からは探さない。コマンドに渡る `PATH` も、絶対パスのフォルダーだけ）。claude・codex などと gh は、gasho-daemon が使うもの（`GASHO_CLAUDE_BIN` など）
- `process` の `env` に渡せるのは、`GIT_OPTIONAL_LOCKS`・`LC_ALL`・`LANG`・`NO_COLOR` だけ
- `process` の `cwd` は、data-dir とその中（省くと data-dir）、`host.folders` のフォルダーとその中、セッションのフォルダー。`..` と symlink を解いた先で確かめる

### SDK（`sdk/`、crate `gasho-plugin`）

- `bindings`：`wit/` の bindings（wit-bindgen）。1 度のビルドで world を 1 つだけ選ぶ（feature `daemon`・`hub`・`app`）。`cargo test --workspace` は、Cargo が crate ごとの feature をまとめ、world が 2 つ選ばれて落ちる。試験・clippy・ビルドは、world ごとに分けて流す `node scripts/wasm.ts cargo <test|clippy|build>` で流す
- `tree`：view の木を組む builder（部品の一覧は下の「画面の部品」）。`render` が返した node が根になり、根と見出しが持たない node は外れる
- `view`：view の trait（`new`・`update`・`render`・`handle`）。`render` は待たずに今の木を返す。時間のかかる仕事は `gasho_plugin::spawn` に渡して戻り、終わったら `gasho_plugin::invalidate` で描き直しを頼む。`spawn` はどこから呼んでもよい（`new`・`update`・`render`・`changed`・`init` も）。渡した仕事は、部分が止まるときに終わる。そのあとの画面への頼み（知らせ・ページの移動など）は、`gasho_plugin::screen_of(instance)` の画面にする（どの画面も view を出していなければ `None`）
  - view が出ているあいだに、引数（`params`）・セッション・設定・画面の幅・見えているか・下書きが変わると、`new` で受けた `Context` の中身が新しくなり、`update` が呼ばれてから `render` が呼ばれる。`render` のたびに `context.get()` を読む view は、`update` を書かなくてよい。読み直すものがある view だけが書く
- `reads`：画面が読むものの入れ物。同じものを見る画面がいくつあっても 1 回だけ読む（使い方は下の「画面を Rust に移す」）
- 待てない関数（`init`・`changed`・`contributions` と、view の `new`・`update`・`render`）の中では、ファイルを読まない・書かない（`std::fs` も `gasho_plugin::files` も）。「wasm trap: cannot block a synchronous task before returning」で、部分が丸ごと止まる。待てる関数（`run`・`call`・`handle`・`contribution_event`・`session_stopped`・`stop`）か、`gasho_plugin::spawn` に渡した仕事の中で読み、値を持っておいて描く。偽の host では、view の 3 つの関数の中で `files` を使うと試験が落ちる（`std::fs` と、ほかの 3 つの関数では落ちない）
- `daemon`：daemon の部分の host と、`DaemonPlugin` を export する `daemon_plugin!`。`host`・`github`、コマンドを動かす `process`（終わるまで待つ `run`、話しながら動かす `spawn`、止めたときもそれまでの出力を返す `collect`）、セッションを読んで動かす `sessions`、worktree の `worktrees`、自分の hub の部分を呼ぶ `hub`
  - 2.1 で足したもの：GitHub に付けた画像を読む `github::read_attachment`、git のリポジトリのファイルを読む `files`（`stat`・`read_folder`・`read_text`・`real_path`。data-dir のファイルは、下の crate の根の `files`）、会話の終わりを読む `sessions::messages`、セッションの写しに 1 回聞く `sessions::ask_copy`（聞けるかは `can_ask_copy`。答えの前に `Asked` を捨てると、写しも止まる）、GitHub に貼った画像を画面に渡す `data:` の URL にする `images::copies`（`read_attachment` を使う）
  - 2.2 で足したもの：操作の記録に、コマンドの代わりに出す文を付けて GitHub を変える `github::write_noted`、GitHub の画像を view に出すための `github::attachment_src`（`Attachment` の `src`）、うまくいかなかったことも返す `sessions::start`、使っていない worktree だけを消す `worktrees::remove_unused`
- `hub`：hub の部分の host（`host`。設定は scope `hub` で、`host::set_setting` で変えられる）と、`HubPlugin` を export する `hub_plugin!`。コマンドも gh も無い。hub の部分の `daemons::sessions` は最後に使った順で、`daemons::worktrees` はセッションのものと、登録したリポジトリのほかの worktree（gasho-hub が約束する）
- `app`：app の部分の host（`host`）と、`AppPlugin` を export する `app_plugin!`。app の部分はコマンドを動かさず、仕事は daemon の部分のメソッドを `daemons::call` で呼ぶ
- `shared`：Gasho サーバーがプラグインごとに持つ値（`get`・`set` など）。hub の部分、どの working server の daemon の部分、app の部分からも、同じ値が見える
- `daemons`：hub と app の部分から見た working server（`all`・`sessions`・`worktrees`）と、その daemon の部分のメソッドを呼ぶ `call`・`call_with`（操作の記録に出す文と、待つ時間を付ける）。`all` は、入っているエージェントとそのモデルも言う
- `gh`・`git`：gh と git の答えの読み方。gh の失敗の種類（`gh::failure`。見分けるものは `Tell` で選び、文は `Failure::message` か、違う所だけ呼ぶ側で足す）、JSON の項目、番号と `owner/name` の確かめ、長い文の切り詰め、コメント・レビュー・チェック、worktree の一覧、レビュー用の worktree の名前（`review-<リポジトリ>-<番号>`）。daemon の部分では、`git::run` が git を動かす。TypeScript と同じ答えになることを、録った表（`sdk/tests/fixtures/github.json`）で確かめる
- `gh::parts`：GitHub のものを見せる部品。状態（`issue`・`pull`・`decision`・`review`・`check`）、ラベル（`labels`）、コメントとレビューの 1 件（`Post`）、チェックの一覧（`checks`・`check_counts`）。言葉と図は、どのプラグインでも同じにする
- `js`：JavaScript の `trim`・`Number`・`Date.parse`・`localeCompare` の写し
- `time`：今の時刻（`now`）・`sleep`・時間の上限（`with_timeout`）
- `tasks`：いくつかを同時に動かす `map_concurrent`（同時に動かす数を決める）、外から止める `Stop`、動いているあいだ持ち続ける値の `part_static!`。もっと細かく待つときは、crate `futures-util` を `gasho_plugin::futures` で使える
- `files`：data-dir のファイル。`write_json` は、途中で止まっても前の中身を残し、TypeScript の部分と同じ形（字下げ 2 と改行）で書く。`read_json` は、片方だけのサロゲートを U+FFFD にして読み、それでも読めないファイルは別の名前（`<名前>.broken-<時刻>`）に移してログに書く
- `text`：JavaScript と同じ数え方（UTF-16）の長さと、切り詰め（`js_len`・`js_head`・`js_tail`）
- 呼び出しのあいだで持つ値は、`thread_local!` ではなく `part_static!` で置く。wasm32-wasip3 では、export の呼び出し（`run`・メソッド・`render`）ごとに `thread_local!` の値が別になる。手元の `cargo test` ではこの違いが出ない
- 待っているものや `Child` は、async の関数の中で捨てる。`init`・`changed`・`render`・`contributions` の中で捨てると、host がその部分を止める。そこからは `Stop` で伝える
- async の import（`process::run`・`daemons::call` など）は、`.await`（wit-bindgen の async）で待ち、`block_on` で待たない。host は、プラグインが host の中に 1 秒以上いるあいだを「待っている」と見る。`block_on` で回すと、そのあいだも走っている扱いになり、時間の上限で止められる（`testing::block_on` は偽の host の試験のためだけのもの）
- `samples`：TypeScript の daemon の部分から録った見本との突き合わせ（下の「daemon の部分を Rust に移す」）
- `testing`：試験の偽の host。`FakeHost::new()` を作ると、そのスレッドの host の関数がそれに答え、動かしたコマンド・描き直しの頼み・一覧の読み直しの頼み（`refreshes`）・画面への頼みを残す。`daemons` の答えは `working_servers`・`sessions`・`worktrees` で決め、`daemons::call` には `on_daemon_call` で答えて、呼ばれたものを `daemon_calls` で読む。`spawn` した仕事は `run_tasks` で動かし、残っている数を `pending_tasks` で見る。`stop` は、部分が止まるときと同じに、残った仕事を終わらせる。時計は試験が進める（`advance`）。時計を待つものは `start` で始めるか、`run_until` で終わりまで動かす。`process::spawn` には `on_spawn` で台本を渡し、プロセスは起動しない。2.1 のものには、`on_read_attachment`・`on_messages`・`on_ask_copy` で答え、リポジトリのファイルは `repository`・`repository_file` などで置く（本物のフォルダーには書かない）。本物の git で作った一時フォルダーは、`repositories_on_disk` に渡すと、その下を本物のファイルから同じ決まりで読む。写しを捨てて止めたかは、`copies` の `is_stopped` で分かる。木は `tree::to_json`（Gasho の protocol と同じ jco の形の JSON）で比べられる
  - view は `FakeHost::view` で出す。`change` で引数や設定を変えると、本物と同じに `update` が呼ばれ、`handle` で操作を渡し、その画面に頼んだことを `screen_actions` で読む（`screen_of` で頼んだものも入る。`handle` で頼んだものは、終わったときに入り、`Err` を返すと入らない）。一覧の操作（`contribution_event`）は `FakeHost::contribution_event` で動かす。捨てると、画面が閉じたことになる
  - 偽の host があるときの `render` は、アプリがそのとおりに描けない木で落ちる：10,000 個を超える node、64 段を超える入れ子、どのアプリにもあるとは限らない図の名前、`menu` でも `popover` でもない `card`・`row` のメニュー、`key` の無い下書きの欄（`keep_draft`）とボードのカード、同じ部品の子どうしで同じ `key`、木の中で同じ `key` の下書きの欄、幅が 0 の画像・列・`split`

```rust
impl View for Meaning {
    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let text = t.text(&self.answer).selectable();
        let retry = t.button("もう一度調べる", "retry").icon("refresh-cw").ghost();
        let copy = t.button("コピー", "copy").icon("copy").ghost();
        let buttons = t.row([retry, copy]);
        t.column([text, buttons])
    }
}
```

#### 画面の部品（API 2.2、WIT の `parts-2`）

| 種類 | `Tree` の関数 |
|---|---|
| 木の全体 | `header`（ページとパネルの見出し。`back`・`actions`）、`fill`（場所の高さいっぱいに出す）、`nothing`（今は出すものが無い） |
| 置き方 | `column`・`row`・`split`・`scroll`・`section`・`card`・`divider` |
| 見せるもの | `text`・`markdown`・`code`・`diff`・`image`・`badge`・`icon`・`time`・`progress`・`spinner`・`empty`・`callout` |
| 押すもの | `button`・`link`・`link_to`・`menu`・`popover`・`dialog` |
| 選ぶもの | `picker`・`select`・`checkbox`・`tabs`・`disclosure` |
| 打つもの | `form`・`field` |
| 一覧 | `rows`・`item`・`table`・`board` |
| Gasho のもの | `terminal`・`transcript`・`message_input`・`group`・`session_item`・`worktree_item`・`worktree_tab` |

省ける項目は、返ってきた node に続けて書く（`t.button("消す", "remove").icon("trash-2").danger().confirm("消しますか")`）。条件のあるものは `when`・`when_some` で書く。部品に無い項目を書くと panic するので、試験で分かる。`row` は子の中央を、`column` は子の始めをそろえる（`align` で変える）。`column` の中でも、`section`・`card`・`rows`・`field` など場所になる部品は、いつも列の幅いっぱいに出る。図の名前は `tree::ICONS` にある。

2.1 までの SDK との違い：

- view は部品の 2 つめの組（`parts-2`）だけで書く。2.1 までの component は、作り直さなくても今までどおり動く
- 押すもの（`button`・`menu` の項目・`card`・`item` など）には、操作の名前のほか、行き先（`Target::page("issue").param("number", "17")` など）と写す文（`Press::Copy`）を渡せる。この 2 つは、`handle` を通らずに画面がする
- `form` は `submits`（`Submit` の並び）を、`menu` は `MenuItem` の並び（見出しや線も入れるなら `MenuEntry`）を受ける。`callout` の文は空でもよく、`empty` のボタンは `actions` で並べる
- `View::new` が受けるのは、`ViewContext` ではなく `Context`。中身は `context.get()` で読む
- `group`（サイドバーの一覧の見出し）には、題の後ろの薄い字（`subtitle`）、ポインターを乗せたときの説明（`tooltip`）、見出しの「＋」がセッションを起動する worktree（`launch`）を付けられる

##### 部品の見本（`sdk/gallery/`）

部品をすべて並べたプラグインで、画面の作り（Gasho.Web・Gasho.GPUI）を確かめるのに使う。部品の種類ごとに画面を分け、押す・選ぶ・打つ・動かすと、届いた操作の中身をその画面に JSON で出す。画面への頼み（`Screen`）も、ボタンで 1 つずつ試せる。書き方の例にもなる（`sdk/gallery/src/kinds/`）。

リリースもカタログへの登録もしない（`package.json` の `workspaces` のうち、ほかのフォルダーの中にあるプラグインは、確かめてビルドするだけで公開しない）。使うときは、開発中のプラグインとして Gasho サーバーにつなぐ。プラグインの API 2.2 に対応した Gasho サーバー・gasho-daemon・画面が要る。

```bash
npm run build -w sdk/gallery                      # sdk/gallery/dist/ に daemon.wasm と hub.wasm を書く
gasho-hub plugin add --link sdk/gallery/dist      # Gasho サーバーを動かすマシンで、最初に 1 回。直したらビルドし直すだけでよい
gasho-hub plugin remove gallery                   # 外す
```

出る場所：

- ページ「部品の見本」と、その横のパネル、画面いっぱいのページ、ホームのタイル 2 つ（hub の部分）
- セッションのヘッダーのボタン「見本」と、それが開くパネル。worktree のタブと、その画面（daemon の部分）
- サイドバーのセッションと worktree の一覧の分け方（いま・あとで・済んだもの）。別の見出しへ動かすと、届いた操作が「Gasho のもの」の画面に出る。つないでいるあいだは、サイドバーの一覧がこの分け方になる
- `sidebar-badges` は、いま描くアプリが無いので、見本に入れていない

「画面への頼み」と「Gasho のもの」には、選んだセッションに本当に文を送る・ターミナルを終えるものがある。頼む前に、どのセッションかを出して確かめる。

コマンドと話し、結果をファイルに残す：

```rust
async fn list_models() -> Result<(), PluginError> {
    let failed = |message: String| PluginError::user(message);
    let mut child = process::spawn("codex", ["app-server"], SpawnOptions::default()).map_err(|e| failed(e.message))?;
    let _ = child.write("{\"id\":1,\"method\":\"model/list\"}\n").await; // 終わっていれば、次の行も無い
    let line = with_timeout(Duration::from_secs(20), child.next_line()).await;
    child.kill();
    let Ok(Ok(Some(line))) = line else {
        return Err(failed("codex が答えませんでした。".into()));
    };
    files::write_json(format!("{}/models.json", host::data_dir()), &line).map_err(|e| failed(e.to_string()))
}
```

その試験（プロセスは起動せず、時間も実際には待たない）：

```rust
let host = FakeHost::new();
host.on_spawn(|_call, child| {
    Ok(Box::pin(async move {
        while let Some(_request) = child.read_line().await {
            sleep(Duration::from_secs(1)).await;
            child.println("{\"id\":1,\"result\":[]}").await;
        }
        0 // 終了コード
    }))
});
host.run_until(list_models()).unwrap();
assert!(host.children()[0].is_killed());
```

### daemon の部分を Rust に移す

1.x の daemon の部分（`src/daemon/index.ts`、TypeScript）を Rust に書き直すときは、書き直す前の答えを「見本」に録り、Rust の答えと 1 つずつ突き合わせる（4rtofl/Gasho.Epic#1671）。

- Rust は、TypeScript と同じ `<プラグイン>/src/daemon/` に置く。crate の根は `src/daemon/lib.rs`（`Cargo.toml` の `[lib]` に `path = "src/daemon/lib.rs"`）、feature は `daemon` だけ、試験は `<プラグイン>/test/*.rs`
- これから移すプラグインには、メソッドのまだ無い crate を置いてある。`gasho-plugin.json` に `wasm` が無いあいだも、`node scripts/wasm.ts cargo` は crate の feature（`daemon`）で clippy・試験・ビルドを流す。`npm run build` は component を作らず、`daemon.wasm` は公開されない

1 つのプラグインを移す PR では、次の順に進める。

1. 場面を `<プラグイン>/test/scenes.ts` に書き、`npm run samples -- <プラグイン>` で見本を録る。今の試験の場面をすべて入れ、見本だけを先のコミットに入れる
2. Rust を書き、見本との突き合わせを通す
3. TypeScript の daemon の部分と、その試験、`test/scenes.ts` を消す。見本（`test/samples/*.json`）は残す。`src/daemon/index.ts` は、古い gasho-daemon に答えるだけのものに替える（下）
4. `gasho-plugin.json` に `wasm` を足して `version` を上げ、`Cargo.toml` の `version` を同じにし、`package.json` の `build` を `gasho-plugin build && node ../scripts/wasm.ts build` にする

#### 見本を録る（`test/samples.ts`）

場面（`Scene`）は、動かし始めたばかりの daemon の部分への、ひと続きの呼び出しである。前の呼び出しが書いたファイルと、覚えている値は、次の呼び出しに残る。

```ts
// just-chat/test/scenes.ts
import type { Scene } from "../../test/samples.ts";

export default [
  {
    name: "create-rename-remove", // test/samples/create-rename-remove.json になる
    now: Date.UTC(2026, 11, 24),
    files: { "chats.json": { chats: [] } }, // data-dir の始めの中身。文字列はそのまま、値は JSON にして書く
    calls: [
      { method: "create", params: { agent: "claude" } },
      { method: "rename", params: (answers) => ({ id: (answers[0] as { id: string }).id, title: "買い物" }), now: Date.UTC(2026, 11, 25) },
      { method: "remove", params: (answers) => ({ id: (answers[0] as { id: string }).id }) },
    ],
  },
] satisfies Scene[];
```

```bash
npm run samples -- just-chat            # just-chat/test/samples/ に書く
npm run samples -- --check just-chat    # 書かずに、今の答えと違う見本を言う
```

- 場面には、セッション（`session`）・設定（`settings`）・フォルダー（`folders`）・時刻（`now`）・コマンドへの答え（`run`。失敗は `test/daemon.ts` の `execError`）を書ける。`session`・`settings`・`folders`・`run` は、呼び出しごとにも書け、その呼び出しだけに効く。呼び出しの `now` は、そこから先の時刻になる。`run` が答えを持たないコマンドが動くと、録るのを止める
- 時刻は止まっている。コマンドに時間がかかったことにするときは、答えに `tookMs` を付けると、その分だけ進む。同時に動くコマンドのうち 1 つだけに付ける
- `crypto.randomUUID` は `00000000-0000-4000-8000-000000000001` から順に答える。data-dir のパスは `<data-dir>` と書く（場面の中でも使える）。ほかの一時フォルダーは、`replace` で名前を決める
- セッションの会話を読むプラグインは、呼び出しに `messages`（`{ id?, role, text }[]`）を書く。Rust の `sessions::messages` が、その呼び出しのセッションの会話として返す。TypeScript が読む会話の記録（jsonl）は、場面が `params` の関数の中で書く
- `start`（Rust の `init`）が要るプラグインは、はじめの呼び出しを `{ start: true }` にする。答えたあとに動くコマンドも、その呼び出しのものとして録る
- 録った見本は、呼び出しごとに、メソッド・引数・動いたコマンドとその答え・結果（`answer` は答え、`error` は利用者に見せる `PluginError` の文、`failed` はそれ以外の誤り）・変わったファイルを持つ。TypeScript を消したあとも、これだけで突き合わせられる
- 同じ場面を録り直しても、ファイルは変わらない。`test/scenes.ts` があるあいだは、`npm run test:node` が録り直して、今の見本と同じことを確かめる

#### 突き合わせる（`gasho_plugin::samples`）

```rust
// just-chat/test/daemon.rs（Cargo.toml に [[test]] name = "daemon"、path = "test/daemon.rs"）
#[test]
fn it_answers_as_the_typescript_did() {
    Samples::read(concat!(env!("CARGO_MANIFEST_DIR"), "/test/samples")).check::<JustChat>();
}
```

違いは、`create-rename-remove.json, call 2 (rename): answer.title: the sample has "買い物", the Rust "買物"` のように、見本・呼び出し・項目ごとに 1 行で出る。

- JSON は値で比べる。項目の順番は見ず、`1` と `1.0` は同じ、無い項目と `null` は違うものとする。ファイルも、JSON なら値で比べる（字下げは見ない）
- 1 つの呼び出しの中のコマンドは、順番を見ない。同じコマンドを 2 度動かすときは、録った順に答える
- コマンドは、引数と、次の指定も比べる。`ctx.exec` がいつも付ける `NO_COLOR=1` は見本に無いので、Rust が `env` で渡しても違いにしない
- 半分だけのサロゲートを含む JSON のファイルは、その半分を U+FFFD に替えて比べる

| 見本（TypeScript） | Rust |
|---|---|
| `via: "exec"`（`ctx.exec`） | `process::run` |
| `via: "github.read"`・`"github.write"`（`ctx.github`） | `github::read`・`github::write` |
| `maxAgeSeconds` | `max_age_seconds` |
| `timeoutMs` | `timeout_ms` |
| `maxBuffer` | `max_output` |
| `cwd`・`env`・`repo` | 同じ名前 |
| 答えの `exitCode` | `ExecError` の `exit_code` |
| 答えの `notFound`（`code` が `"ENOENT"`） | `not_found` |
| 答えの `timedOut`・`tooLarge`（`killed`） | `killed`。どちらかは `message` で分かる |

- `ExecError` の `message` は、gasho-daemon が component に渡すものにする。`github` は TypeScript が受けたのと同じ文、`process` は別の文になる。`process` が時間切れのときは、`stdout` も `stderr` も空になる
- 利用者に見せる誤りは `PluginError::user`、それ以外は `PluginError::internal` で返す。`internal` の文は比べない
- 時刻は `gasho_plugin::time::now`、UUID は `gasho_plugin::random_uuid` で取る。偽の host が、見本と同じ値を答える
- 覚えておく値は `gasho_plugin::part_static!`（4rtofl/Gasho.Plugins#442）に置く。`thread_local!` は、component では呼び出しごとに別の値になり、次の呼び出しに残らない。`cargo test` では残るので、この間違いは見本との突き合わせでも見つからない
- 見本ごとに別のスレッドで動かすので、`part_static!` の値は見本ごとに始めに戻る。`static` に直に置いた値は、見本の間で残る
- TypeScript が data-dir の外のファイルを直に読んでいた所を git などに替えたときは、`Samples::allow` で、見本に無いコマンドに答える。答えたものは、違いに数えない

### 画面を Rust に移す

1.x の画面の部分（`src/web/`、React）を、view（`render` が返す木）に書き直す。移し終えたプラグインは `web` も `daemon` も持たず、`dist/` に JavaScript が無い（4rtofl/Gasho.Epic#1677）。セッションのパネルと worktree の画面は daemon の部分が、ページとホームのタイルは daemon か hub の部分が描く。working server をまたいで見せるものは、hub の部分が描く。

#### ファイルの置き方

| 場所 | 中身 |
|---|---|
| `src/lib.rs` | crate の根。`#[cfg(feature = "daemon")] mod daemon;` のように、feature で部分を分ける |
| `src/*.rs` | 両方の部分が使うもの（GitHub の問い合わせ、判断、文） |
| `src/daemon/**` | daemon の部分。view もここに置く |
| `src/hub/**` | hub の部分 |

`.ael/system.k` には、どのファイルにも持ち主を 1 つだけ書く。`src/daemon/**` は `daemon_side` が、`src/hub/**` は `hub_side` が、もう持つ。`src/*.rs` を置くプラグインは、`shared_rust` の `owns` に 1 行足す（`*/src/*.rs` は `sdk/src/*.rs` にも当たるので使わない。当たるファイルの無い glob は `bind/broken-anchor` で落ちるので、ファイルを置く PR で足す）。

```python
        impl.glob("kanban/src/*.rs", purpose = "kanban の daemon.wasm と hub.wasm の両方に入る Rust のファイル。")
```

消した `src/web/` の glob は外す。`ael diff` は、これを breaking と数えて `ael` の job を赤にする（消えたファイルの glob は、残しても落ちる）。`ael check` の step が通っていれば、そのわけを PR に書いて、赤のままでよい。

部分が 1 つだけのプラグインは、いまの `src/daemon/lib.rs` のままでよい。hub の部分を足すときに、`Cargo.toml` の `[lib]` を `path = "src/lib.rs"` にし、feature `hub` を足す。

#### 読むもの（`gasho_plugin::reads`）

`render` は待てないので、読むものは `Reads` に置き、view は見たいキーを `watch` で言う。

```rust
part_static! {
    static ITEMS: Reads<(String, u32), Item> = Reads::new(read_item)
        .stale_after(Duration::from_secs(30))   // view が来たとき、これより古ければ読む
        .every(|_, item| item.is_some_and(|i| i.running).then_some(Duration::from_secs(15)));
}

impl View for ItemView {
    fn new(instance: String, context: Context) -> Self {
        let item = ITEMS.with(|r| r.watch(&instance, &context, key_of(&context.get())));
        Self { context, item }
    }

    fn update(&self, _before: &ViewContext) {
        self.item.update(&self.context, key_of(&self.context.get()));
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let item = self.item.latest();
        let mut parts = vec![item.reload_button(t, "reload")];
        parts.extend(item.status(t));           // 読んでいる途中か、読めなかったわけ
        parts.extend(item.value.as_deref().map(|i| t.text(&i.title)));
        t.column(parts)
    }
    // …
}
```

- 同じキーは、見る view がいくつあっても 1 回だけ読む。中身が変わったら、そのキーを見る view だけを描き直す
- 読み直しに失敗しても、前の中身は残る。`Latest` が、わけ（`error`）と最後に読めた時刻（`at`）を持つ
- 間隔の読み直し（`every`）は、見えている view があるあいだだけ動く。また見えたときに間隔より古ければ、すぐ読む。見る view が無くなると、途中の読みもやめる
- 書いたあとは、`handle` の中で `read_again().await`（待つ）か `reload()`（待たない）で読み直す。先に見せるなら `edit` で手元の中身を変える。ほかのキーが古くなったときは `outdate` を呼ぶ。これらの読み直しでは、読む関数の `fresh` が `true` になる。gh の覚えている答えを使わずに読む（`max_age_seconds` を 0 にする）
- 見る view が無くなった中身は、最後に見た 32 個だけ残す（`keep` で変える）
- 読む関数は途中でやめることがある。書くものは `handle` の中で待つ

#### 変える操作の相手

消す・送る・閉じるなど、何かを変える操作の相手は、木に書いた `action`（か `key`）から取る。`handle` の中で `context` から取らない。view は引数やセッションが替わっても同じもののまま続くので、前の木で押した操作が、`update` のあとに届くことがある。確認のダイアログも、同じ操作のボタンが木にあるあいだは残る。

```rust
t.button("削除", format!("remove {}", item.number))   // フォームの送信とメニューの項目も同じ

// handle の中
if let Some(number) = event.action.strip_prefix("remove ").and_then(|n| n.parse().ok()) {
    remove(number).await?;
}
```

#### 失敗の返し方

- 失敗は `Err` で返す。`Ok` は「受け取った」という意味で、アプリは書きかけの文（`keep_draft`）を消し、選んだ値をそのままにする。失敗を `notify` だけで知らせて `Ok` で返すと、打った文が無くなる
- `Err` のわけは、アプリが、押した部品のそばに出す。部品がもう無ければ、知らせに出す
- `handle` と `contribution_event` が `screen` に頼んだことは、`Ok` で終わったときにまとめてアプリに届く。`Err` を返すと、host が捨てる（偽の host も同じ）

#### 狭い所での見せ方

`app.narrow` は、アプリのウィンドウが狭いかどうかである。`split` が横に並ぶかは、置かれた所の幅で決まる。`main-only`・`side-only` で片方だけを見せるときは、`narrow` が `false` なら `main-width` を小さくして、いつも並ぶようにする。そうしないと、戻るボタンも一覧も無い幅ができる。

#### いまのブランチ

`session.branch` は、会話の記録にあるブランチである。セッションのフォルダーがいまいるブランチは、`daemon::worktrees::all` の、そのセッションを持つ worktree の `branch` で見る。

#### GitHub の部品（`gasho_plugin::gh::parts`）

```rust
let row = t.item(&pr.title).icon(parts::pull(pr.state, pr.is_draft).icon()).meta(parts::labels(t, &pr.labels));
let posts = comments.iter().map(|c| parts::Post::comment(c).images(&images).draw(t));
let checks = t.disclosure("チェック", [parts::checks(t, &checks)]).trailing(parts::check_counts(t, &checks));
```

チェックの一覧は、名前ごとに最後の実行だけを、落ちたもの・動いているものから順に出す。名前は「workflow / 名前」で分ける。GraphQL で読むときは、`checkSuite { workflowRun { workflow { name } } }` も問い合わせる（無いと、別の workflow の同じ名前の job が 1 つにまとまる）。「マージしてよいか」のような判断は、部品ではなくプラグインに書く。

#### 切り替える PR ですること

1. `gasho-plugin.json`：`web` と `daemon` を消し、`wasm.api` を `2.2` にして、`wasm.contributes` に場所を書く。画面を移し終えたら、一番上の `api` も `2.2` にする。just-chat だけは `1.30` のまま（いま配っている Gasho.GPUI の組み込みの Just Chat のため）。場所の `id` と引数の名前は変えない（今のリンクがそのまま開く）。`version` を上げ、`Cargo.toml` も同じにする
2. `package.json`：`build` を `node ../scripts/wasm.ts build` だけにする
3. `src/web/`、`src/daemon/index.ts`、`.test.tsx`、`tsconfig.json` など、要らなくなったものを消す

`npm run build` は、`dist/` を作り直して、`gasho-plugin.json` と component を書く。`npm run check` と、公開の前の確かめ（`release.ts`）は、JavaScript の無いプラグインも同じに見る。

#### 古い gasho-daemon のための `daemon.js`

wasm の部分を動かすのは、`wasm.api` のプラグインの API に対応した gasho-daemon と Gasho サーバーである。`2.1` に対応するのは、Gasho サーバーは 1.128.0 以上、gasho-daemon は 1.128.3 以上である。`2.2` に対応するものは、どちらもまだ出ていない。それより前では `daemon.js` が動くので、移したプラグインの `src/daemon/index.ts` は、どのメソッドにも更新を促す誤りを返すものにする。元は `old-daemon/src/daemon/index.ts` にある。

```ts
import manifest from "../../gasho-plugin.json" with { type: "json" };
import { updateNeeded } from "../../../old-daemon/src/daemon/index.ts";

export default updateNeeded(manifest);
```

公開するときは、`release.ts` が、tgz に入れる component ごとに、component であること・world が part のもの（`daemon-plugin@2.N` など。N は `wasm.api` 以下）・import が world の中だけ・使うものの権限が `wasm.permissions` にある（`wasm.api` が `2.1` 以上のとき）・大きさ（16 MiB まで）を wasm-tools で確かめる。

## 公開する

プラグインを直したら、`gasho-plugin.json` の `version` を上げて main にマージする。main にマージしただけでは公開しない。そのマージを取り込んだ Gasho.Epic の PR がマージされ、Gasho.Epic の main の submodule `Gasho.Plugins` が指すコミット（gitlink）が進むと、公開する。

GitHub Actions（`.github/workflows/release.yml`）は、main で起動されたとき（`workflow_dispatch`。Gasho.Epic の `infra/release-trigger` の Worker が 15 分ごとに起動する）に、gitlink を読み、そのコミットを checkout して、`gasho-plugin.json` の確認（ジャンルなど）、型チェック、テスト、ビルドをしてから、版の上がったプラグインを公開する。リリースのタグは gitlink のコミットに付け、main には何も push しない。gitlink が読めなければ、失敗にして何も公開しない。

- gitlink は `node scripts/release.ts gitlink` で読む。読み先は環境変数 `GASHO_GITLINK_URL` で変えられる。既定は `https://api.github.com/repos/4rtofl/Gasho.Epic/contents/Gasho.Plugins`（返る JSON の `.sha`）。`file:` の URL なら、中身が 40 桁の sha か、`{"sha": "..."}` の JSON のファイルを読む。http(s) では、`GH_TOKEN` か `GITHUB_TOKEN` があれば、それを Authorization に付ける
- 公開は、main の `scripts/release.ts` を、checkout した gitlink のコミットに対して `--root` で走らせる

- `dist/` の中身（プラグインのフォルダーに `LICENSE` があれば、それも）を `<ID>-<版>.tgz` にまとめて、リリース `<ID>-v<版>` に置く。前の版のリリースは残す。tgz には、ビルドの証明（`actions/attest-build-provenance`）を付ける。`gh attestation verify <ID>-<版>.tgz -R 4rtofl/Gasho.Plugins` で確かめられる
- リリース `catalog` の `catalog.json`（プラグインごとの最新の版とジャンル、ファイルの SHA-256、ジャンルの一覧）を作り直す。新しい `catalog.json` を上げ終えてから、古いものを消す

公開済みの版のカタログの項目（api・権限など）は、その版の tgz の中の `gasho-plugin.json` から作る。ジャンルだけは、今の `gasho-plugin.json` から取る。

版を上げずにマージしたものは公開しない。ただし、ジャンル（`genre` や `genres.json`）を変えたときは、`catalog.json` だけを作り直す。公開した版のあとにプラグインのフォルダーのファイル（フォルダー直下の `README.md`・`test/` と、`src/` の `*.test.ts` を除く）が変わっていると、GitHub Actions がそのプラグインの `gasho-plugin.json` に警告を出し、ジョブの Summary に表を出す。公開するときは版を上げる。

公開済みのいちばん新しい版より低い版にすると（revert など）、失敗にして何も公開しない。カタログの版は下がらない。公開の直前にもう一度 gitlink を読み、checkout したコミットから進んでいれば（待っていた run や Re-run など）、何も公開せずに成功で終わる。次の起動が、進んだ先から公開する。

プラグインのいちばん新しい版のタグが、gitlink のコミットの祖先でないコミットに付いているとき（gitlink より新しい main のコミットから公開した版。この決まりに移る前のものなど）は、そのプラグインを gitlink から公開せず、カタログにはその版を残す。

Pull request と main への push（と main 以外での起動）では、`gasho-plugin.json` の確認、型チェック、テスト、ビルドのあと、`node scripts/release.ts --dry-run` で何が公開されるかを出す（何も変えない）。手元でも、ビルドしてから同じコマンドで確かめられる。公開した版と比べるのに、リリースのタグ（`git fetch --tags`）を使う。

GitHub Actions は、GitHub Packages の SDK を、このリポジトリの `GITHUB_TOKEN` で入れる。そのため、SDK のパッケージ（`@4rtofl/gasho-plugin-sdk`）の設定の「Manage Actions access」に、このリポジトリを Read で足しておく。

### 検証ステージに載せる（pack）

`node scripts/release.ts pack <出力のフォルダー>` は、今の作業ツリーのプラグインを、すべてその版で公開したときにリリースが持つものを、フォルダーに書き出す。Gasho.Epic の検証ステージのビルド（`scripts/staging/build.sh`）が、Epic の PR の指すコミットのプラグインをステージに載せるのに使う。ステージの中の代わりの gh は、`gh release download <リリース> --pattern <ファイル>` に、`<出力>/<リリース>/<ファイル>` で答える。

```sh
npm ci
npm run build
node scripts/release.ts pack out
```

- `out/<ID>-v<版>/<ID>-<版>.tgz`：プラグインごとの、公開と同じ中身のファイル（`dist/` と、あれば `LICENSE`。同じ作り方で作る）
- `out/catalog/catalog.json`：公開と同じ形のカタログ（`repo`・`updatedAt`・`genres`・`plugins`）。プラグインは、作業ツリーの `gasho-plugin.json` の版で、すべて入れる。公開済みかどうかは見ない。`sha256` と `size` は、書き出した tgz のもの

要るのは、ビルド済みの作業ツリー（`npm ci` と `npm run build` のあと）と tar だけである。gh も、ネットワークも、git のタグも、`GH_TOKEN` も使わない。`gasho-plugin.json` の確認（`checkPlugins`）で問題があるか、`dist/` がビルドされていなければ、何も書き出さずに 0 でない終了コードで終わる。`--root <フォルダー>` で、ほかの作業ツリーを書き出せる。

## sub PR の自動マージ

[4rtofl/Gasho.Epic](https://github.com/4rtofl/Gasho.Epic) の親につながった sub-issue を閉じる PR（sub PR）は、`bump:*` に関係なく、必須のチェックが通ると人が見ずにマージされます（[4rtofl/Gasho.Epic#175](https://github.com/4rtofl/Gasho.Epic/issues/175)）。レビューは、この PR ではなく、Gasho.Epic の submodule の更新の PR でまとめてします。

- 対象は、このリポジトリのブランチから main への、Draft でない PR で、閉じる Issue がすべてこのリポジトリの Issue で、Gasho.Epic の親につながった sub-issue のものです。ほかの PR は、人が見てマージします
- 対象なら、bot（Gasho Triage）が自動マージを有効にし、必須のチェック（`plugins` と `UI/UX review`）が通るとマージされます。チェックが落ちればマージされません
- 本文の書き換えなどで対象でなくなると、bot は自分が有効にした自動マージを外します。人が有効にした自動マージには触りません
- 止めたいときは、Draft にするか、自動マージを外します（push や本文の書き換え、Ready for review で、bot がまた有効にします）
- 見直させたいときは、Actions の「Sub PR auto-merge」を、PR の番号を入れて手で動かします

中身は Gasho.Epic の `.github/workflows/sub-pr-auto-merge.yml` と `scripts/sub-pr/` にあり、このリポジトリの `.github/workflows/sub-pr-auto-merge.yml` が呼びます。secret の `TRIAGE_APP_PRIVATE_KEY` と、リポジトリの設定の「Allow auto-merge」が要ります。

## Gasho に入れる

公開したプラグインは、Gasho のサイドバーの「プラグイン」の画面で、「GashoPlugins にあるもの」から追加する。新しい版を公開すると、同じ画面に「更新」が出る。

作っているプラグインは、Gasho サーバーの、Gasho のリポジトリで実行して入れる。

```bash
npm run hub:plugin -- add --link ~/repos/GashoPlugins/git/dist      # 作っているあいだ。ビルドするたびに画面と gasho-daemon が入れ替わる
npm run hub:plugin -- add ~/repos/GashoPlugins/git/dist             # ビルドしたものを写して入れる（カタログを使わないとき）
```

daemon の部分（working server で動く部分）は、プラグインに対応した gasho-daemon（0.12.0 以降）でだけ動く。
