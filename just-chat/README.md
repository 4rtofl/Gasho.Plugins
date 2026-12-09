# Just Chat

どのフォルダーにも属さないチャットを、選んだ working server の Claude Code・Codex で使う（4rtofl/Gasho.Epic#176）。チャットのエージェントが使えるのは Web 検索と Web からの取得だけで、ファイルの操作とシェルは使えない。プラグインの API 1.24 に対応した Gasho（SDK の `Transcript`・`MessageInput`、`useLaunchSession` の `profile`、`useResumeSession`・`useWakeSession`）と、チャットの起動に対応した gasho-daemon（`MachineInfo.profiles` に `"chat"` を出すもの）が要る。

```
┌ Chat ──────────── [新しいチャット] ┬──────────────────────────────────────────────┐
│ 旅行の計画                         │ 旅行の計画     [名前を変える] [削除]         │
│ Claude Code · 3分前                │ mac · Claude Code · sonnet · 2026/12/8 に作成 │
│ 新しいチャット                     ├──────────────────────────────────────────────┤
│ Codex · 2時間前                    │ （会話）                                      │
│                                    │ ┌──────────────────────────────────────────┐ │
│                                    │ │ メッセージを入力…                        │ │
└────────────────────────────────────┴──────────────────────────────────────────────┘
```

## 入り口

- サイドバーの「Chat」（P1）が、Chat の画面（P2、`#/p/just-chat/chat`）を開く。引数なしで開くと、最後に使ったチャットを開く。チャットが無ければ、新しいチャットの画面を出す
- 画面の引数：`machine` と `chat`（開くチャット）、`new=1`（新しいチャットの画面）
- 左に、すべての working server のチャットを、最後に使った順（セッションの最後の活動、無ければ作った時刻）に並べる。行には題名、エージェント、最後に使った時刻を出し、チャットを起動できる working server が 2 つ以上あるときは、working server の名前も出す。一覧は daemon の部分から読むので、オフラインの working server のチャットは、つながるまで出ない。読めなかった working server は、名前と理由を一覧の上に出す
- 狭い画面（スマートフォン）では、一覧と右の画面のどちらか一方を出し、右の画面の左上の「←」で一覧に戻る

## 新しいチャット

1. working server・エージェント（Claude Code / Codex）・モデル・effort を選ぶ。前回「チャットを始める」を押したときの選択（Gasho サーバーの `useSharedState` の `lastChoice`。どのブラウザーでも同じ）を既定にする。前回の working server が今は使えなければ、使える最初の working server にする
   - 選べる working server：`MachineInfo.profiles` に `"chat"` があるもの。オフライン、Just Chat の daemon の部分が動いていない、Claude Code も Codex も使えないものは、理由を添えて選べなくする
   - 選べるエージェント：その working server の `agents` で、見つかっていて起動でき（`canLaunch` が false でない）、ログインが要る状態でないもの。`agents` を知らせない gasho-daemon では Claude Code だけ
   - モデル：Claude Code だけ。working server が読んだ `/model` の一覧（`MachineInfo.models`）、まだ無ければ Default・Opus・Sonnet・Haiku。「Gasho の既定」は送らない（Gasho サーバーの既定のモデル）。Codex ではモデルを選べず、Codex の既定で動く
   - effort：「Gasho の既定」（送らない）か、low〜max。Codex には max が無い。Codex は、そのモデルに無い effort を断る
2. 「チャットを始める」で、daemon の部分の `create` がチャットを一覧に足し、その working server の `dataDir/chats/<chatId>/` に空のフォルダーを作る
3. 画面の部分が、そのフォルダーで `useLaunchSession` を、`profile: "chat"`、選んだエージェント・モデル・effort、`trust: true`（プラグインが作った空のフォルダーなので、信頼の問いに「はい」と答える）で呼ぶ。セッションの名前は付けず、gasho-daemon が最初の発言から付ける
4. 起動できたら、daemon の部分の `attach` がセッションの ID を一覧に覚え、そのチャットを開く
5. 起動できなかったときも、チャットは一覧に残す。そのチャットを開き、理由と「起動する」を出す。「起動する」は、同じフォルダーで同じ設定のセッションを起動し直す

