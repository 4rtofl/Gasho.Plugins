<!--
SPDX-FileCopyrightText: 2026 4rtofl

SPDX-License-Identifier: MPL-2.0
-->

# Just Chat

どのフォルダーにも属さないチャットを、working server の Claude Code・Codex・Antigravity で使う（4rtofl/Gasho.Epic#176・#649）。チャットのエージェントが使えるのは Web 検索と Web からの取得だけで、ファイルの操作とシェルは使えない。プラグインの API 1.30 に対応した Gasho（SDK の `Transcript`・`MessageInput` とその `pickers`、`useLaunchSession` の `profile`、`useResumeSession`・`useWakeSession`）と、チャットの起動に対応した gasho-daemon（`MachineInfo.profiles` に `"chat"` を出すもの）が要る。daemon の部分は wasm の component（`daemon.wasm`）で、`wasm.api` のプラグインの API に対応した gasho-daemon と Gasho サーバーで動く。それより古いものでは、どのメソッドも更新を促す誤りになる。

最初の画面（新しいチャット）：

```
┌──────────────────────┬──────────────────────────────────────────────────────────────┐
│ [✎ 新しいチャット   ] │                                                              │
│ 今日                 │                            (💬)                              │
│  ✳ 旅行の計画        │                         Just Chat                            │
│  ◎ 正規表現の質問    │                                                              │
│ 昨日                 │  [✳ Claude でチャットを始める] [◎ GPT でチャットを始める]    │
│  A 論文の要約        │                [A Gemini でチャットを始める]                 │
│ それより前           │                                                              │
│  ✳ 献立              │             mac で動きます · 設定で変える                    │
└──────────────────────┴──────────────────────────────────────────────────────────────┘
```

チャット：

```
┌──────────────────────┬──────────────────────────────────────────────────────────────┐
│ [✎ 新しいチャット   ] │ 旅行の計画                                        [✎] [🗑]  │
│ 今日                 │ ✳ mac · Claude Code                                          │
│ ▌✳ 旅行の計画        ├──────────────────────────────────────────────────────────────┤
│  ◎ 正規表現の質問    │ （会話）                                                     │
│                      │ ┌──────────────────────────────────────────────────────────┐ │
│                      │ │ メッセージを入力…                                        │ │
│                      │ │                                  [Opus ▾] [High ▾]  [↑]  │ │
└──────────────────────┴──────────────────────────────────────────────────────────────┘
```

## 入り口

- サイドバーの「Chat」（P1）が、Chat の画面（P2、`#/p/just-chat/chat`）を開く。引数なしで開くと、最後に使ったチャットを開く。チャットが無ければ、最初の画面を出す
- 引数なしで開いたチャットは、利用者が別のものを開くか削除するまで替えない。別のチャットの返答が届いても、そのまま。その working server がオフラインのあいだと、ほかの画面で削除されたときは、別のチャットを開かず、「このチャットは見つかりません」を出す
- 画面の引数：`machine` と `chat`（開くチャット）、`new=1`（最初の画面）
- 左の一覧は、上に幅いっぱいの「新しいチャット」（最初の画面を開く）。その下に、すべての working server のチャットを、最後に使った日（セッションの最後の活動、無ければ作った時刻。ブラウザーの時間帯で）で「今日」「昨日」「それより前」に分け、それぞれを最後に使った順に並べる。行には、エージェントのアイコンと題名を出す。開いているチャットの行を明るくする
- 一覧は daemon の部分から読むので、オフラインの working server のチャットは、つながるまで出ない。読めなかった working server は、名前と理由を一覧の上に出す
- 狭い画面（スマートフォン）では、一覧と右の画面のどちらか一方を出し、右の画面の左上の「←」で一覧に戻る

## 最初の画面（新しいチャット）

真ん中にチャットのアイコン、「Just Chat」、エージェントごとのボタンを出す。ボタンを押すと、選ぶ欄を挟まず、その場でチャットを起動する。

| ボタン | エージェント | 起動するときのモデルと effort |
|---|---|---|
| Claude でチャットを始める | Claude Code | Opus と、Gasho の既定の effort |
| GPT でチャットを始める | Codex | Gasho の設定の Codex の既定（`AgentDefault`）。モデルも effort も渡さない |
| Gemini でチャットを始める | Antigravity | Gasho の設定の Antigravity の既定。モデルも effort も渡さない |

