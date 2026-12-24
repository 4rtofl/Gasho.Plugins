<!--
SPDX-FileCopyrightText: 2026 4rtofl

SPDX-License-Identifier: MPL-2.0
-->

# Conversession

複数の AI（Claude Code・Codex）と人間が、制限時間つきで会議のように議論し、議事録まで作るプラグイン（4rtofl/Gasho.Epic#723）。

会議の進行は working server 上の daemon の部分が担う。ブラウザーを閉じても会議は進み、どの端末から開いても同じログと状態が見える。全部の部分が wasm の component（`daemon.wasm` と `hub.wasm`）で、`wasm.api` のプラグインの API（2.2）に対応した Gasho サーバーと gasho-daemon で動く。対応していない Gasho サーバーには入らず、前のバージョンが動き続ける。Gasho のセッションは使わず、`claude`・`codex`・`agy` を動かす権限（`wasm` の `process` と `commands`）だけを使う。

## 会議の流れ

```
設定 → 最初の一巡 → 議論（序盤 35% → 中盤 45% → 終盤 20%） → ラスト1周 → 議事録 → 終了
```

- **設定**：議題（4,000 字まで）、制限時間（既定 15 分）、発言数の上限（既定 80）、参加 AI（2〜5 体。Claude Code / Codex のモデルとエフォートを選ぶ。性格プリセットは設けない）、ルーター（既定 Claude Haiku・low）、議事録担当（既定 Claude Opus・high。議事録担当のみ Antigravity のモデルも選択可）を決める。同じ working server で同時に進められる会議は 1 つ
- **最初の一巡**：ほかの AI の意見を見せずに全員を並列で呼び、できた順に表示する。AI ごとに違う問いを無作為に配り、賛否の形でない議題では会議の始めにルーターが問いを書き直す
- **議論**：次に話す AI は「Web 検索を終えた AI → 直前の発言で名指しされた AI（連続 4 回まで） → ルーター」の順で決める（同じ AI の連続発言は 2 回まで）。発言（1〜2 文の口語）と独り言の両方をログに残し、全員の入力に渡す
- **Web 検索**：ふだんのターンでは無効。AI が宣言（`research`）したときだけ、同じモデルを検索ありで裏で呼び、そのあいだもほかの AI が議論を続ける（1 体同時 1 件・会議全体 5 回・1 回 60 秒まで。終盤とラスト 1 周は新規検索しない）。検索に失敗したときは、見つからなかったこととは分けて、検索できなかったことと理由をその AI に渡す
- **人間の操作**：入力欄に打ち始めると自動挙手になり、生成中の発言のあとで会議とタイマーが止まる（送信または空にすると再開。書きかけのままブラウザーを閉じると 30 秒後に再開し、文面は端末に残る）。一時停止ボタンで止めた会議は、入力欄を空にしてもブラウザーを閉じても止まったままになる
- **終わり方**：上限に達するか「まとめに入る」を押すと、発言の少ない順でラスト 1 周を行い（途中で AI が 1 体以下になっても止めない）、議事録担当が 4 節構成（合意点／対立点・懸念点／未解決の論点／ネクストアクション）の議事録を Markdown で書く。失敗時は理由と「もう一度作る」を出す
- **開いたときの画面**：会議を選ばずに開くと、いちばん新しい会議（無ければ新しい会議の設定）を出す。ほかの会議が始まっても、別の working server がつながっても、利用者が別のものを開くまで替えない

## 安全性とデータ

- 参加 AI・ルーター・議事録担当は、すべてファイルの読み取りとコマンド実行、MCP を禁止して呼び出す
  - Claude Code（`dataDir/work`）：`--tools ""`、`--strict-mcp-config`、`--setting-sources ""`、hooks 無効（検索時のみ `--tools`/`--allowedTools` に `WebSearch,WebFetch`）
  - Codex（`dataDir/work`）：`--ephemeral`、`--ignore-user-config`、`--ignore-rules`、`-s read-only`、`-c approval_policy="never"`、`--disable` でシェル・アプリ・プラグイン・画像表示等を無効化、`web_search="disabled"`（検索時のみ `"live"`）。万一出力にコマンド実行が現れた場合は発言を捨てて即座に退席にする
  - Antigravity（議事録担当のみ、`dataDir/agy-minutes`）：改変しない公式の `agy acp --agent conversession-minutes` で呼び出し、OAuth トークン等の認証情報は読まない。隔離ディレクトリのカスタムエージェント（`tools: []`・`inheritMcp: false`）、`PreToolUse` フック（`matcher: "*"` で全ツール拒否。`/bin/sh` の 2 行で、Node.js は要らない）、および ACP の `mcpServers: []`・権限要求／ツール呼び出し検出時の即時中断の三重で道具を止める。呼び出しは 1 会議につき 1 回だけで、自動再試行や他モデルへの自動切り替えは行わない（失敗時は人が「もう一度作る」を押す）