チャットのツールの制限（Claude Code は WebSearch・WebFetch だけ、Codex は sandbox を read-only・承認を never にして Web 検索あり）と、セッションの印（`SessionInfo.profile`）は gasho-daemon がする。印の付いたセッションは、Gasho の worktree とセッションの一覧に出ない。

## チャットを開く

- 一覧に覚えたセッション（`sessionId`）を、working server のセッションから探す。`/clear` などでセッションが別の ID で続いているとき（`previousSessionIds`）は、そのセッションを使い、一覧の `sessionId` を今の ID に `attach` で直す
- セッションがあれば、会話を SDK の `Transcript` で、その下に入力欄を `MessageInput` で出す。会話の中身はプラグインが持たず、セッションの transcript を正とする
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
- 自分から開き直すのは、チャットを開いたときの 1 回だけ。開き直せなかったら、理由と「もう一度開く」「新しいチャットを始める」を出す。一覧の項目は消さない（利用者が削除できる）。会話の記録が working server に無いときなど、開き直せないチャットもある
- この画面が起動した、または開き直したばかりのセッションは、Gasho の一覧に出るまで少し遅れることがある。30 秒のあいだは、記録の消えたものとみなさず、「セッションを待っています…」を出して待つ
- working server がオフラインのあいだは、開き直さない
- `session.resume` を知らない古い gasho-daemon では、gasho-hub が断り、その理由を出す

## 名前の変更と削除

- 「名前を変える」で題名を入れ、Enter か「保存」で `rename` を呼ぶ。Esc か「やめる」でやめる。空にすると名前を外す。前後の空白と改行を詰め、200 字までにする
- 名前を付けていないチャットは、エージェントが会話に付けた題（`SessionInfo.title`）、無ければ gasho-daemon が最初の発言から付けたセッションの名前、それも無ければ「新しいチャット」を出す
- 「削除」→「削除する」で、セッションがあれば `useRemoveSession` で終了してから、daemon の部分の `remove` で一覧の項目とフォルダーを消す。セッションを終了できなかったときは、チャットを消さずに理由を出す。会話の記録は working server に残る（`useRemoveSession` が消さない）

## daemon の部分

一覧は、working server ごとに、プラグインの `dataDir` の `chats.json` に置く。持つのは、チャットの名前を出しセッションを探すのに要るものだけで、会話の中身は持たない。GPUI・Mobile からも同じメソッドを呼ぶ。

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
| `agent` | `claude` か `codex` |
| `model`・`effort` | 起動したときのもの。無ければ Gasho サーバーの既定 |
| `createdAt` | 作った時刻（ms） |
| `sessionId` | チャットの会話を動かすセッション。起動するまでは無い |

| メソッド | 種類 | 引数 | 返す値 |
|---|---|---|---|
| `list` | read | なし | `{ chats }`：新しく作った順。それぞれにフォルダー `cwd` を付ける |
| `open` | read | `{ id }` | そのチャット（`cwd` 付き） |
| `create` | write | `{ agent, model?, effort?, title? }` | 作ったチャット（`cwd` 付き）。フォルダーを空で作る |
| `attach` | write | `{ id, sessionId }` | セッションを覚えたチャット |
| `rename` | write | `{ id, title }` | 名前を変えたチャット。空の `title` で名前を外す |
| `remove` | write | `{ id }` | `{ id }`。一覧の項目とフォルダーを消す。セッションは消さない（画面の部分が先に終了する） |

- 変更は 1 つずつ、ファイルを読んで直し、隣のファイルに書いてから置き換える。同時に呼ばれても、どちらかの変更を失わない
- 知らない `agent`・`model`・`effort`、UUID でない `id`（フォルダーの外を指せないように）、`/` や `..` を含むセッションの ID は断る
- `chats.json` の中で、チャットの形をしていない項目は読み飛ばす。JSON として読めないときは、そのファイルを直すか消すよう出す

## 権限

- `session.launch`：チャットのセッションを起動する。記録の消えたチャットを開き直し（`useResumeSession`）、起こせなかったチャットを起こし直す（`useWakeSession`）
- `session.input`：`MessageInput` で発言を送る
- `session.remove`：チャットを削除するときに、そのセッションを終了する

## 対象外

- GPUI・Mobile の画面（別の Issue）
- Antigravity（4rtofl/Gasho.Epic#79 のあと）
- 会話の中身の保存（transcript を正とする）