- 起動する working server は、Just Chat の設定の「working server」（下の「設定」）。ボタンの下に「<working server> で動きます · 設定で変える」を出し、「設定で変える」は Gasho の設定の Just Chat の欄（`#/settings/p/just-chat`）を開く
- 開いた直後、その working server で Just Chat の daemon の部分が動いているかがまだ分からないあいだは、3 つとも押せなくし、理由ではなく「読み込み中…」を出す
- 押せないボタンには、ボタンの下に理由を出す（`aria-describedby` でボタンにも結ぶ）。行の先頭はボタンの呼び名（「GPT：ログインが要ります。」）にし、理由の文ではエージェントの名前を繰り返さない（「このエージェント」と書く）
  - working server がオフライン、Just Chat の daemon の部分が動いていない：3 つとも押せない
  - エージェントが入っていない、ログインが要る、起動できない（`canLaunch` が false）：そのエージェントのボタンだけ。`agents` を知らせない gasho-daemon では Claude Code だけ押せる
  - Antigravity は、その working server の `agents.antigravity.operations` に `chat` があるときだけ押せる（Antigravity をチャットとして起動できる gasho-daemon。Beta 機能 `just-chat-pickers` が Off のときは出ない）
- チャットを起動できる working server が無ければ、そう出してボタンを出さない

起動の流れ：

1. daemon の部分の `create` がチャットを一覧に足し、その working server の `dataDir/chats/<chatId>/` に空のフォルダーを作る
2. 画面の部分が、そのフォルダーで `useLaunchSession` を、`profile: "chat"`、エージェント（Claude Code は `model: "opus"` も）、`trust: true`（プラグインが作った空のフォルダーなので、信頼の問いに「はい」と答える）で呼ぶ。セッションの名前は付けず、gasho-daemon が最初の発言から付ける
3. 起動できたら、daemon の部分の `attach` がセッションの ID を一覧に覚え、そのチャットを開く
   - 起動しているあいだに、ほかの画面でそのチャットが削除されたら、起動したセッションを終了して、そう出す
4. 起動できなかったときも、チャットは一覧に残す。そのチャットを開き、理由と「起動する」を出す。「起動する」は、同じフォルダーで同じ設定のセッションを起動し直す

チャットのツールの制限（Claude Code は WebSearch・WebFetch だけ、Codex は sandbox を read-only・承認を never にして Web 検索あり、Antigravity も Web の検索と取得だけ）と、セッションの印（`SessionInfo.profile`）は gasho-daemon がする。印の付いたセッションは、Gasho の worktree とセッションの一覧に出ない。

## 設定

Gasho の設定の Just Chat の欄（`definePlugin` の `settings` の部品）。

- **working server**：新しいチャットを、この working server で起動する。今あるチャットは、作った working server で動き続ける
  - 選べるのは `MachineInfo.profiles` に `"chat"` があるもの。オフラインのものは「（オフライン）」を付けて選べなくする
  - Gasho サーバーの `useSharedState` の `workingServer` に覚える（どのブラウザーでも同じ）
  - 選んでいない、または選んだものが Gasho の一覧に無いときは、チャットを起動できる最初の working server（つながっているものが先）を使う

## チャットを開く

- 一覧に覚えたセッション（`sessionId`）を、working server のセッションから探す。`/clear` などでセッションが別の ID で続いているとき（`previousSessionIds`）は、そのセッションを使い、一覧の `sessionId` を今の ID に `attach` で直す
- セッションがあれば、会話を SDK の `Transcript` で、その下に入力欄を `MessageInput` で出す。会話の中身はプラグインが持たず、セッションの transcript を正とする
- 見出しには、題名と、その下に「<working server> · <エージェント>」を出す。「名前を変える」「削除」は、名前の付いたアイコンのボタン（名前は `aria-label` と、指を乗せたときの `title`）

### 入力欄のモデルと effort

`MessageInput` に `pickers` を渡す。Gasho（API 1.30、Beta 機能 `just-chat-pickers` が On）は、送るボタンの左にモデルと effort のボタンを出す。