- 会議のログを含む文は、どの CLI にも標準入力で渡す（Linux は、1 つの引数を 128 KB までに限る）
- 会議を削除すると、その会議で動いている発言・調べもの・進行役・議事録の CLI を、その子のプロセスごと止める。プラグインが終わるときは、全部の会議のものと、モデルの一覧を読んでいるものを止める。SIGTERM を送り、5 秒たっても残っていれば SIGKILL を送る
- 会議は `dataDir/meetings/<会議 ID>.json` に 1 発言ごとに保存する。保存に失敗しても会議は続け、会議のログに 1 行残し、保存できるまで 10 秒ごとに試す。gasho-daemon やプラグインが再起動すると、進行中だった会議は一時停止の状態で戻る（使った時間は、最後に保存したときまでを数える）。戻しただけではファイルを書き換えず、最初の操作で書く。会議として読めないファイルは、一覧に出さず、書き換えも削除もしない
- 画面は、見ているあいだだけ読み直す。開いている会議は 1.5 秒ごとに、`get` メソッドの `afterSeq` で増えた分のログを読む。会議の一覧と、終わった会議は 8 秒ごとに読む。隠れた画面では聞かず、見えるようになったときにすぐ読む

## daemon の部分

Rust で書いてある（`src/daemon/`）。crate は 1 つ（`src/lib.rs`）で、feature `daemon`・`hub` で部分を選ぶ。会議の型（`src/types.rs`）は、両方の部分が使う。答え・誤りの文・CLI の呼び出し方・ファイルの形は、TypeScript で書いていた 1.0.4 までと同じにしている。

- `engine.rs`：会議を進める部分と 12 のメソッド。`prompts.rs`：AI に渡す文。`cli.rs`：Claude Code と Codex の引数と、出力の読み取り。`agy.rs`：Antigravity。`codex_models.rs`：Codex のモデルの一覧（`codex app-server` に聞く）。`store.rs`：会議のファイル
- 試験は、偽の CLI の台本で動き、AI は呼ばない。`test/samples/`・`test/fixtures/` は 1.0.4 の答えを録ったもの。`fixtures/table.json` は引数・出力の読み取り・AI に渡す文の表（`table.rs`）、`fixtures/meetings/` は会議の始めから終わりまでのコマンド・答え・ファイル（`meetings.rs`）

## hub の部分

画面は全部、Rust で書いている（`src/hub/`）。JavaScript は無い。ページの引数は、`machine` と `meeting`（会議を開く）・`new`（新しい会議）・`list`（狭い画面で一覧を出す）。

- `page.rs`：ページ。引数と、読んだ一覧から、出すものを決める。`meetings.rs`：すべての working server の会議の一覧。`room.rs`：会議の画面（見出し・知らせ・ログ・議事録・入力欄）。`new_meeting.rs`：新しい会議のフォーム。`models.rs`：選べるモデルと、最初に選んでおくもの。`servers.rs`：新しい会議を進める working server。`settings.rs`：設定の欄
- 一覧も会議も、見ている画面が何枚あっても 1 回だけ読む。見える画面が無くなると読まない
- 挙手は、画面が開いているあいだ、hub の部分が 10 秒ごとに daemon の部分に知らせる。画面を閉じるか端末が切れると知らせが止まり、30 秒で下りる
- ログは、新しい 100 件から出し、「前を表示」で 100 件ずつ足す。木の上限（10,000 個・4 MiB）に近いときは、古いものを出さず、そのことを書く

## 設定

Gasho の設定の Conversession の欄（`#/settings/p/conversession`）で、新しい会議を進める working server を選ぶ（共有の値 `workingServer` に保存）。