- モデル：Claude Code は working server が読んだ `/model` の一覧（`MachineInfo.models`）、Codex と Antigravity は `AgentInfo.models`。「既定（おすすめ）」は出さない
- effort：ボタンを押すと横向きのスライダーが開く。Claude Code は Low〜Max、Codex と Antigravity は選んだモデルの `efforts`
- 初めは、セッションが今使っているモデルと effort を出す。変えると、次に送るときに切り替える（Claude Code は `model`・`effort`、Codex と Antigravity は `agentModel`・`agentEffort`）
- 選んだものは `MessageInput` が持つ。プラグインは `model`・`effort` を渡さない
- `pickers` を知らない Gasho（API 1.29 以前）と、`just-chat-pickers` が Off の Gasho では、ボタンは出ず、入力欄は今までと同じ
- `MessageInputProps` の新しい項目は、新しい SDK が npm に出るまで `src/web/sdk.d.ts` で手元に足している。SDK が出たら、このファイルを外して SDK を上げる
- working server がオフラインなら、つながれば続けられることを出す
- セッションを起動していないチャット（起動に失敗したもの）は、上の「起動する」を出す
- Gasho がもうセッションを一覧に出していないチャットは、下の「記録の消えたチャット」のとおり、続きから開き直す

### 止まったチャットと再開

- 使っていないチャットのプロセスは、gasho-daemon の休止（hibernate）が止める。ふつうのセッションと同じく、既定では 90 分使われなければ止める（gasho-daemon の `GASHO_HIBERNATE_AFTER_MINUTES`）。プラグインは自分では止めない
- 休止中のチャットは、一覧に残り、会話も読める。`MessageInput` で送ると、gasho-daemon がプロセスを起こして（Claude Code は `--resume`、Codex は thread の再開）から送る。起こしているあいだと、起こせなかった理由は `MessageInput` が出す。チャットの印とツールの制限は、起こしたあとも残る（gasho-daemon）
- 起こせなかったチャット（`SessionInfo.resumeError`）は、会話の上に理由と「もう一度再開」を出す。「もう一度再開」は `useWakeSession`（`session.wake`）で起こし直す。失敗したら、その理由も添える

### 記録の消えたチャット

Gasho がもうセッションを一覧に出していないチャット（Claude Code が終わって gasho-daemon の記録から消えた、Gasho の画面で削除された、など）は、開いたときに `useResumeSession`（`session.resume`）で、一覧に覚えたセッションの会話を、新しいセッションとして続きから開き直す。

- 開いているあいだは「会話を続きから開いています…」を出す。開き直せたら、`attach` で新しいセッションの ID を一覧に覚え、その会話と入力欄を出す。gasho-daemon はチャットのフォルダーを覚えているので、開き直したセッションも、チャットの印とツールの制限を保つ（4rtofl/Gasho.Daemon#142）。思ったとおりにいかなかったこと（`warning`）があれば、会話の上に出す
- 開き直す前に、daemon の部分の `list` でチャットの今の状態を確かめる。ほかの画面が削除しているチャット（`removing`）と、もう無いチャットは開き直さない。削除の途中なら「このチャットは、削除の途中です。」を出して 2 秒ごとに確かめ直し、無くなったら「このチャットは見つかりません」を出し、削除がやめになっていたら開き直す
- 開き直しているあいだにチャットが削除されて `attach` が断られたら、開き直したセッションを終了する
- 自分から開き直すのは、チャットを開いたときの 1 回だけ。開き直せなかったら、理由と「もう一度開く」「新しいチャットを始める」を出す。一覧の項目は消さない（利用者が削除できる）。会話の記録が working server に無いときなど、開き直せないチャットもある
- この画面が起動した、または開き直したばかりのセッションは、Gasho の一覧に出るまで少し遅れることがある。30 秒のあいだは、記録の消えたものとみなさず、「セッションを待っています…」を出して待つ。ほかの画面がそのチャットを削除しているかは、このあいだも確かめる
- working server がオフラインのあいだは、開き直さない
- `session.resume` を知らない古い gasho-daemon では、gasho-hub が断り、その理由を出す

## 名前の変更と削除

- 「名前を変える」で題名を入れ、Enter か「保存」で `rename` を呼ぶ。Esc か「やめる」でやめる。空にすると名前を外す。前後の空白と改行を詰め、200 字までにする
- 名前を付けていないチャットは、エージェントが会話に付けた題（`SessionInfo.title`）、無ければ gasho-daemon が最初の発言から付けたセッションの名前、それも無ければ「新しいチャット」を出す
- 「削除」→「削除する」で、daemon の部分の `startRemove` で削除を始めたことを覚えさせ、セッションがあれば `useRemoveSession` で終了してから、`remove` で一覧の項目とフォルダーを消す。この画面が起動した、または開き直したばかりで、まだ Gasho の一覧に出ていないセッションも終了する。セッションを終了できなかったときは、`cancelRemove` で削除をやめ、チャットを消さずに理由を出す。会話の記録は working server に残る（`useRemoveSession` が消さない）

## daemon の部分

一覧は、working server ごとに、プラグインの `dataDir` の `chats.json` に置く。持つのは、チャットの名前を出しセッションを探すのに要るものだけで、会話の中身は持たない。GPUI・Mobile からも同じメソッドを呼ぶ。

Rust で書いてあり（`src/daemon/store.rs`）、答え・誤りの文・ファイルの形は、TypeScript で書いていた 1.2.3 までと同じにしている。`test/samples/` は 1.2.3 の答えを録った見本で、`test/daemon.rs` が突き合わせる。`src/daemon/index.ts`（`daemon.js`）は、古い gasho-daemon に更新を促すだけのもの。

```json
{
  "chats": [
    {
      "id": "0b8e7c1a-1111-4222-8333-944445555661",
      "title": "旅行の計画",
      "agent": "claude",
      "model": "sonnet",
      "effort": "high",
      "createdAt": 1796700000000,
      "sessionId": "5f0c…"
    }
  ]
}
```

| 項目 | 中身 |
|---|---|
| `id` | UUID。フォルダー `dataDir/chats/<id>/` の名前 |
| `title` | 利用者が付けた名前。付けるまでは無い |
| `agent` | `claude`・`codex`・`antigravity` |
| `model`・`effort` | 起動したときのもの（Claude Code は `opus`）。無ければ Gasho サーバーの既定。入力欄で変えたものは残さない（セッションが持つ） |
| `createdAt` | 作った時刻（ms） |
| `sessionId` | チャットの会話を動かすセッション。起動するまでは無い |
| `removingAt` | 画面が削除を始めた時刻（ms）。削除をやめると消す。60 秒たったら、無いものとして扱う（途中で画面を閉じても、チャットが使えないままにならない） |

| メソッド | 種類 | 引数 | 返す値 |
|---|---|---|---|
| `list` | read | なし | `{ chats }`：新しく作った順。それぞれにフォルダー `cwd` を付け、削除の途中のものには `removing: true` を付ける（`removingAt` は返さない） |
| `open` | read | `{ id }` | そのチャット（`cwd` 付き） |
| `create` | write | `{ agent, model?, effort?, title? }` | 作ったチャット（`cwd` 付き）。フォルダーを空で作る |
| `attach` | write | `{ id, sessionId }` | セッションを覚えたチャット。削除の途中なら断る |
| `rename` | write | `{ id, title }` | 名前を変えたチャット。空の `title` で名前を外す |
| `startRemove` | write | `{ id }` | 削除を始めたチャット。ほかの画面が削除している途中なら断る |
| `cancelRemove` | write | `{ id }` | 削除をやめたチャット |
| `remove` | write | `{ id }` | `{ id }`。`startRemove` を呼んでいなくても消す。一覧の項目とフォルダーを消す。セッションは消さない（画面の部分が先に終了する） |

- 変更は 1 つずつ、ファイルを読んで直し、隣のファイルに書いてから置き換える。同時に呼ばれても、どちらかの変更を失わない
- 知らない `agent`・`model`・`effort`、UUID でない `id`（フォルダーの外を指せないように）、`/` や `..` を含むセッションの ID は断る
- `chats.json` の中で、チャットの形をしていない項目は読み飛ばす。JSON として読めないときは、そのファイルを直すか消すよう出し、ファイルには書かない

## 権限

- `session.launch`：チャットのセッションを起動する。記録の消えたチャットを開き直し（`useResumeSession`）、起こせなかったチャットを起こし直す（`useWakeSession`）
- `session.input`：`MessageInput` で発言を送り、モデルと effort を切り替える
- `session.remove`：チャットを削除するときに、そのセッションを終了する

## 対象外

- GPUI・Mobile の画面（別の Issue）
- 会話の中身の保存（transcript を正とする）
